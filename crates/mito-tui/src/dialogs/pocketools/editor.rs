//! `CommandEditor`: edita un comando `.cmd` o `.ps1` de un paquete.

use std::any::Any;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use crossterm::event::KeyCode;
use mito_core::Message;
use mito_engine::pocketools::authoring::{
    Kind, SaveResult, is_repository, open_source_with, save_script, script_template, source_folder,
};
use mito_engine::{Error, Result};
use mito_i18n::Translator;
use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};

use super::discard::DiscardDialog;
use super::git::GitDialog;
use super::{Back, Env, Flow, Job, Polled, Screen, StatusLine, inner_width, panel, rows, target};
use crate::dialogs::{Context, drive_select, navigate, open_select};
use crate::input::Input;
use crate::model::describe;
use crate::theme;
use crate::widgets::modal::Size;
use crate::widgets::{
    Button, Focus, Select, Stack, TextArea, TextInput, Ui, Variant, WidgetEvent, header,
};

const CLOSE: &str = "command-close";
const NAME: &str = "command-name";
const KIND: &str = "command-kind";
const CONTENT: &str = "command-content";
const FOLDER: &str = "command-folder";
const SAVE: &str = "command-save";
const GIT: &str = "command-git";
const CLOSE_BOTTOM: &str = "command-close-bottom";

const HINT: &str = "UTF-8 · CMD: %~dp0 · PowerShell: $PSScriptRoot";
/// Filas mínimas del editor (`min-height: 6`).
const MIN_EDITOR: u16 = 6;

/// Resultado de un trabajo del editor.
enum Output {
    /// Se guardó el comando; `git` pide abrir Git después.
    Saved { result: SaveResult, git: bool },
    /// Se abrió la carpeta en el Explorador.
    Opened,
}

/// `(nombre, tipo, contenido)`: lo que detecta los cambios sin guardar.
type Values = (String, String, String);

/// `CommandEditor(engine, package, filename, content, revision, profile)`.
pub(super) struct CommandEditor {
    focus: Focus,
    package: String,
    original: Option<String>,
    revision: Option<String>,
    folder: PathBuf,
    can_review: bool,
    templates: [String; 2],
    name: TextInput,
    kind: Select<String>,
    content: TextArea,
    initial: Values,
    saved: bool,
    message: StatusLine,
    job: Option<Job<Output>>,
}

/// Plantilla de cada tipo para el profile de referencia.
fn template(env: &Env, tr: &Translator, kind: Kind, profile: Option<&str>) -> Result<String> {
    script_template(&env.engine, kind, profile, &|message| tr.tr(message))
}

impl CommandEditor {
    /// Editor de `filename` (o de un comando nuevo con la plantilla del profile de
    /// referencia). `content` y `revision` son los que devolvió `read_script`.
    ///
    /// # Errors
    ///
    /// «Este paquete necesita una carpeta de trabajo local para editarlo.» y los de
    /// `source_folder` y `script_template`.
    pub(super) fn new(
        env: &Env,
        tr: &Translator,
        package: &str,
        filename: Option<&str>,
        content: &str,
        revision: Option<String>,
        profile: Option<&str>,
    ) -> Result<Self> {
        let folder = source_folder(&env.engine, package)?;
        let names = env.engine.profiles();
        let profile = profile
            .filter(|wanted| names.iter().any(|name| name == wanted))
            .or_else(|| names.first().map(String::as_str));
        let templates = [
            template(env, tr, Kind::Cmd, profile)?,
            template(env, tr, Kind::Ps1, profile)?,
        ];
        let content = if filename.is_some() {
            content.to_owned()
        } else {
            templates[0].clone()
        };
        let path = filename.map(Path::new);
        let stem = path
            .and_then(Path::file_stem)
            .map(|stem| stem.to_string_lossy().into_owned())
            .unwrap_or_default();
        let extension = path
            .and_then(Path::extension)
            .map_or_else(|| "cmd".to_owned(), |e| e.to_string_lossy().to_lowercase());
        let selected = usize::from(extension == "ps1");
        let options = vec![
            ("CMD (.cmd)".to_owned(), "cmd".to_owned()),
            ("PowerShell (.ps1)".to_owned(), "ps1".to_owned()),
        ];
        let mut kind = Select::new(KIND, options, Some(selected));
        if extension != "cmd" && extension != "ps1" {
            kind.selected = Some(0);
        }
        let kind_value = kind.value().cloned().unwrap_or_else(|| "cmd".to_owned());
        Ok(Self {
            focus: Focus::new(),
            package: package.to_owned(),
            original: filename.map(str::to_owned),
            revision,
            can_review: is_repository(&folder),
            folder,
            templates,
            name: TextInput::new(NAME)
                .with_value(stem.as_str())
                .with_placeholder(tr.text("Nombre sin extensión")),
            kind,
            content: TextArea::new(CONTENT, &content),
            initial: (stem, kind_value, content),
            saved: false,
            message: StatusLine::default(),
            job: None,
        })
    }

    /// `values()`.
    fn values(&self) -> Values {
        (
            self.name.value.trim().to_owned(),
            self.kind.value().cloned().unwrap_or_default(),
            self.content.text(),
        )
    }

    /// El tipo cambió: si es un comando nuevo y el texto es exactamente una plantilla,
    /// se sustituye por la del tipo elegido.
    fn kind_changed(&mut self) {
        if self.original.is_some() {
            return;
        }
        let current = self.content.text();
        if !self.templates.contains(&current) {
            return;
        }
        let index = usize::from(self.kind.value().is_some_and(|kind| kind == "ps1"));
        let replacement = self.templates[index].clone();
        self.content.set_text(&replacement);
    }

    /// `action_close`.
    fn close(&mut self) -> Flow {
        if self.values() == self.initial {
            Flow::Close(Back::Saved(self.saved))
        } else {
            Flow::Push(Box::new(DiscardDialog::new()))
        }
    }

    fn save(&mut self, env: &Env, tr: &Translator, git: bool) {
        let (name, kind, content) = self.values();
        let package = self.package.clone();
        let folder = self.folder.clone();
        let original = self.original.clone();
        let revision = self.revision.clone();
        self.message.status(tr.text("Procesando…"));
        self.job = Some(Job::spawn(
            env,
            tr,
            "pocketools.authoring",
            None,
            move |engine| {
                if source_folder(engine, &package)? != folder {
                    return Err(Error::domain(Message::new(
                        "La configuración cambió fuera del diálogo. Ciérralo y vuelve a abrirlo.",
                    )));
                }
                let result = save_script(
                    engine,
                    &package,
                    &name,
                    Kind::parse(&kind)?,
                    &content,
                    original.as_deref(),
                    revision.as_deref(),
                    Some(&folder),
                )?;
                Ok(Output::Saved { result, git })
            },
        ));
    }

    fn open_folder(&mut self, env: &Env, tr: &Translator) {
        let package = self.package.clone();
        let integration = Arc::clone(&env.integration);
        self.message.status(tr.text("Procesando…"));
        self.job = Some(Job::spawn(
            env,
            tr,
            "pocketools.authoring",
            None,
            move |engine| {
                open_source_with(engine, &package, |folder| (integration.open_folder)(folder))?;
                Ok(Output::Opened)
            },
        ));
    }

    /// `saved_result`: recuerda lo guardado y, si se pidió, abre Git.
    fn saved(&mut self, env: &Env, tr: &Translator, result: SaveResult, git: bool) -> Flow {
        let previous = self.original.replace(result.filename.clone());
        self.revision = Some(result.revision);
        self.saved = true;
        self.initial = self.values();
        match result.publish_error {
            Some(error) => {
                let message =
                    Message::new("Guardado. La copia de MITO no se pudo actualizar: {p1}")
                        .arg("p1", &error);
                self.message.error(tr.tr(&message));
            }
            None => self
                .message
                .status(tr.text("Guardado y disponible en MITO.")),
        }
        if let Some(cleanup) = result.cleanup_error {
            let joined = format!("{}\n{cleanup}", self.message.text());
            self.message.error(joined);
        }
        if !git {
            return Flow::Stay;
        }
        let mut preferred: BTreeSet<String> = BTreeSet::new();
        preferred.insert(result.filename.clone());
        preferred.insert("pocketool.json".to_owned());
        preferred.extend(previous);
        let launchers: Vec<String> = preferred
            .iter()
            .filter_map(|name| name.strip_suffix(".ps1").map(|stem| format!("{stem}.cmd")))
            .collect();
        preferred.extend(launchers);
        match GitDialog::new(env, tr, &self.package, preferred) {
            Ok(dialog) => Flow::Push(Box::new(dialog)),
            Err(error) => {
                self.message.error(describe(&error, tr));
                Flow::Stay
            }
        }
    }

    fn poll(&mut self, env: &Env, tr: &Translator) -> Option<Flow> {
        let job = self.job.as_ref()?;
        let Polled::Done(result) = job.poll(tr) else {
            return None;
        };
        self.job = None;
        match result {
            Ok(Output::Saved { result, git }) => Some(self.saved(env, tr, result, git)),
            Ok(Output::Opened) => {
                self.message.error("");
                None
            }
            Err(error) => {
                self.message.error(error);
                None
            }
        }
    }

    fn press(&mut self, id: &str, env: &Env, tr: &Translator) -> Flow {
        match id {
            CLOSE | CLOSE_BOTTOM => return self.close(),
            FOLDER => self.open_folder(env, tr),
            SAVE => self.save(env, tr, false),
            GIT if self.can_review => self.save(env, tr, true),
            _ => {}
        }
        Flow::Stay
    }
}

impl Screen for CommandEditor {
    fn render(&mut self, frame: &mut Frame, screen: Rect, ui: &mut Ui) {
        let busy = self.job.is_some();
        let tr = ui.tr;
        let inner = panel(frame, screen, Size::Percent(95));
        let width = inner_width(screen);
        let location = format!("{} · {}", self.package, self.folder.display());
        let hint = tr.text(HINT).to_owned();
        let mut stack = Stack::new(inner);
        let top = stack.take(header::HEIGHT);
        header::render(frame, top, ui, "Editar comando", CLOSE);
        let located = stack.take(rows(&location, width));
        super::paragraph(frame, located, &location, theme::panel());
        let fields = stack.take(1);
        stack.gap(1);
        let fixed = rows(&hint, width) + self.message.height(width) + 1 + 1;
        let editor_height = stack
            .remaining_height()
            .saturating_sub(fixed)
            .max(MIN_EDITOR);
        let editor = stack.take(editor_height);
        stack.gap(1);
        let hint_rows = stack.take(rows(&hint, width));
        super::paragraph(frame, hint_rows, &hint, theme::panel());
        self.message.render(frame, &mut stack);
        let buttons = stack.take(1);

        let cells = Layout::horizontal([Constraint::Fill(2), Constraint::Fill(1)])
            .spacing(1)
            .split(fields);
        self.name.disabled = busy;
        self.name.render(frame, cells[0], ui);
        self.kind.disabled = busy;
        self.kind.render(frame, cells[1], ui);
        self.content.render(frame, editor, ui);
        let cells = Layout::horizontal([
            Constraint::Fill(2),
            Constraint::Fill(2),
            Constraint::Fill(3),
            Constraint::Fill(2),
        ])
        .spacing(1)
        .split(buttons);
        Button::new(FOLDER, tr.text("Abrir carpeta"))
            .disabled(busy)
            .render(frame, cells[0], ui);
        Button::new(SAVE, tr.text("Guardar"))
            .variant(Variant::Primary)
            .disabled(busy)
            .render(frame, cells[1], ui);
        Button::new(GIT, tr.text("Guardar y revisar Git"))
            .disabled(busy || !self.can_review)
            .render(frame, cells[2], ui);
        Button::new(CLOSE_BOTTOM, tr.text("Cerrar"))
            .disabled(busy)
            .render(frame, cells[3], ui);
        self.kind.render_overlay(frame, ui);
    }

    fn handle(&mut self, input: &Input, context: &mut Context, env: &Env) -> Flow {
        if let Some(flow) = self.poll(env, context.tr) {
            return flow;
        }
        if self.job.is_some() {
            return Flow::Stay;
        }
        if let Some(event) = open_select(&mut [&mut self.kind], &self.focus, input) {
            if event.is_some() {
                self.kind_changed();
            }
            return Flow::Stay;
        }
        let focused = self.focus.focused().map(str::to_owned);
        let in_editor = focused.as_deref() == Some(CONTENT);
        if input.is(KeyCode::Esc) {
            if in_editor {
                // Esc saca el foco del editor (Tab indenta dentro de él).
                self.focus.next();
                return Flow::Stay;
            }
            return self.close();
        }
        let in_field = matches!(focused.as_deref(), Some(NAME | KIND));
        if !in_editor && navigate(&mut self.focus, input, !in_field) {
            return Flow::Stay;
        }
        let Some(id) = target(&mut self.focus, input) else {
            return Flow::Stay;
        };
        let clicked = match input {
            Input::Click { column, row } => Some((*column, *row)),
            _ => None,
        };
        match id.as_str() {
            CONTENT => {
                match clicked {
                    Some((column, row)) => {
                        self.content.click(column, row);
                    }
                    None => {
                        self.content.handle(input);
                    }
                }
                Flow::Stay
            }
            NAME => {
                match clicked {
                    Some((column, _)) => self.name.click(column),
                    None => {
                        if let Some(WidgetEvent::Submitted(_)) = self.name.handle(input) {
                            // Intro envía el botón principal.
                            return self.press(SAVE, env, context.tr);
                        }
                    }
                }
                Flow::Stay
            }
            KIND => {
                if let Some(Some(WidgetEvent::Changed(_))) =
                    drive_select(&mut [&mut self.kind], KIND, input)
                {
                    self.kind_changed();
                }
                Flow::Stay
            }
            button if clicked.is_some() || input.is_activation() => {
                self.press(button, env, context.tr)
            }
            _ => Flow::Stay,
        }
    }

    fn tick(&mut self, context: &mut Context, env: &Env) -> Flow {
        self.poll(env, context.tr).unwrap_or(Flow::Stay)
    }

    fn resume(&mut self, back: Back, _context: &mut Context, _env: &Env) -> Flow {
        match back {
            Back::Discard(true) => Flow::Close(Back::Saved(self.saved)),
            _ => Flow::Stay,
        }
    }

    fn focus(&mut self) -> &mut Focus {
        &mut self.focus
    }

    fn busy(&self) -> bool {
        self.job.is_some()
    }

    fn name(&self) -> &'static str {
        "CommandEditor"
    }

    fn as_any(&mut self) -> &mut dyn Any {
        self
    }
}

impl CommandEditor {
    /// Estado de los campos para las pruebas: `(nombre, tipo, contenido)`.
    #[cfg(test)]
    pub(super) fn current(&self) -> Values {
        self.values()
    }

    /// Escribe el nombre y el contenido como lo haría el usuario (para las pruebas).
    #[cfg(test)]
    pub(super) fn set(&mut self, name: &str, content: &str) {
        self.name.set_value(name);
        self.content.set_text(content);
    }

    /// Texto del editor (para las pruebas).
    #[cfg(test)]
    pub(super) fn content_text(&self) -> String {
        self.content.text()
    }
}

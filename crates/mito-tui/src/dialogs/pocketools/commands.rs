//! `PackageCommandsDialog`: el centro de un paquete (comandos, acceso directo, Git).

use std::any::Any;
use std::path::PathBuf;
use std::sync::Arc;

use crossterm::event::KeyCode;
use mito_core::Message;
use mito_core::storage::inside;
use mito_engine::pocketools::authoring::{
    commands, edit_local_copy, is_repository, open_source_with, read_script, source_folder,
};
use mito_engine::pocketools::execution::target;
use mito_engine::pocketools::sources;
use mito_i18n::Translator;
use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};

use super::editor::CommandEditor;
use super::git::GitDialog;
use super::shortcut::ShortcutScreen;
use super::{
    Back, Env, Flow, Job, Polled, Screen, StatusLine, inner_width, panel, paragraph, rows,
    static_text, target as input_target,
};
use crate::dialogs::{Context, ShortcutDialog, drive_select, navigate, open_select};
use crate::input::Input;
use crate::model::describe;
use crate::theme;
use crate::widgets::{Button, Focus, Select, Stack, Ui, Variant, header};

const CLOSE: &str = "commands-close";
const FOLDER: &str = "commands-folder";
const ENTRY: &str = "commands-entry";
const PROFILE: &str = "commands-profile";
const NEW: &str = "commands-new";
const EDIT: &str = "commands-edit";
const SHORTCUT: &str = "commands-shortcut";
const RUN: &str = "commands-run";
const GIT: &str = "commands-git";
const SOURCE: &str = "commands-source";

const PROFILE_LABEL: &str = "Profile de referencia y acceso directo";
const SOURCE_HELP: &str = "Editar copia local conserva los archivos y descarga el historial Git. Después, gestiona las actualizaciones desde Git.";

/// Resultado de un trabajo del centro del paquete.
enum Output {
    /// Contenido y revisión de un comando para editarlo.
    Edit {
        filename: String,
        content: String,
        revision: String,
    },
    /// El comando existe: se puede abrir el diálogo del acceso directo.
    Target(String),
    /// Se creó la copia local editable.
    Source,
    /// Se abrió la carpeta en el Explorador.
    Folder,
    /// Ruta del acceso directo creado.
    Link(String),
    /// Se lanzó el comando en una pestaña.
    Run,
}

/// `PackageCommandsDialog(engine, package, profile)`.
pub(super) struct PackageCommandsDialog {
    focus: Focus,
    package: String,
    folder: Option<PathBuf>,
    path_text: String,
    entry: Select<String>,
    profile: Select<String>,
    can_review: bool,
    message: StatusLine,
    job: Option<Job<Output>>,
    /// `(profile, comando)` del diálogo de acceso directo abierto.
    pending: Option<(String, String)>,
}

impl PackageCommandsDialog {
    /// Centro de `package` con `profile` como profile de referencia. Un paquete de
    /// solo lectura (por URL) no tiene carpeta de trabajo: se muestra su origen y
    /// «Editar copia local». Los errores se muestran en el propio diálogo.
    pub(super) fn new(env: &Env, tr: &Translator, package: &str, profile: Option<&str>) -> Self {
        let mut dialog = Self {
            focus: Focus::new(),
            package: package.to_owned(),
            folder: None,
            path_text: String::new(),
            entry: Select::new(ENTRY, Vec::new(), None),
            profile: Select::new(PROFILE, Vec::new(), None),
            can_review: false,
            message: StatusLine::default(),
            job: None,
            pending: None,
        };
        dialog.build(env, tr, profile);
        dialog
    }

    /// `compose`: carpeta, comandos y profiles.
    fn build(&mut self, env: &Env, tr: &Translator, profile: Option<&str>) {
        self.folder = source_folder(&env.engine, &self.package).ok();
        self.can_review = self.folder.as_deref().is_some_and(is_repository);
        let layout = env.engine.layout();
        self.path_text = match &self.folder {
            Some(folder) => folder.display().to_string(),
            None => sources(layout)
                .ok()
                .and_then(|configured| configured.get(&self.package).map(str::to_owned))
                .unwrap_or_default(),
        };
        let listing = match &self.folder {
            Some(folder) => Ok(commands(folder)),
            None => inside(&layout.pocketools(), &self.package).map(|path| commands(&path)),
        };
        let names = listing.unwrap_or_else(|error| {
            self.message.error(describe(&error.into(), tr));
            Vec::new()
        });
        self.entry = Select::new(
            ENTRY,
            names.into_iter().map(|name| (name.clone(), name)).collect(),
            None,
        )
        .with_prompt(tr.text("Selecciona un comando"));
        let profiles = env.engine.profiles();
        let selected = profile.and_then(|wanted| profiles.iter().position(|name| name == wanted));
        self.profile = Select::new(
            PROFILE,
            profiles
                .into_iter()
                .map(|name| (name.clone(), name))
                .collect(),
            selected,
        )
        .with_prompt(tr.text("Selecciona un profile"));
    }

    /// Profile elegido, si lo hay.
    fn profile_value(&self) -> Option<String> {
        self.profile
            .value()
            .filter(|name| !name.is_empty())
            .cloned()
    }

    /// Comando elegido, si lo hay.
    fn entry_value(&self) -> Option<String> {
        self.entry.value().filter(|name| !name.is_empty()).cloned()
    }

    /// `refresh_commands`: vuelve a leer la carpeta y los comandos, conservando el
    /// profile elegido.
    fn refresh(&mut self, env: &Env, tr: &Translator) {
        let profile = self.profile_value();
        self.message.error("");
        self.build(env, tr, profile.as_deref());
    }

    fn require_entry(&self, tr: &Translator) -> Result<String, String> {
        self.entry_value()
            .ok_or_else(|| tr.text("Selecciona un comando").to_owned())
    }

    fn require_profile(&self, tr: &Translator) -> Result<String, String> {
        self.profile_value()
            .ok_or_else(|| tr.text("Selecciona un profile").to_owned())
    }

    fn start(
        &mut self,
        env: &Env,
        tr: &Translator,
        work: impl FnOnce(&mito_engine::Engine) -> mito_engine::Result<Output> + Send + 'static,
    ) {
        self.message.status(tr.text("Procesando…"));
        self.job = Some(Job::spawn(env, tr, "pocketools.authoring", None, work));
    }

    fn poll(&mut self, env: &Env, tr: &Translator) -> Option<Flow> {
        let job = self.job.as_ref()?;
        let Polled::Done(result) = job.poll(tr) else {
            return None;
        };
        self.job = None;
        let output = match result {
            Ok(output) => output,
            Err(error) => {
                self.message.error(error);
                return None;
            }
        };
        self.message.error("");
        match output {
            Output::Edit {
                filename,
                content,
                revision,
            } => {
                let profile = self.profile_value();
                Some(self.open_editor(
                    env,
                    tr,
                    Some(&filename),
                    &content,
                    Some(revision),
                    profile.as_deref(),
                ))
            }
            Output::Target(filename) => {
                let profile = self.profile_value().unwrap_or_default();
                match ShortcutDialog::for_pocketool(&env.engine) {
                    Ok(dialog) => {
                        self.pending = Some((profile, filename));
                        Some(Flow::Push(Box::new(ShortcutScreen::new(dialog))))
                    }
                    Err(error) => {
                        self.message.error(describe(&error, tr));
                        None
                    }
                }
            }
            Output::Source => {
                self.refresh(env, tr);
                None
            }
            Output::Link(path) => {
                let message = Message::new("Acceso creado: {p1}").arg("p1", &path);
                self.message.status(tr.tr(&message));
                None
            }
            Output::Folder | Output::Run => None,
        }
    }

    fn open_editor(
        &mut self,
        env: &Env,
        tr: &Translator,
        filename: Option<&str>,
        content: &str,
        revision: Option<String>,
        profile: Option<&str>,
    ) -> Flow {
        match CommandEditor::new(env, tr, &self.package, filename, content, revision, profile) {
            Ok(editor) => Flow::Push(Box::new(editor)),
            Err(error) => {
                self.message.error(describe(&error, tr));
                Flow::Stay
            }
        }
    }

    fn press(&mut self, id: &str, env: &Env, tr: &Translator) -> Flow {
        let package = self.package.clone();
        match id {
            CLOSE => return Flow::Close(Back::Done),
            SOURCE => {
                self.start(env, tr, move |engine| {
                    edit_local_copy(engine, &package).map(|_| Output::Source)
                });
            }
            NEW => {
                let profile = self.profile_value();
                return self.open_editor(env, tr, None, "", None, profile.as_deref());
            }
            FOLDER => {
                let integration = Arc::clone(&env.integration);
                self.start(env, tr, move |engine| {
                    open_source_with(engine, &package, |folder| (integration.open_folder)(folder))?;
                    Ok(Output::Folder)
                });
            }
            GIT => match GitDialog::new(env, tr, &package, std::iter::empty()) {
                Ok(dialog) => return Flow::Push(Box::new(dialog)),
                Err(error) => self.message.error(describe(&error, tr)),
            },
            EDIT => match self.require_entry(tr) {
                Ok(filename) => self.start(env, tr, move |engine| {
                    let (content, revision) = read_script(engine, &package, &filename)?;
                    Ok(Output::Edit {
                        filename,
                        content,
                        revision,
                    })
                }),
                Err(text) => self.message.error(text),
            },
            SHORTCUT => match self.require_entry(tr).and_then(|filename| {
                self.require_profile(tr)?;
                Ok(filename)
            }) {
                Ok(filename) => self.start(env, tr, move |engine| {
                    target(engine, &package, Some(&filename))?;
                    Ok(Output::Target(filename))
                }),
                Err(text) => self.message.error(text),
            },
            RUN => match self.require_entry(tr).and_then(|filename| {
                let profile = self.require_profile(tr)?;
                Ok((filename, profile))
            }) {
                Ok((filename, profile)) => {
                    let integration = Arc::clone(&env.integration);
                    self.start(env, tr, move |engine| {
                        target(engine, &package, Some(&filename))?;
                        (integration.run_pocketool)(engine, &profile, &package, &filename)?;
                        Ok(Output::Run)
                    });
                }
                Err(text) => self.message.error(text),
            },
            _ => {}
        }
        Flow::Stay
    }

    /// Resultado de elegir el acceso directo: crea el acceso en un hilo.
    fn link(&mut self, env: &Env, tr: &Translator, choice: crate::dialogs::ShortcutChoice) {
        let Some((profile, filename)) = self.pending.take() else {
            return;
        };
        let package = self.package.clone();
        let integration = Arc::clone(&env.integration);
        self.start(env, tr, move |engine| {
            let path = (integration.link_pocketool)(
                engine,
                &profile,
                &package,
                &filename,
                &choice.badge,
                &choice.color,
                &choice.arguments,
            )?;
            Ok(Output::Link(path.display().to_string()))
        });
    }
}

impl Screen for PackageCommandsDialog {
    fn render(&mut self, frame: &mut Frame, screen: Rect, ui: &mut Ui) {
        let busy = self.job.is_some();
        let tr = ui.tr;
        let width = inner_width(screen);
        let label = tr.text(PROFILE_LABEL).to_owned();
        let help = tr.text(SOURCE_HELP).to_owned();
        let read_only = self.folder.is_none();
        let path_width = width.saturating_sub(18 + 2);
        let mut content = header::HEIGHT
            + rows(&self.path_text, path_width).max(1)
            + 1
            + 2
            + 1
            + rows(&label, width)
            + 1
            + 2
            + 2
            + 1
            + 1
            + self.message.height(width);
        content += 1; // «Revisar Git» y su margen
        if read_only {
            content += rows(&help, width) + 1 + 1 + 1;
        }
        let inner = panel(frame, screen, super::auto(content));
        let mut stack = Stack::new(inner);
        let top = stack.take(header::HEIGHT);
        header::render(frame, top, ui, &self.package, CLOSE);
        let location = stack.take(rows(&self.path_text, path_width).max(1));
        let cells = Layout::horizontal([Constraint::Fill(1), Constraint::Length(18)])
            .spacing(2)
            .split(location);
        paragraph(frame, cells[0], &self.path_text, theme::panel());
        Button::new(FOLDER, tr.text("Abrir carpeta"))
            .disabled(busy || read_only)
            .render(frame, cells[1], ui);
        stack.gap(1);
        self.entry.disabled = busy;
        self.entry.render(frame, stack.take(1), ui);
        stack.gap(1);
        static_text(frame, &mut stack, &label);
        stack.gap(1);
        self.profile.disabled = busy;
        self.profile.render(frame, stack.take(1), ui);
        stack.gap(1);
        let selected = self.entry_value().is_some();
        let has_profile = self.profile_value().is_some();
        let cells = Layout::horizontal([Constraint::Fill(1); 4])
            .spacing(1)
            .split(stack.take(1));
        Button::new(NEW, tr.text("Nuevo comando"))
            .variant(Variant::Primary)
            .disabled(busy || read_only)
            .render(frame, cells[0], ui);
        Button::new(EDIT, tr.text("Editar"))
            .disabled(busy || !selected || read_only)
            .render(frame, cells[1], ui);
        Button::new(SHORTCUT, tr.text("Acceso directo"))
            .disabled(busy || !selected || !has_profile)
            .render(frame, cells[2], ui);
        Button::new(RUN, tr.text("Ejecutar"))
            .disabled(busy || !selected || !has_profile)
            .render(frame, cells[3], ui);
        stack.gap(1);
        let git = stack.take(1);
        Button::new(GIT, tr.text("Revisar Git"))
            .disabled(busy || read_only || !self.can_review)
            .render(
                frame,
                Rect::new(git.x, git.y, git.width.min(22), git.height),
                ui,
            );
        if read_only {
            stack.gap(1);
            static_text(frame, &mut stack, &help);
            stack.gap(1);
            let source = stack.take(1);
            Button::new(SOURCE, tr.text("Editar copia local"))
                .disabled(busy)
                .render(
                    frame,
                    Rect::new(source.x, source.y, source.width.min(26), 1),
                    ui,
                );
        }
        stack.gap(1);
        self.message.render(frame, &mut stack);
        self.entry.render_overlay(frame, ui);
        self.profile.render_overlay(frame, ui);
    }

    fn handle(&mut self, input: &Input, context: &mut Context, env: &Env) -> Flow {
        if let Some(flow) = self.poll(env, context.tr) {
            return flow;
        }
        if self.job.is_some() {
            return Flow::Stay;
        }
        if open_select(
            &mut [&mut self.entry, &mut self.profile],
            &self.focus,
            input,
        )
        .is_some()
        {
            return Flow::Stay;
        }
        if input.is(KeyCode::Esc) {
            return Flow::Close(Back::Done);
        }
        let in_select = matches!(self.focus.focused(), Some(ENTRY | PROFILE));
        if navigate(&mut self.focus, input, !in_select) {
            return Flow::Stay;
        }
        let Some(id) = input_target(&mut self.focus, input) else {
            return Flow::Stay;
        };
        if drive_select(&mut [&mut self.entry, &mut self.profile], &id, input).is_some() {
            return Flow::Stay;
        }
        if matches!(input, Input::Click { .. }) || input.is_activation() {
            return self.press(&id, env, context.tr);
        }
        Flow::Stay
    }

    fn tick(&mut self, context: &mut Context, env: &Env) -> Flow {
        self.poll(env, context.tr).unwrap_or(Flow::Stay)
    }

    fn resume(&mut self, back: Back, context: &mut Context, env: &Env) -> Flow {
        match back {
            Back::Saved(_) => self.refresh(env, context.tr),
            Back::Shortcut(Some(choice)) => self.link(env, context.tr, choice),
            Back::Shortcut(None) => self.pending = None,
            _ => {}
        }
        Flow::Stay
    }

    fn focus(&mut self) -> &mut Focus {
        &mut self.focus
    }

    fn busy(&self) -> bool {
        self.job.is_some()
    }

    fn name(&self) -> &'static str {
        "PackageCommandsDialog"
    }

    fn as_any(&mut self) -> &mut dyn Any {
        self
    }
}

impl PackageCommandsDialog {
    /// Selector de comandos (para las pruebas).
    #[cfg(test)]
    pub(super) fn entry_mut(&mut self) -> &mut Select<String> {
        &mut self.entry
    }

    /// Selector de profile (para las pruebas).
    #[cfg(test)]
    pub(super) fn profile_mut(&mut self) -> &mut Select<String> {
        &mut self.profile
    }

    /// ¿Hay carpeta de trabajo? (para las pruebas).
    #[cfg(test)]
    pub(super) fn has_folder(&self) -> bool {
        self.folder.is_some()
    }

    /// Vuelve a leer comandos y carpeta (`refresh_commands`, para las pruebas).
    #[cfg(test)]
    pub(super) fn refresh_for_test(&mut self, env: &Env, tr: &Translator) {
        self.refresh(env, tr);
    }
}

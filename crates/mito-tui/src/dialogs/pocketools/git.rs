//! `GitDialog`: revisión, selección de archivos, commit y subida.

use std::any::Any;
use std::collections::BTreeSet;
use std::path::PathBuf;

use crossterm::event::KeyCode;
use mito_core::Message;
use mito_engine::Result;
use mito_engine::pocketools::authoring::source_folder;
use mito_engine::pocketools::git::{CommitResult, Review, commit, review};
use mito_i18n::Translator;
use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};

use super::{
    Back, Env, Flow, Job, Polled, Screen, StatusLine, inner_width, panel, paragraph, rows,
    scroll_to, static_text, target,
};
use crate::dialogs::{Context, navigate};
use crate::input::Input;
use crate::theme;
use crate::widgets::modal::Size;
use crate::widgets::{Button, Checkbox, Focus, Stack, TextInput, Ui, WidgetEvent, header};

const CLOSE: &str = "git-close";
const FILE_PREFIX: &str = "git-file-";
const MESSAGE: &str = "git-message";
const URL: &str = "git-url";
const REFRESH: &str = "git-refresh";
const COMMIT: &str = "git-commit";
const PUSH: &str = "git-push";
const UPLOAD: &str = "git-upload";

const HINT: &str = "Selecciona los archivos del commit. Los demás cambios se conservan.";
const NOTE: &str = "La subida incluye todos los commits pendientes de esta rama.";
const NO_CHANGES: &str = "Sin cambios. Puedes reintentar la subida de commits pendientes.";
/// Filas mínimas de la lista de archivos (`min-height: 5`).
const MIN_FILES: u16 = 5;

/// Resultado de un trabajo de Git.
enum Output {
    Review(Review),
    Commit(CommitResult),
}

/// `GitDialog(engine, package, preferred)`.
pub(super) struct GitDialog {
    focus: Focus,
    preferred: BTreeSet<String>,
    folder: PathBuf,
    reviewed: Option<Review>,
    branch: String,
    files: Vec<Checkbox>,
    offset: usize,
    commit_message: TextInput,
    url: TextInput,
    /// Con `origin` ya configurado, la URL es de solo lectura.
    url_locked: bool,
    message: StatusLine,
    job: Option<Job<Output>>,
}

impl GitDialog {
    /// Abre el diálogo y pide la primera revisión. `preferred` son las rutas marcadas
    /// por defecto.
    ///
    /// # Errors
    ///
    /// «Este paquete necesita una carpeta de trabajo local para editarlo.» y los de
    /// `source_folder`.
    pub(super) fn new(
        env: &Env,
        tr: &Translator,
        package: &str,
        preferred: impl IntoIterator<Item = String>,
    ) -> Result<Self> {
        let folder = source_folder(&env.engine, package)?;
        let mut dialog = Self {
            focus: Focus::new(),
            preferred: preferred.into_iter().collect(),
            folder,
            reviewed: None,
            branch: String::new(),
            files: Vec::new(),
            offset: 0,
            commit_message: TextInput::new(MESSAGE)
                .with_value(format!("Pocketools: {package}"))
                .with_placeholder(tr.text("Mensaje del commit")),
            url: TextInput::new(URL).with_placeholder(tr.text("URL Git HTTP/HTTPS")),
            url_locked: false,
            message: StatusLine::default(),
            job: None,
        };
        dialog.refresh(env, tr);
        Ok(dialog)
    }

    /// `refresh_review`: vuelve a revisar el repositorio.
    fn refresh(&mut self, env: &Env, tr: &Translator) {
        self.reviewed = None;
        let folder = self.folder.clone();
        self.message.status(tr.text("Procesando…"));
        self.job = Some(Job::spawn(
            env,
            tr,
            "pocketools.authoring",
            None,
            move |engine| review(engine, &folder).map(Output::Review),
        ));
    }

    /// `show_review` y `mount_changes`.
    fn show_review(&mut self, tr: &Translator, reviewed: Review) {
        let branch = Message::new("Rama: {p1}").arg("p1", &reviewed.branch);
        self.branch = tr.tr(&branch);
        self.url.set_value(reviewed.url.as_str());
        self.url_locked = !reviewed.url.is_empty();
        self.files = reviewed
            .changes
            .iter()
            .enumerate()
            .map(|(index, item)| {
                Checkbox::new(
                    format!("{FILE_PREFIX}{index}"),
                    format!("{}  {}", item.status, item.path),
                    self.preferred.contains(&item.path),
                )
            })
            .collect();
        self.offset = 0;
        self.reviewed = Some(reviewed);
    }

    /// `git_done`.
    fn commit_done(&mut self, tr: &Translator, result: &CommitResult) {
        self.reviewed = None;
        match &result.push_error {
            Some(error) => {
                let message = Message::new(
                    "Los archivos y commits locales se conservan. Falló la subida: {p1}",
                )
                .arg("p1", error);
                self.message.error(tr.tr(&message));
            }
            None if result.pushed => self.message.status(tr.text("Cambios subidos.")),
            None => self.message.status(tr.text("Commit creado.")),
        }
    }

    fn poll(&mut self, tr: &Translator) {
        let Some(job) = &self.job else {
            return;
        };
        let Polled::Done(result) = job.poll(tr) else {
            return;
        };
        self.job = None;
        match result {
            Ok(Output::Review(reviewed)) => {
                self.message.error("");
                self.show_review(tr, reviewed);
            }
            Ok(Output::Commit(result)) => self.commit_done(tr, &result),
            Err(error) => self.message.error(error),
        }
    }

    /// Botones «Crear commit», «Commit y subir» y «Subir commits».
    fn send(&mut self, id: &str, env: &Env, tr: &Translator) {
        let Some(reviewed) = self.reviewed.clone() else {
            return;
        };
        let mut selected: Vec<String> = reviewed
            .changes
            .iter()
            .zip(&self.files)
            .filter(|(_, file)| file.value)
            .map(|(change, _)| change.path.clone())
            .collect();
        let message = self.commit_message.value.clone();
        let url = self.url.value.trim().to_owned();
        let push = id != COMMIT;
        if id == UPLOAD {
            selected.clear();
        } else if selected.is_empty() {
            self.message
                .error(tr.text("Selecciona los archivos que quieres incluir en el commit."));
            return;
        }
        let folder = self.folder.clone();
        self.message.status(tr.text("Procesando…"));
        self.job = Some(Job::spawn(
            env,
            tr,
            "pocketools.authoring",
            None,
            move |engine| {
                commit(engine, &folder, &reviewed, &selected, &message, &url, push)
                    .map(Output::Commit)
            },
        ));
    }

    fn press(&mut self, id: &str, env: &Env, tr: &Translator) -> Flow {
        match id {
            CLOSE => return Flow::Close(Back::Done),
            REFRESH => self.refresh(env, tr),
            COMMIT | PUSH | UPLOAD => self.send(id, env, tr),
            _ => {}
        }
        Flow::Stay
    }

    fn file_of(id: &str) -> Option<usize> {
        id.strip_prefix(FILE_PREFIX).and_then(|n| n.parse().ok())
    }

    fn commit_enabled(&self) -> bool {
        self.reviewed
            .as_ref()
            .is_some_and(|r| !r.changes.is_empty())
    }

    fn upload_enabled(&self) -> bool {
        self.reviewed.as_ref().is_some_and(|r| !r.head.is_empty())
    }
}

impl Screen for GitDialog {
    fn render(&mut self, frame: &mut Frame, screen: Rect, ui: &mut Ui) {
        let busy = self.job.is_some();
        let tr = ui.tr;
        let inner = panel(frame, screen, Size::Percent(90));
        let width = inner_width(screen);
        let folder = self.folder.display().to_string();
        let hint = tr.text(HINT).to_owned();
        let note = tr.text(NOTE).to_owned();
        let mut stack = Stack::new(inner);
        let top = stack.take(header::HEIGHT);
        header::render(frame, top, ui, "Revisar Git", CLOSE);
        static_text(frame, &mut stack, &folder);
        if !self.branch.is_empty() {
            static_text(frame, &mut stack, &self.branch);
        }
        static_text(frame, &mut stack, &hint);
        let fixed = 2 + 2 + rows(&note, width) + self.message.height(width) + 1;
        let list_height = stack
            .remaining_height()
            .saturating_sub(fixed)
            .max(MIN_FILES);
        let list = stack.take(list_height);
        self.commit_message.disabled = busy;
        self.url.disabled = busy || self.url_locked;

        let visible = usize::from(list.height);
        let focused = ui.focused().and_then(Self::file_of);
        self.offset = scroll_to(self.offset, focused, visible);
        if self.reviewed.as_ref().is_some_and(|r| r.changes.is_empty()) {
            paragraph(frame, list, tr.text(NO_CHANGES), theme::panel());
        }
        for (index, file) in self.files.iter_mut().enumerate() {
            file.disabled = busy;
            match index
                .checked_sub(self.offset)
                .filter(|slot| *slot < visible)
            {
                Some(slot) => {
                    let y = list.y + u16::try_from(slot).unwrap_or(0);
                    file.render(frame, Rect::new(list.x, y, list.width, 1), ui);
                }
                None if !busy => ui.focusable(&file.id, Rect::ZERO),
                None => {}
            }
        }
        self.commit_message.render(frame, stack.take(1), ui);
        stack.gap(1);
        self.url.render(frame, stack.take(1), ui);
        stack.gap(1);
        static_text(frame, &mut stack, &note);
        self.message.render(frame, &mut stack);
        let cells = Layout::horizontal([Constraint::Fill(1); 4])
            .spacing(1)
            .split(stack.take(1));
        Button::new(REFRESH, tr.text("Revisar cambios"))
            .disabled(busy)
            .render(frame, cells[0], ui);
        Button::new(COMMIT, tr.text("Crear commit"))
            .disabled(busy || !self.commit_enabled())
            .render(frame, cells[1], ui);
        Button::new(PUSH, tr.text("Commit y subir"))
            .disabled(busy || !self.commit_enabled())
            .render(frame, cells[2], ui);
        Button::new(UPLOAD, tr.text("Subir commits"))
            .disabled(busy || !self.upload_enabled())
            .render(frame, cells[3], ui);
    }

    fn handle(&mut self, input: &Input, context: &mut Context, env: &Env) -> Flow {
        self.poll(context.tr);
        if self.job.is_some() {
            return Flow::Stay;
        }
        if input.is(KeyCode::Esc) {
            return Flow::Close(Back::Done);
        }
        let in_field = matches!(self.focus.focused(), Some(MESSAGE | URL));
        if navigate(&mut self.focus, input, !in_field) {
            return Flow::Stay;
        }
        let Some(id) = target(&mut self.focus, input) else {
            return Flow::Stay;
        };
        let clicked = match input {
            Input::Click { column, .. } => Some(*column),
            _ => None,
        };
        match id.as_str() {
            MESSAGE | URL => {
                let field = if id == MESSAGE {
                    &mut self.commit_message
                } else {
                    &mut self.url
                };
                match clicked {
                    Some(column) => field.click(column),
                    None => {
                        if let Some(WidgetEvent::Submitted(_)) = field.handle(input) {
                            // Intro envía el botón principal: crear el commit.
                            self.send(COMMIT, env, context.tr);
                        }
                    }
                }
                Flow::Stay
            }
            file if Self::file_of(file).is_some() => {
                if (clicked.is_some() || input.is_activation())
                    && let Some(checkbox) = Self::file_of(file).and_then(|i| self.files.get_mut(i))
                {
                    checkbox.click();
                }
                Flow::Stay
            }
            button if clicked.is_some() || input.is_activation() => {
                self.press(button, env, context.tr)
            }
            _ => Flow::Stay,
        }
    }

    fn tick(&mut self, context: &mut Context, _env: &Env) -> Flow {
        self.poll(context.tr);
        Flow::Stay
    }

    fn focus(&mut self) -> &mut Focus {
        &mut self.focus
    }

    fn busy(&self) -> bool {
        self.job.is_some()
    }

    fn name(&self) -> &'static str {
        "GitDialog"
    }

    fn as_any(&mut self) -> &mut dyn Any {
        self
    }
}

impl GitDialog {
    /// Texto de la línea de estado o de error (para las pruebas).
    #[cfg(test)]
    pub(super) fn message_text(&self) -> &str {
        self.message.text()
    }

    /// Valor de las casillas de archivo (para las pruebas).
    #[cfg(test)]
    pub(super) fn checked(&self) -> Vec<bool> {
        self.files.iter().map(|file| file.value).collect()
    }
}

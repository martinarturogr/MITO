//! `PackageDialog`: «Crear carpeta de Pocketools».

use std::any::Any;

use crossterm::event::KeyCode;
use mito_core::storage::identifier;
use mito_engine::pocketools::authoring::create_package;
use mito_i18n::Translator;
use ratatui::Frame;
use ratatui::layout::Rect;

use super::{
    Back, Env, Flow, Job, Polled, Screen, StatusLine, auto, inner_width, panel, rows, static_text,
    target,
};
use crate::dialogs::{Context, navigate};
use crate::input::Input;
use crate::widgets::{Button, Checkbox, Focus, Stack, TextInput, Ui, Variant, WidgetEvent, header};

const CLOSE: &str = "package-close";
const NAME: &str = "package-name";
const INFO: &str = "package-info";
const GIT: &str = "package-git";
const URL: &str = "package-url";
const SAVE: &str = "package-save";
const CANCEL: &str = "package-cancel";

const NAME_HELP: &str = "La carpeta se creará dentro de pocketools de MITO.";
const URL_HELP: &str =
    "El repositorio remoto debe existir. MITO no crea repositorios en el servidor.";

/// `PackageDialog(engine)`.
pub(super) struct PackageDialog {
    focus: Focus,
    name: TextInput,
    info: TextInput,
    git: Checkbox,
    url: TextInput,
    destination: String,
    message: StatusLine,
    job: Option<Job<String>>,
    root: std::path::PathBuf,
}

impl PackageDialog {
    /// Diálogo vacío; la carpeta de destino es `pocketools` de la instancia.
    pub(super) fn new(env: &Env, tr: &Translator) -> Self {
        let root = env.engine.layout().pocketools();
        let mut url = TextInput::new(URL).with_placeholder(tr.text("URL Git HTTP/HTTPS"));
        url.disabled = true;
        Self {
            focus: Focus::new(),
            name: TextInput::new(NAME).with_placeholder(tr.text("Nombre de la carpeta")),
            info: TextInput::new(INFO).with_placeholder(tr.text("Descripción del paquete")),
            git: Checkbox::new(GIT, tr.text("Gestionar con Git"), false),
            url,
            destination: root.display().to_string(),
            message: StatusLine::default(),
            job: None,
            root,
        }
    }

    /// `package-name` cambió: la ruta de destino con el nombre válido o sin nombre.
    fn name_changed(&mut self) {
        let name = identifier(self.name.value.trim()).unwrap_or_default();
        self.destination = if name.is_empty() {
            self.root.display().to_string()
        } else {
            self.root.join(name).display().to_string()
        };
    }

    /// `perform(create_package, dismiss)`.
    fn save(&mut self, env: &Env, tr: &Translator) {
        let name = self.name.value.trim().to_owned();
        let description = self.info.value.clone();
        let url = self.url.value.trim().to_owned();
        let git = self.git.value;
        self.message.status(tr.text("Procesando…"));
        self.job = Some(Job::spawn(
            env,
            tr,
            "pocketools.authoring",
            None,
            move |engine| create_package(engine, &name, &description, git, &url),
        ));
    }

    fn poll(&mut self, tr: &Translator) -> Option<Flow> {
        let job = self.job.as_ref()?;
        let Polled::Done(result) = job.poll(tr) else {
            return None;
        };
        self.job = None;
        match result {
            Ok(name) => {
                self.message.error("");
                Some(Flow::Close(Back::Name(Some(name))))
            }
            Err(error) => {
                self.message.error(error);
                None
            }
        }
    }

    fn press(&mut self, id: &str, env: &Env, tr: &Translator) -> Flow {
        match id {
            CLOSE | CANCEL => Flow::Close(Back::Name(None)),
            SAVE => {
                self.save(env, tr);
                Flow::Stay
            }
            _ => Flow::Stay,
        }
    }
}

impl Screen for PackageDialog {
    fn render(&mut self, frame: &mut Frame, screen: Rect, ui: &mut Ui) {
        let busy = self.job.is_some();
        let width = inner_width(screen);
        let tr = ui.tr;
        let help = tr.text(NAME_HELP).to_owned();
        let url_help = tr.text(URL_HELP).to_owned();
        // Cabecera, nombre, ayuda, destino, descripción, casilla, URL, ayuda, error y
        // botones, con el hueco de 1 fila bajo cada campo.
        let height = header::HEIGHT
            + 2
            + rows(&help, width)
            + rows(&self.destination, width)
            + 2
            + 1
            + 2
            + rows(&url_help, width)
            + self.message.height(width)
            + 1
            + 1;
        let inner = panel(frame, screen, auto(height));
        let mut stack = Stack::new(inner);
        let top = stack.take(header::HEIGHT);
        header::render(frame, top, ui, "Crear carpeta de Pocketools", CLOSE);
        self.name.disabled = busy;
        self.name.render(frame, stack.take(1), ui);
        stack.gap(1);
        static_text(frame, &mut stack, &help);
        static_text(frame, &mut stack, &self.destination);
        self.info.disabled = busy;
        self.info.render(frame, stack.take(1), ui);
        stack.gap(1);
        self.git.disabled = busy;
        self.git.render(frame, stack.take(1), ui);
        self.url.disabled = busy || !self.git.value;
        self.url.render(frame, stack.take(1), ui);
        stack.gap(1);
        static_text(frame, &mut stack, &url_help);
        self.message.render(frame, &mut stack);
        let buttons = stack.take(1);
        let cells = crate::dialogs::layout::columns(buttons, 2, 1);
        Button::new(SAVE, tr.text("Crear carpeta"))
            .variant(Variant::Primary)
            .disabled(busy)
            .render(frame, cells[0], ui);
        Button::new(CANCEL, tr.text("Cancelar"))
            .disabled(busy)
            .render(frame, cells[1], ui);
    }

    fn handle(&mut self, input: &Input, context: &mut Context, env: &Env) -> Flow {
        if let Some(flow) = self.poll(context.tr) {
            return flow;
        }
        if self.job.is_some() {
            return Flow::Stay;
        }
        if input.is(KeyCode::Esc) {
            return Flow::Close(Back::Name(None));
        }
        let in_field = matches!(self.focus.focused(), Some(NAME | INFO | URL));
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
            NAME | INFO | URL => {
                let field = match id.as_str() {
                    NAME => &mut self.name,
                    INFO => &mut self.info,
                    _ => &mut self.url,
                };
                if let Some(column) = clicked {
                    field.click(column);
                    return Flow::Stay;
                }
                match field.handle(input) {
                    // Intro envía el botón principal, como en el resto de diálogos.
                    Some(WidgetEvent::Submitted(_)) => self.press(SAVE, env, context.tr),
                    Some(WidgetEvent::Changed(_)) if id == NAME => {
                        self.name_changed();
                        Flow::Stay
                    }
                    _ => Flow::Stay,
                }
            }
            GIT => {
                if clicked.is_some() || input.is_activation() {
                    self.git.click();
                    self.url.disabled = !self.git.value;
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
        self.poll(context.tr).unwrap_or(Flow::Stay)
    }

    fn focus(&mut self) -> &mut Focus {
        &mut self.focus
    }

    fn busy(&self) -> bool {
        self.job.is_some()
    }

    fn name(&self) -> &'static str {
        "PackageDialog"
    }

    fn as_any(&mut self) -> &mut dyn Any {
        self
    }
}

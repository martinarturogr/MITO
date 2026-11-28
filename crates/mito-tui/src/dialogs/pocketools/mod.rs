//! Pantalla de Pocketools (F10): `PocketoolsDialog`, `PackageDialog`, `DiscardDialog`,
//! `CommandEditor`, `GitDialog` y `PackageCommandsDialog` del original.
//!
//! Contrato: `docs/spec/modules/pocketools_ui.md` y `pocketools_api.md`. Los seis
//! diálogos se apilan dentro de un único [`PocketoolsFlow`], que es el [`Dialog`] que la
//! aplicación abre: cada pantalla devuelve un [`Flow`] (seguir, abrir otra encima o
//! cerrarse con un [`Back`]) y la de debajo lo recibe en [`Screen::resume`], que es la
//! continuación de `push_screen(…, callback)` de Textual.
//!
//! Todo lo que toca el disco, Git o el sistema corre en un hilo (`WorkDialog.perform`
//! del original): [`Job`] lanza la operación y la pantalla consulta su resultado en cada
//! entrada y en cada tic. Mientras hay un trabajo en curso la pantalla está `busy`: todos
//! los controles se dibujan deshabilitados y las entradas se ignoran. Lo que toca el
//! sistema (pestaña de MITO, acceso directo, Explorador) llega por [`Integration`].
//!
//! # Correcciones respecto al original (`pocketools_api.md`, ui F1–F4)
//!
//! - Los errores al abrir un diálogo se muestran dentro de él.
//! - `busy` no puede quedarse atascado: un hilo que muere cuenta como un error.
//! - Los errores de validación esperados (los que tienen mensaje traducible) no se
//!   registran como incidencias en `logs/mito.log`; sí los de E/S.
//! - Intro en un campo envía el botón principal; Tab en el editor indenta 4 espacios y
//!   Esc lo saca del editor (como el `TextArea` de Textual).

mod commands;
mod discard;
mod editor;
mod git;
mod list;
mod package;
mod shortcut;
#[cfg(test)]
mod tests;

use std::any::Any;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};

use mito_core::error_tracking::{self, Options};
use mito_engine::Engine;
use mito_i18n::Translator;
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::Style;
use ratatui::text::Line as TextLine;
use ratatui::widgets::Paragraph;

use super::{Context, Dialog, Outcome, Step};
use crate::input::Input;
use crate::integration::Integration;
use crate::model::describe;
use crate::theme;
use crate::widgets::modal::{self, Size};
use crate::widgets::{Focus, Stack, Ui, WidgetId, text};
use crate::worker::Report;

pub(crate) use list::PocketoolsDialog;

/// Mensaje de un hilo que murió sin responder (nunca debería ocurrir).
const LOST: &str = "Error interno";

/// Lo que comparten todas las pantallas del flujo.
pub(super) struct Env {
    /// Motor de la instancia (los hilos de trabajo lo comparten).
    pub engine: Arc<Engine>,
    /// Lo que toca el sistema: pestaña, acceso directo y Explorador.
    pub integration: Arc<Integration>,
    /// Canal del log de la aplicación (sincronización en segundo plano).
    pub reports: Option<Sender<Report>>,
    /// Profile seleccionado al abrir Pocketools.
    pub profile: Option<String>,
}

/// Qué devuelve una pantalla al procesar una entrada.
pub(super) enum Flow {
    /// Sigue abierta.
    Stay,
    /// Abre otra pantalla encima.
    Push(Box<dyn Screen>),
    /// Se cierra y avisa a la de debajo.
    Close(Back),
}

/// Respuesta de una pantalla hija a la que la abrió (`dismiss(valor)`).
pub(super) enum Back {
    /// Sin valor: `dismiss()`.
    Done,
    /// `PackageDialog`: nombre creado o `None` si se canceló.
    Name(Option<String>),
    /// `DiscardDialog`: `true` = descartar.
    Discard(bool),
    /// `CommandEditor`: hubo al menos un guardado.
    #[allow(
        dead_code,
        reason = "el original lo devuelve; solo lo leen las pruebas"
    )]
    Saved(bool),
    /// `ShortcutDialog`: letras, color y argumentos o `None` si se canceló.
    Shortcut(Option<super::ShortcutChoice>),
}

/// Una pantalla del flujo.
pub(super) trait Screen: Any {
    /// Dibuja la pantalla sobre `screen`.
    fn render(&mut self, frame: &mut Frame, screen: Rect, ui: &mut Ui);
    /// Procesa una entrada.
    fn handle(&mut self, input: &Input, context: &mut Context, env: &Env) -> Flow;
    /// Tic periódico: consulta el trabajo en curso.
    fn tick(&mut self, _context: &mut Context, _env: &Env) -> Flow {
        Flow::Stay
    }
    /// La pantalla que esta abrió se cerró con `back`.
    fn resume(&mut self, _back: Back, _context: &mut Context, _env: &Env) -> Flow {
        Flow::Stay
    }
    /// Foco y zonas.
    fn focus(&mut self) -> &mut Focus;
    /// ¿Hay un trabajo en curso?
    #[allow(dead_code, reason = "lo usan las pruebas")]
    fn busy(&self) -> bool {
        false
    }
    /// Nombre de la clase del original (para las pruebas).
    #[allow(dead_code, reason = "lo usan las pruebas")]
    fn name(&self) -> &'static str;
    /// La pantalla como `Any` (para las pruebas).
    #[allow(dead_code, reason = "lo usan las pruebas")]
    fn as_any(&mut self) -> &mut dyn Any;
}

/// El diálogo que abre la aplicación: una pila de pantallas de Pocketools.
pub struct PocketoolsFlow {
    env: Env,
    stack: Vec<Box<dyn Screen>>,
    /// Foco de reserva para la pila vacía (no ocurre mientras el diálogo está abierto).
    idle: Focus,
}

impl std::fmt::Debug for PocketoolsFlow {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PocketoolsFlow")
            .field("screens", &self.stack.len())
            .finish_non_exhaustive()
    }
}

impl PocketoolsFlow {
    /// `PocketoolsDialog(engine, profile)`. `reports` recibe el log de la sincronización
    /// (sin él, solo va a `logs/mito.log`). Si no se pueden leer los paquetes, el
    /// diálogo se abre igualmente y muestra el error.
    pub fn new(
        engine: Arc<Engine>,
        profile: Option<String>,
        integration: Arc<Integration>,
        reports: Option<Sender<Report>>,
        tr: &Translator,
    ) -> Self {
        let env = Env {
            engine,
            integration,
            reports,
            profile,
        };
        let root = PocketoolsDialog::new(&env, tr);
        Self::rooted(env, Box::new(root))
    }

    fn rooted(env: Env, root: Box<dyn Screen>) -> Self {
        Self {
            env,
            stack: vec![root],
            idle: Focus::new(),
        }
    }

    /// Sigue las órdenes de una pantalla hasta que el flujo queda quieto.
    fn apply(&mut self, mut flow: Flow, context: &mut Context) -> Step {
        loop {
            match flow {
                Flow::Stay => return Step::Stay,
                Flow::Push(screen) => {
                    self.stack.push(screen);
                    return Step::Stay;
                }
                Flow::Close(back) => {
                    self.stack.pop();
                    let Some(parent) = self.stack.last_mut() else {
                        return Step::Close(Outcome::Closed);
                    };
                    flow = parent.resume(back, context, &self.env);
                }
            }
        }
    }

    /// Nombre de la pantalla de arriba (para las pruebas).
    #[cfg(test)]
    pub(super) fn top_name(&self) -> &'static str {
        self.stack.last().map_or("", |screen| screen.name())
    }

    /// La pantalla de arriba como `T` (para las pruebas).
    #[cfg(test)]
    #[allow(clippy::expect_used, reason = "utilidad de prueba")]
    pub(super) fn top<T: 'static>(&mut self) -> &mut T {
        self.stack
            .last_mut()
            .and_then(|screen| screen.as_any().downcast_mut::<T>())
            .expect("la pantalla de arriba no es del tipo pedido")
    }

    /// Número de pantallas apiladas.
    #[cfg(test)]
    pub(super) fn depth(&self) -> usize {
        self.stack.len()
    }

    /// ¿Hay un trabajo en curso en la pantalla de arriba?
    #[cfg(test)]
    pub(super) fn is_busy(&self) -> bool {
        self.stack.last().is_some_and(|screen| screen.busy())
    }

    /// Pide al centro del paquete de arriba que vuelva a leer sus comandos (para las
    /// pruebas).
    #[cfg(test)]
    pub(super) fn refresh_hub(&mut self, tr: &Translator) {
        if let Some(hub) = self.stack.last_mut().and_then(|screen| {
            screen
                .as_any()
                .downcast_mut::<commands::PackageCommandsDialog>()
        }) {
            hub.refresh_for_test(&self.env, tr);
        }
    }
}

impl Dialog for PocketoolsFlow {
    fn render(&mut self, frame: &mut Frame, screen: Rect, ui: &mut Ui) {
        let last = self.stack.len().saturating_sub(1);
        for below in &mut self.stack[..last] {
            let mut lower = below.focus().frame(ui.tr);
            below.render(frame, screen, &mut lower);
        }
        if let Some(top) = self.stack.last_mut() {
            top.render(frame, screen, ui);
        }
    }

    fn handle(&mut self, input: &Input, context: &mut Context) -> Step {
        let flow = match self.stack.last_mut() {
            Some(top) => top.handle(input, context, &self.env),
            None => return Step::Close(Outcome::Closed),
        };
        self.apply(flow, context)
    }

    fn tick(&mut self, context: &mut Context) -> Step {
        let flow = match self.stack.last_mut() {
            Some(top) => top.tick(context, &self.env),
            None => return Step::Close(Outcome::Closed),
        };
        self.apply(flow, context)
    }

    fn focus(&mut self) -> &mut Focus {
        match self.stack.last_mut() {
            Some(top) => top.focus(),
            None => &mut self.idle,
        }
    }
}

/// Resultado de consultar un trabajo.
pub(super) enum Polled<T> {
    /// Sigue corriendo.
    Pending,
    /// Terminó: el valor o el texto del error ya traducido.
    Done(Result<T, String>),
}

/// Un trabajo en un hilo (`WorkDialog.background`).
pub(super) struct Job<T> {
    rx: Receiver<Result<T, String>>,
}

impl<T: Send + 'static> Job<T> {
    /// Lanza `operation` en un hilo. Un error con mensaje traducible es un error de
    /// validación esperado y no se registra; los demás (E/S, JSON) van a
    /// `logs/mito.log` como `operation` (corrección F3).
    pub fn spawn(
        env: &Env,
        tr: &Translator,
        operation: &'static str,
        component: Option<String>,
        work: impl FnOnce(&Engine) -> mito_engine::Result<T> + Send + 'static,
    ) -> Self {
        let (tx, rx) = channel();
        let engine = Arc::clone(&env.engine);
        let tr = tr.clone();
        std::thread::spawn(move || {
            let result = match catch_unwind(AssertUnwindSafe(|| work(&engine))) {
                Ok(Ok(value)) => Ok(value),
                Ok(Err(error)) => {
                    if error.message().is_none() {
                        let options = Options {
                            component: component.as_deref(),
                            ..Options::operation(operation)
                        };
                        let _ = error_tracking::capture(engine.layout(), &error, &options);
                    }
                    Err(describe(&error, &tr))
                }
                Err(_) => Err(tr.text(LOST).to_owned()),
            };
            let _ = tx.send(result);
        });
        Self { rx }
    }

    /// Consulta el resultado sin esperar. Un hilo que murió sin responder es un error.
    pub fn poll(&self, tr: &Translator) -> Polled<T> {
        match self.rx.try_recv() {
            Ok(result) => Polled::Done(result),
            Err(TryRecvError::Empty) => Polled::Pending,
            Err(TryRecvError::Disconnected) => Polled::Done(Err(tr.text(LOST).to_owned())),
        }
    }
}

/// La línea de estado o de error de un diálogo (`Static.pocketool-error`).
#[derive(Debug, Default, Clone)]
pub(super) struct StatusLine {
    text: String,
    error: bool,
}

/// Filas máximas de la línea de error (`max-height: 8`).
const MESSAGE_ROWS: u16 = 8;

impl StatusLine {
    /// `error(texto)`: el texto en rojo si no está vacío.
    pub fn error(&mut self, text: impl Into<String>) {
        self.text = text.into();
        self.error = !self.text.is_empty();
    }

    /// `status(texto)`: el texto sin la clase de error.
    pub fn status(&mut self, text: impl Into<String>) {
        self.text = text.into();
        self.error = false;
    }

    /// Texto actual.
    pub fn text(&self) -> &str {
        &self.text
    }

    /// ¿Es un error?
    #[allow(dead_code, reason = "lo usan las pruebas")]
    pub fn is_error(&self) -> bool {
        self.error
    }

    /// Filas que ocupa con `width` celdas de ancho.
    pub fn height(&self, width: u16) -> u16 {
        if self.text.is_empty() {
            0
        } else {
            text::height(&self.text, usize::from(width)).min(MESSAGE_ROWS)
        }
    }

    /// Reserva sus filas en `stack` y se dibuja.
    pub fn render(&self, frame: &mut Frame, stack: &mut Stack) {
        let width = stack.remaining().width;
        let rows = stack.take(self.height(width));
        let style = if self.error {
            Style::new().fg(theme::BADGE_ERROR).bg(theme::SIDEBAR)
        } else {
            theme::panel()
        };
        paragraph(frame, rows, &self.text, style);
    }
}

/// Dibuja `content` ajustado en `area` (se recorta lo que no cabe).
pub(super) fn paragraph(frame: &mut Frame, area: Rect, content: &str, style: Style) {
    let lines: Vec<TextLine> = text::wrap(content, usize::from(area.width))
        .into_iter()
        .take(usize::from(area.height))
        .map(TextLine::from)
        .collect();
    frame.render_widget(Paragraph::new(lines).style(style), area);
}

/// Texto ajustado: reserva sus filas en `stack` y lo dibuja.
pub(super) fn static_text(frame: &mut Frame, stack: &mut Stack, content: &str) {
    stack.text(frame, content, theme::panel());
}

/// Altura de un texto ajustado a `width`.
pub(super) fn rows(content: &str, width: u16) -> u16 {
    text::height(content, usize::from(width))
}

/// Panel `.pocketool-panel`: 90 %, máximo 120, borde `#b5dc64`. Devuelve el interior.
pub(super) fn panel(frame: &mut Frame, screen: Rect, height: Size) -> Rect {
    let area = modal::area(screen, Size::PercentMax(90, 120), height);
    modal::frame(frame, area, theme::BORDER)
}

/// Ancho interior de un panel en `screen` (para medir el contenido antes de dibujar).
pub(super) fn inner_width(screen: Rect) -> u16 {
    Size::PercentMax(90, 120)
        .resolve(screen.width)
        .saturating_sub(4)
}

/// Altura de un panel que pide `content` filas de contenido (más el borde).
pub(super) fn auto(content: u16) -> Size {
    Size::Auto(content.saturating_add(2))
}

/// Id sobre el que actúa una entrada: el del clic (que además enfoca) o el enfocado.
pub(super) fn target(focus: &mut Focus, input: &Input) -> Option<WidgetId> {
    match input {
        Input::Click { column, row } => {
            let id = focus.hit(*column, *row)?;
            focus.set(&id);
            Some(id)
        }
        Input::Key(_) | Input::Paste(_) => focus.focused().map(str::to_owned),
        Input::Scroll { .. } => None,
    }
}

/// Primera fila visible de una lista de `count` filas de `height` filas cada una en un
/// área de `viewport` filas, de modo que la fila `focused` se vea.
pub(super) fn scroll_to(offset: usize, focused: Option<usize>, viewport: usize) -> usize {
    let Some(focused) = focused else {
        return offset;
    };
    if viewport == 0 {
        return offset;
    }
    if focused < offset {
        focused
    } else if focused >= offset + viewport {
        focused + 1 - viewport
    } else {
        offset
    }
}

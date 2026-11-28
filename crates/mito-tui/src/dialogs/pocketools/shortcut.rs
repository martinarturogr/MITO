//! `ShortcutDialog` en modo Pocketools (`pocketool=True`) como pantalla del flujo.

use std::any::Any;

use ratatui::Frame;
use ratatui::layout::Rect;

use super::{Back, Env, Flow, Screen};
use crate::dialogs::{Context, Dialog, Outcome, ShortcutDialog, Step};
use crate::input::Input;
use crate::widgets::{Focus, Ui};

/// El diálogo de acceso directo: argumentos, letras y color, sin selector «Proceso».
pub(super) struct ShortcutScreen {
    dialog: ShortcutDialog,
}

impl ShortcutScreen {
    /// Envuelve un `ShortcutDialog::for_pocketool`.
    pub(super) fn new(dialog: ShortcutDialog) -> Self {
        Self { dialog }
    }
}

impl Screen for ShortcutScreen {
    fn render(&mut self, frame: &mut Frame, screen: Rect, ui: &mut Ui) {
        self.dialog.render(frame, screen, ui);
    }

    fn handle(&mut self, input: &Input, context: &mut Context, _env: &Env) -> Flow {
        match self.dialog.handle(input, context) {
            Step::Stay => Flow::Stay,
            Step::Close(Outcome::Shortcut(choice)) => Flow::Close(Back::Shortcut(Some(choice))),
            Step::Close(_) => Flow::Close(Back::Shortcut(None)),
        }
    }

    fn focus(&mut self) -> &mut Focus {
        self.dialog.focus()
    }

    fn name(&self) -> &'static str {
        "ShortcutDialog"
    }

    fn as_any(&mut self) -> &mut dyn Any {
        self
    }
}

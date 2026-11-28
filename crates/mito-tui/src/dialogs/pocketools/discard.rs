//! `DiscardDialog`: «Hay cambios sin guardar. ¿Descartarlos?».

use std::any::Any;

use ratatui::Frame;
use ratatui::layout::Rect;

use super::{Back, Env, Flow, Screen};
use crate::dialogs::Context;
use crate::dialogs::layout::Content;
use crate::dialogs::prompt::{Prompt, PromptButton};
use crate::input::Input;
use crate::theme;
use crate::widgets::modal::Size;
use crate::widgets::{Focus, Ui, Variant};

const CANCEL: &str = "discard-cancel";
const CONFIRM: &str = "discard-confirm";

/// Confirmación de cambios sin guardar. «Cancelar» y Esc dan `false`; «Descartar», `true`.
pub(super) struct DiscardDialog {
    prompt: Prompt,
}

impl DiscardDialog {
    /// Diálogo con el foco en «Cancelar».
    pub(super) fn new() -> Self {
        let buttons = vec![
            PromptButton {
                id: CANCEL,
                label: "Cancelar",
                variant: Variant::Default,
            },
            PromptButton {
                id: CONFIRM,
                label: "Descartar",
                variant: Variant::Warning,
            },
        ];
        Self {
            prompt: Prompt::new(buttons, CANCEL, Size::Cells(62), theme::BORDER),
        }
    }
}

impl Screen for DiscardDialog {
    fn render(&mut self, frame: &mut Frame, screen: Rect, ui: &mut Ui) {
        let mut content = Content::new();
        content.text(
            ui.tr.text("Hay cambios sin guardar. ¿Descartarlos?"),
            theme::panel(),
        );
        self.prompt
            .render(frame, screen, ui, &mut content, |_, _, _| {});
    }

    fn handle(&mut self, input: &Input, _context: &mut Context, _env: &Env) -> Flow {
        match self.prompt.handle(input) {
            Some(event) => Flow::Close(Back::Discard(event.confirms(CONFIRM))),
            None => Flow::Stay,
        }
    }

    fn focus(&mut self) -> &mut Focus {
        &mut self.prompt.focus
    }

    fn name(&self) -> &'static str {
        "DiscardDialog"
    }

    fn as_any(&mut self) -> &mut dyn Any {
        self
    }
}

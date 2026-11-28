//! Editor de texto multilínea (el `TextArea` de Textual del `CommandEditor`).
//!
//! Sin ajuste de línea, con números de línea a la izquierda y desplazamiento horizontal
//! y vertical que mantiene el cursor visible. El cursor se cuenta en caracteres (`char`)
//! y el dibujo, en celdas de pantalla.

use std::cell::Cell;

use crossterm::event::{KeyCode, KeyModifiers};
use ratatui::Frame;
use ratatui::layout::{Position, Rect};
use ratatui::style::Style;

use super::focus::{Ui, WidgetId};
use super::text;
use crate::input::Input;
use crate::theme;

/// Espacios que inserta Tab y que quita Mayús+Tab (`tab_behavior='indent'`).
const INDENT: usize = 4;
/// Filas que mueve un giro de la rueda.
const WHEEL_ROWS: usize = 3;
/// Altura que se asume para RePág/AvPág antes del primer dibujo.
const DEFAULT_PAGE: usize = 10;

/// Resultado de procesar una entrada.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Handled {
    /// El widget no la usa (Esc, Ctrl+tecla, F-teclas…): la pantalla decide qué hacer.
    Ignored,
    /// La consumió sin cambiar el texto (movimiento del cursor, rueda, clic).
    Consumed,
    /// La consumió y cambió el texto.
    Changed,
}

impl Handled {
    /// ¿Se consumió la entrada?
    pub fn consumed(self) -> bool {
        self != Self::Ignored
    }

    /// ¿Cambió el texto?
    pub fn changed(self) -> bool {
        self == Self::Changed
    }

    /// Resultado de una edición: consumida siempre, con cambio si `changed`.
    fn edit(changed: bool) -> Self {
        if changed {
            Self::Changed
        } else {
            Self::Consumed
        }
    }
}

/// Editor multilínea. Siempre hay al menos una línea; las líneas no contienen `\n` ni
/// `\r`, y el cursor `(row, col)` siempre es válido (`col` cuenta caracteres).
#[derive(Debug, Clone)]
pub struct TextArea {
    /// Id lógico.
    pub id: WidgetId,
    lines: Vec<String>,
    row: usize,
    col: usize,
    /// Columna deseada al mover el cursor en vertical.
    goal: usize,
    /// Tamaño total en bytes del texto tal como lo devuelve [`text`](Self::text).
    bytes: usize,
    max_bytes: Option<usize>,
    scroll_row: Cell<usize>,
    scroll_col: Cell<usize>,
    /// Si es `true`, el próximo dibujo desplaza la vista para mostrar el cursor.
    follow: Cell<bool>,
    area: Cell<Rect>,
    content: Cell<Rect>,
}

/// Normaliza saltos de línea: `\r\n` y `\r` sueltos pasan a `\n`.
fn normalize(text: &str) -> String {
    text.replace("\r\n", "\n").replace('\r', "\n")
}

fn byte_at(line: &str, chars: usize) -> usize {
    line.char_indices()
        .nth(chars)
        .map_or(line.len(), |(index, _)| index)
}

/// Celdas que ocupa un carácter al dibujarlo.
fn cell_width(c: char) -> usize {
    match c {
        '\t' => INDENT,
        c if c.is_control() => 1,
        c => text::width(c.encode_utf8(&mut [0; 4])),
    }
}

/// Parte de `line` visible entre las columnas `skip` y `skip + max`.
fn visible(line: &str, skip: usize, max: usize) -> String {
    let mut out = String::new();
    let mut col = 0;
    let mut used = 0;
    for c in line.chars() {
        let w = cell_width(c);
        if col + w <= skip && !(w == 0 && col == skip) {
            col += w;
            continue;
        }
        if col < skip {
            // Carácter ancho cortado por el borde izquierdo: se rellena.
            let pad = (col + w - skip).min(max - used);
            out.push_str(&" ".repeat(pad));
            used += pad;
            col += w;
            continue;
        }
        if used + w > max {
            break;
        }
        match c {
            '\t' => out.push_str(&" ".repeat(INDENT)),
            c if c.is_control() => out.push(' '),
            c => out.push(c),
        }
        used += w;
        col += w;
    }
    out
}

impl TextArea {
    /// Editor con `text` y el cursor al principio.
    pub fn new(id: impl Into<WidgetId>, text: &str) -> Self {
        let mut area = Self {
            id: id.into(),
            lines: vec![String::new()],
            row: 0,
            col: 0,
            goal: 0,
            bytes: 0,
            max_bytes: None,
            scroll_row: Cell::new(0),
            scroll_col: Cell::new(0),
            follow: Cell::new(true),
            area: Cell::new(Rect::ZERO),
            content: Cell::new(Rect::ZERO),
        };
        area.set_text(text);
        area
    }

    /// Limita el tamaño del texto en bytes (los saltos de línea cuentan 1).
    #[must_use]
    pub fn with_max_bytes(mut self, max_bytes: usize) -> Self {
        self.max_bytes = Some(max_bytes);
        self.clip_to_max();
        self
    }

    /// Texto completo, con las líneas unidas por `\n`.
    pub fn text(&self) -> String {
        self.lines.join("\n")
    }

    /// Sustituye el contenido (`load_text`): normaliza CRLF, respeta el límite y deja el
    /// cursor al principio.
    pub fn set_text(&mut self, text: &str) {
        let normalized = normalize(text);
        self.lines = normalized.split('\n').map(str::to_owned).collect();
        self.bytes = normalized.len();
        self.row = 0;
        self.col = 0;
        self.goal = 0;
        self.scroll_row.set(0);
        self.scroll_col.set(0);
        self.follow.set(true);
        self.clip_to_max();
    }

    /// Recorta el texto al límite de bytes, si lo hay.
    fn clip_to_max(&mut self) {
        let Some(max) = self.max_bytes else {
            return;
        };
        if self.bytes <= max {
            return;
        }
        let mut clipped = self.text();
        let mut end = max;
        while !clipped.is_char_boundary(end) {
            end -= 1;
        }
        clipped.truncate(end);
        self.lines = clipped.split('\n').map(str::to_owned).collect();
        self.bytes = clipped.len();
        self.row = self.row.min(self.lines.len() - 1);
        self.col = self.col.min(self.line_len(self.row));
        self.goal = self.col;
    }

    /// Límite de bytes, si lo hay.
    pub fn max_bytes(&self) -> Option<usize> {
        self.max_bytes
    }

    /// Tamaño del texto en bytes.
    pub fn len_bytes(&self) -> usize {
        self.bytes
    }

    /// ¿Está vacío?
    pub fn is_empty(&self) -> bool {
        self.bytes == 0
    }

    /// Número de líneas (al menos 1).
    pub fn line_count(&self) -> usize {
        self.lines.len()
    }

    /// Líneas del texto.
    pub fn lines(&self) -> &[String] {
        &self.lines
    }

    /// Cursor como `(línea, carácter)`, ambos desde 0.
    pub fn cursor(&self) -> (usize, usize) {
        (self.row, self.col)
    }

    /// Coloca el cursor, ajustado al rango válido.
    pub fn set_cursor(&mut self, row: usize, col: usize) {
        self.row = row.min(self.lines.len() - 1);
        self.col = col.min(self.line_len(self.row));
        self.goal = self.col;
        self.follow.set(true);
    }

    fn line_len(&self, row: usize) -> usize {
        self.lines[row].chars().count()
    }

    fn page(&self) -> usize {
        match usize::from(self.area.get().height) {
            0 => DEFAULT_PAGE,
            h => h,
        }
    }

    /// Inserta `text` en el cursor (CRLF normalizado a LF), respetando el límite de
    /// bytes. Devuelve si cambió algo.
    pub fn insert(&mut self, text: &str) -> bool {
        let normalized = normalize(text);
        let room = self
            .max_bytes
            .map_or(usize::MAX, |max| max.saturating_sub(self.bytes));
        let mut used = 0;
        let clipped: String = normalized
            .chars()
            .take_while(|c| {
                used += c.len_utf8();
                used <= room
            })
            .collect();
        if clipped.is_empty() {
            return false;
        }
        let at = byte_at(&self.lines[self.row], self.col);
        let tail = self.lines[self.row].split_off(at);
        let mut parts = clipped.split('\n');
        self.lines[self.row].push_str(parts.next().unwrap_or(""));
        let mut rest: Vec<String> = parts.map(str::to_owned).collect();
        if let Some(last) = rest.last_mut() {
            self.col = last.chars().count();
            last.push_str(&tail);
            let at = self.row + 1;
            self.row += rest.len();
            self.lines.splice(at..at, rest);
        } else {
            self.col = self.lines[self.row].chars().count();
            self.lines[self.row].push_str(&tail);
        }
        self.bytes += clipped.len();
        self.goal = self.col;
        true
    }

    fn backspace(&mut self) -> bool {
        if self.col > 0 {
            let start = byte_at(&self.lines[self.row], self.col - 1);
            let end = byte_at(&self.lines[self.row], self.col);
            self.lines[self.row].replace_range(start..end, "");
            self.bytes -= end - start;
            self.col -= 1;
        } else if self.row > 0 {
            let line = self.lines.remove(self.row);
            self.row -= 1;
            self.col = self.line_len(self.row);
            self.lines[self.row].push_str(&line);
            self.bytes -= 1;
        } else {
            return false;
        }
        self.goal = self.col;
        true
    }

    fn delete(&mut self) -> bool {
        if self.col < self.line_len(self.row) {
            let start = byte_at(&self.lines[self.row], self.col);
            let end = byte_at(&self.lines[self.row], self.col + 1);
            self.lines[self.row].replace_range(start..end, "");
            self.bytes -= end - start;
        } else if self.row + 1 < self.lines.len() {
            let next = self.lines.remove(self.row + 1);
            self.lines[self.row].push_str(&next);
            self.bytes -= 1;
        } else {
            return false;
        }
        true
    }

    /// Quita hasta [`INDENT`] espacios del principio de la línea del cursor.
    fn dedent(&mut self) -> bool {
        let line = &mut self.lines[self.row];
        let removed = line.chars().take(INDENT).take_while(|c| *c == ' ').count();
        if removed == 0 {
            return false;
        }
        line.replace_range(..removed, "");
        self.bytes -= removed;
        self.col = self.col.saturating_sub(removed);
        self.goal = self.col;
        true
    }

    fn move_vertical(&mut self, target: usize) {
        self.row = target.min(self.lines.len() - 1);
        self.col = self.goal.min(self.line_len(self.row));
    }

    fn left(&mut self) {
        if self.col > 0 {
            self.col -= 1;
        } else if self.row > 0 {
            self.row -= 1;
            self.col = self.line_len(self.row);
        }
        self.goal = self.col;
    }

    fn right(&mut self) {
        if self.col < self.line_len(self.row) {
            self.col += 1;
        } else if self.row + 1 < self.lines.len() {
            self.row += 1;
            self.col = 0;
        }
        self.goal = self.col;
    }

    /// Procesa una entrada cuando el editor tiene el foco.
    ///
    /// No consume Esc, Ctrl+tecla (salvo Ctrl+Inicio y Ctrl+Fin) ni Alt+tecla, para que
    /// los diálogos los usen.
    pub fn handle(&mut self, input: &Input) -> Handled {
        let outcome = match input {
            Input::Paste(pasted) => Handled::edit(self.insert(pasted)),
            Input::Click { column, row } => self.click(*column, *row),
            Input::Scroll { column, row, down } => {
                if !self.area.get().contains(Position::new(*column, *row)) {
                    return Handled::Ignored;
                }
                self.scroll_by(*down);
                return Handled::Consumed;
            }
            Input::Key(_) => self.handle_key(input),
        };
        if outcome.consumed() {
            self.follow.set(true);
        }
        outcome
    }

    fn handle_key(&mut self, input: &Input) -> Handled {
        let Input::Key(key) = input else {
            return Handled::Ignored;
        };
        if key.modifiers.contains(KeyModifiers::CONTROL)
            && !key.modifiers.contains(KeyModifiers::ALT)
        {
            match key.code {
                KeyCode::Home => self.jump(0, 0),
                KeyCode::End => {
                    let last = self.lines.len() - 1;
                    self.jump(last, self.line_len(last));
                }
                _ => return Handled::Ignored,
            }
            return Handled::Consumed;
        }
        if let Some(c) = input.typed() {
            return Handled::edit(self.insert(c.encode_utf8(&mut [0; 4])));
        }
        if input.is_back_tab() {
            return Handled::edit(self.dedent());
        }
        if input.is_tab() {
            return Handled::edit(self.insert(&" ".repeat(INDENT)));
        }
        if input.is(KeyCode::Enter) {
            return Handled::edit(self.insert("\n"));
        }
        if input.is(KeyCode::Backspace) {
            return Handled::edit(self.backspace());
        }
        if input.is(KeyCode::Delete) {
            return Handled::edit(self.delete());
        }
        if input.is(KeyCode::Left) {
            self.left();
        } else if input.is(KeyCode::Right) {
            self.right();
        } else if input.is(KeyCode::Up) {
            self.move_vertical(self.row.saturating_sub(1));
        } else if input.is(KeyCode::Down) {
            self.move_vertical(self.row + 1);
        } else if input.is(KeyCode::Home) {
            self.jump(self.row, 0);
        } else if input.is(KeyCode::End) {
            self.jump(self.row, self.line_len(self.row));
        } else if input.is(KeyCode::PageUp) {
            self.move_vertical(self.row.saturating_sub(self.page()));
        } else if input.is(KeyCode::PageDown) {
            self.move_vertical(self.row + self.page());
        } else {
            return Handled::Ignored;
        }
        Handled::Consumed
    }

    /// Mueve el cursor a una posición ya válida y la fija como columna deseada.
    fn jump(&mut self, row: usize, col: usize) {
        self.row = row;
        self.col = col;
        self.goal = col;
    }

    /// Desplaza la vista (rueda) sin mover el cursor.
    fn scroll_by(&mut self, down: bool) {
        let current = self.scroll_row.get();
        let next = if down {
            (current + WHEEL_ROWS).min(self.lines.len() - 1)
        } else {
            current.saturating_sub(WHEEL_ROWS)
        };
        self.scroll_row.set(next);
        self.follow.set(false);
    }

    /// Un clic en la celda (`column`, `row`) coloca el cursor en ese carácter. Un clic
    /// fuera del área del último dibujo no se consume.
    pub fn click(&mut self, column: u16, row: u16) -> Handled {
        let area = self.area.get();
        if !area.contains(Position::new(column, row)) {
            return Handled::Ignored;
        }
        let target_row =
            (self.scroll_row.get() + usize::from(row - area.y)).min(self.lines.len() - 1);
        let content = self.content.get();
        let target = usize::from(column.saturating_sub(content.x)) + self.scroll_col.get();
        let mut used = 0;
        let mut index = 0;
        for c in self.lines[target_row].chars() {
            let w = cell_width(c);
            if used + w > target {
                break;
            }
            used += w;
            index += 1;
        }
        self.row = target_row;
        self.col = index;
        self.goal = index;
        Handled::Consumed
    }

    /// Columna de pantalla del cursor dentro de su línea.
    fn cursor_cell(&self) -> usize {
        self.lines[self.row]
            .chars()
            .take(self.col)
            .map(cell_width)
            .sum()
    }

    /// Dibuja el editor en `area` y registra su zona. Con el foco coloca el cursor del
    /// terminal.
    pub fn render(&self, frame: &mut Frame, area: Rect, ui: &mut Ui) {
        if area.is_empty() {
            return;
        }
        self.area.set(area);
        let focused = ui.is_focused(&self.id);
        let base: Style = if focused {
            theme::input_focused()
        } else {
            theme::input()
        };
        frame.buffer_mut().set_style(area, base);
        let digits = self.lines.len().to_string().len();
        let gutter = if usize::from(area.width) > digits + 1 {
            digits + 1
        } else {
            0
        };
        let gutter_w = u16::try_from(gutter).unwrap_or(0);
        let content = Rect::new(
            area.x + gutter_w,
            area.y,
            area.width - gutter_w,
            area.height,
        );
        self.content.set(content);
        let height = usize::from(area.height);
        let width = usize::from(content.width);

        // Ventana: el cursor queda dentro salvo que la rueda haya desplazado la vista.
        let cursor_cell = self.cursor_cell();
        let mut scroll_row = self.scroll_row.get().min(self.lines.len() - 1);
        let mut scroll_col = self.scroll_col.get();
        if self.follow.replace(false) {
            if self.row < scroll_row {
                scroll_row = self.row;
            } else if self.row >= scroll_row + height {
                scroll_row = self.row + 1 - height;
            }
            if cursor_cell < scroll_col {
                scroll_col = cursor_cell;
            } else if cursor_cell >= scroll_col + width {
                scroll_col = cursor_cell + 1 - width;
            }
        }
        self.scroll_row.set(scroll_row);
        self.scroll_col.set(scroll_col);

        let number_style = Style::new()
            .fg(theme::DIM)
            .bg(base.bg.unwrap_or(theme::INPUT_BG));
        let buffer = frame.buffer_mut();
        for (offset, line) in self.lines.iter().skip(scroll_row).take(height).enumerate() {
            let y = area.y + u16::try_from(offset).unwrap_or(0);
            if gutter > 0 {
                let number = format!("{:>digits$} ", scroll_row + offset + 1);
                buffer.set_string(area.x, y, number, number_style);
            }
            if width > 0 {
                buffer.set_string(content.x, y, visible(line, scroll_col, width), base);
            }
        }
        ui.focusable(&self.id, area);
        if focused && width > 0 && self.row >= scroll_row && self.row < scroll_row + height {
            let dx = cursor_cell.saturating_sub(scroll_col);
            let x = content
                .x
                .saturating_add(u16::try_from(dx).unwrap_or(u16::MAX))
                .min(content.right().saturating_sub(1));
            let y = area.y + u16::try_from(self.row - scroll_row).unwrap_or(0);
            frame.set_cursor_position((x, y));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::widgets::focus::Focus;
    use crate::widgets::testing;
    use mito_i18n::Translator;
    use proptest::prelude::*;
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;

    fn key(code: KeyCode) -> Input {
        Input::key(code)
    }

    fn ctrl_key(code: KeyCode) -> Input {
        Input::Key(crossterm::event::KeyEvent::new(code, KeyModifiers::CONTROL))
    }

    fn type_text(area: &mut TextArea, text: &str) {
        for c in text.chars() {
            area.handle(&Input::character(c));
        }
    }

    /// Invariantes que deben cumplirse tras cualquier operación.
    fn assert_valid(area: &TextArea) {
        assert!(area.line_count() >= 1);
        let (row, col) = area.cursor();
        assert!(row < area.lines.len(), "fila fuera de rango");
        assert!(
            col <= area.lines[row].chars().count(),
            "columna fuera de rango"
        );
        assert!(
            area.lines.iter().all(|l| !l.contains(['\n', '\r'])),
            "salto dentro de una línea"
        );
        assert_eq!(area.bytes, area.text().len(), "contador de bytes");
        if let Some(max) = area.max_bytes {
            assert!(area.bytes <= max, "límite superado");
        }
    }

    /// Dibuja con foco o sin él y devuelve el texto más la posición del cursor.
    fn draw(area: &TextArea, width: u16, height: u16, focused: bool) -> String {
        let tr = Translator::new("english");
        let mut focus = Focus::new();
        let mut terminal =
            Terminal::new(TestBackend::new(width, height)).expect("terminal de prueba");
        // Dos fotogramas: el foco se resuelve con el registro del anterior.
        for _ in 0..2 {
            terminal
                .draw(|frame| {
                    let mut ui = focus.frame(&tr);
                    if !focused {
                        ui.focusable("otro", Rect::ZERO);
                    }
                    area.render(frame, frame.area(), &mut ui);
                })
                .expect("dibujo");
        }
        let text = testing::buffer_text(terminal.backend().buffer());
        if focused {
            let cursor = terminal.get_cursor_position().expect("cursor");
            format!("{text}\n[cursor {},{}]", cursor.x, cursor.y)
        } else {
            format!("{text}\n[sin foco]")
        }
    }

    #[test]
    fn texto_y_set_text_normalizan_saltos() {
        let mut area = TextArea::new("t", "a\r\nb\rc");
        assert_eq!(area.text(), "a\nb\nc");
        assert_eq!(area.line_count(), 3);
        assert_eq!(area.cursor(), (0, 0));
        area.set_text("");
        assert!(area.is_empty());
        assert_eq!(area.line_count(), 1);
        assert_eq!(area.text(), "");
        assert_eq!(TextArea::new("t", "x\n").text(), "x\n");
    }

    #[test]
    fn escribe_unicode_por_caracteres() {
        let mut area = TextArea::new("t", "");
        type_text(&mut area, "añ日");
        assert_eq!(area.text(), "añ日");
        assert_eq!(area.cursor(), (0, 3));
        area.handle(&key(KeyCode::Left));
        area.handle(&key(KeyCode::Backspace));
        assert_eq!(area.text(), "a日");
        assert_eq!(area.len_bytes(), 4);
        assert_valid(&area);
    }

    #[test]
    fn intro_parte_y_retroceso_y_supr_unen_lineas() {
        let mut area = TextArea::new("t", "hola");
        area.set_cursor(0, 2);
        assert_eq!(area.handle(&key(KeyCode::Enter)), Handled::Changed);
        assert_eq!(area.lines(), ["ho", "la"]);
        assert_eq!(area.cursor(), (1, 0));
        assert_eq!(area.handle(&key(KeyCode::Backspace)), Handled::Changed);
        assert_eq!(area.text(), "hola");
        assert_eq!(area.cursor(), (0, 2));
        area.handle(&key(KeyCode::Enter));
        area.handle(&key(KeyCode::Up));
        area.handle(&key(KeyCode::End));
        assert_eq!(area.handle(&key(KeyCode::Delete)), Handled::Changed);
        assert_eq!(area.text(), "hola");
        area.handle(&key(KeyCode::End));
        assert_eq!(area.handle(&key(KeyCode::Delete)), Handled::Consumed);
        area.handle(&ctrl_key(KeyCode::Home));
        assert_eq!(area.handle(&key(KeyCode::Backspace)), Handled::Consumed);
        assert_valid(&area);
    }

    #[test]
    fn flechas_y_inicio_fin() {
        let mut area = TextArea::new("t", "abc\n\nlargo");
        area.handle(&key(KeyCode::End));
        assert_eq!(area.cursor(), (0, 3));
        area.handle(&key(KeyCode::Right));
        assert_eq!(area.cursor(), (1, 0));
        area.handle(&key(KeyCode::Left));
        assert_eq!(area.cursor(), (0, 3));
        // La columna deseada sobrevive a una línea corta.
        area.handle(&key(KeyCode::Down));
        assert_eq!(area.cursor(), (1, 0));
        area.handle(&key(KeyCode::Down));
        assert_eq!(area.cursor(), (2, 3));
        area.handle(&key(KeyCode::Down));
        assert_eq!(area.cursor(), (2, 3));
        area.handle(&key(KeyCode::Home));
        assert_eq!(area.cursor(), (2, 0));
        area.handle(&key(KeyCode::Up));
        area.handle(&key(KeyCode::Up));
        area.handle(&key(KeyCode::Up));
        assert_eq!(area.cursor(), (0, 0));
    }

    #[test]
    fn ctrl_inicio_y_ctrl_fin() {
        let mut area = TextArea::new("t", "uno\ndos\ntres");
        assert_eq!(area.handle(&ctrl_key(KeyCode::End)), Handled::Consumed);
        assert_eq!(area.cursor(), (2, 4));
        area.handle(&ctrl_key(KeyCode::Home));
        assert_eq!(area.cursor(), (0, 0));
    }

    #[test]
    fn repag_y_avpag_mueven_una_pagina() {
        let text = (0..50)
            .map(|i| i.to_string())
            .collect::<Vec<_>>()
            .join("\n");
        let mut area = TextArea::new("t", &text);
        draw(&area, 20, 8, true);
        area.handle(&key(KeyCode::PageDown));
        assert_eq!(area.cursor().0, 8);
        area.handle(&key(KeyCode::PageDown));
        assert_eq!(area.cursor().0, 16);
        area.handle(&key(KeyCode::PageUp));
        assert_eq!(area.cursor().0, 8);
        for _ in 0..10 {
            area.handle(&key(KeyCode::PageDown));
        }
        assert_eq!(area.cursor().0, 49);
        assert_valid(&area);
    }

    #[test]
    fn tab_indenta_y_mayus_tab_quita_hasta_cuatro_espacios() {
        let mut area = TextArea::new("t", "x");
        assert_eq!(area.handle(&key(KeyCode::Tab)), Handled::Changed);
        assert_eq!(area.text(), "    x");
        assert_eq!(area.cursor(), (0, 4));
        assert_eq!(area.handle(&key(KeyCode::BackTab)), Handled::Changed);
        assert_eq!(area.text(), "x");
        assert_eq!(area.cursor(), (0, 0));
        assert_eq!(area.handle(&key(KeyCode::BackTab)), Handled::Consumed);
        area.set_text("      y");
        area.set_cursor(0, 7);
        area.handle(&key(KeyCode::BackTab));
        assert_eq!(area.text(), "  y");
        assert_eq!(area.cursor(), (0, 3));
        // Mayús+Tab como Tab con Mayús.
        area.handle(&Input::Key(crossterm::event::KeyEvent::new(
            KeyCode::Tab,
            KeyModifiers::SHIFT,
        )));
        assert_eq!(area.text(), "y");
        assert_valid(&area);
    }

    #[test]
    fn pegar_normaliza_y_coloca_el_cursor_al_final() {
        let mut area = TextArea::new("t", "ab");
        area.set_cursor(0, 1);
        assert_eq!(
            area.handle(&Input::Paste("1\r\n2\r\n3".into())),
            Handled::Changed
        );
        assert_eq!(area.text(), "a1\n2\n3b");
        assert_eq!(area.cursor(), (2, 1));
        assert_eq!(area.handle(&Input::Paste(String::new())), Handled::Consumed);
        assert_valid(&area);
    }

    #[test]
    fn no_consume_esc_ni_atajos() {
        let mut area = TextArea::new("t", "x");
        assert_eq!(area.handle(&key(KeyCode::Esc)), Handled::Ignored);
        assert!(!area.handle(&Input::ctrl('s')).consumed());
        assert!(!area.handle(&Input::ctrl('a')).consumed());
        assert!(!area.handle(&key(KeyCode::F(5))).consumed());
        assert_eq!(area.text(), "x");
        assert!(area.handle(&key(KeyCode::Left)).consumed());
        assert!(!area.handle(&key(KeyCode::Left)).changed());
    }

    #[test]
    fn el_limite_de_bytes_recorta_escritura_y_pegado() {
        let mut area = TextArea::new("t", "").with_max_bytes(5);
        area.insert("añoz\nxyz");
        assert_eq!(area.text(), "añoz");
        assert_eq!(area.len_bytes(), 5);
        assert_eq!(area.handle(&Input::character('q')), Handled::Consumed);
        area.handle(&key(KeyCode::Backspace));
        assert_eq!(area.len_bytes(), 4);
        area.handle(&key(KeyCode::Enter));
        assert_eq!(area.text(), "año\n");
        area.set_text("ñññññ");
        assert_eq!(area.text(), "ññ");
        assert_valid(&area);
    }

    #[test]
    fn clic_y_rueda() {
        let text = (0..30)
            .map(|i| format!("linea {i}"))
            .collect::<Vec<_>>()
            .join("\n");
        let mut area = TextArea::new("t", &text);
        draw(&area, 20, 5, true);
        // Los números ocupan 3 columnas (2 cifras y un espacio).
        assert_eq!(area.click(3 + 2, 1), Handled::Consumed);
        assert_eq!(area.cursor(), (1, 2));
        area.click(0, 2);
        assert_eq!(area.cursor(), (2, 0));
        area.click(19, 0);
        assert_eq!(area.cursor(), (0, 7));
        assert_eq!(area.click(0, 9), Handled::Ignored);
        assert_eq!(
            area.handle(&Input::Scroll {
                column: 1,
                row: 1,
                down: true
            }),
            Handled::Consumed
        );
        let drawn = draw(&area, 20, 5, true);
        assert!(drawn.starts_with(" 4 linea 3"), "{drawn}");
        // El clic respeta el desplazamiento de la rueda.
        area.click(3, 0);
        assert_eq!(area.cursor(), (3, 0));
        area.handle(&Input::Scroll {
            column: 1,
            row: 1,
            down: false,
        });
        let drawn = draw(&area, 20, 5, true);
        assert!(drawn.starts_with(" 1 linea 0"), "{drawn}");
        assert_eq!(
            area.handle(&Input::Scroll {
                column: 50,
                row: 1,
                down: true
            }),
            Handled::Ignored
        );
    }

    #[test]
    fn un_texto_ancho_se_desplaza_para_ver_el_cursor() {
        let mut area = TextArea::new("t", "0123456789abcdef");
        area.set_cursor(0, 16);
        let drawn = draw(&area, 8, 2, true);
        assert!(drawn.starts_with("1 bcdef"), "{drawn}");
        assert!(drawn.ends_with("[cursor 7,0]"), "{drawn}");
        area.handle(&key(KeyCode::Home));
        let drawn = draw(&area, 8, 2, true);
        assert!(drawn.starts_with("1 012345"), "{drawn}");
    }

    #[test]
    fn el_ancho_de_los_caracteres_manda_en_el_dibujo() {
        let mut area = TextArea::new("t", "日本語x");
        area.set_cursor(0, 3);
        let drawn = draw(&area, 8, 1, true);
        assert!(drawn.ends_with("[cursor 8,0]") || drawn.ends_with("[cursor 7,0]"));
        assert_eq!(area.cursor_cell(), 6);
        assert_eq!(visible("日本語x", 1, 4), " 本");
        assert_eq!(visible("a\tb", 0, 10), "a    b");
    }

    #[test]
    fn un_texto_grande_no_se_degrada() {
        let text = (0..20_000)
            .map(|i| format!("linea numero {i}"))
            .collect::<Vec<_>>()
            .join("\n");
        let started = std::time::Instant::now();
        let mut area = TextArea::new("t", &text);
        assert_eq!(area.line_count(), 20_000);
        area.handle(&ctrl_key(KeyCode::End));
        draw(&area, 80, 30, true);
        for _ in 0..200 {
            area.handle(&key(KeyCode::Up));
            area.handle(&Input::character('x'));
            area.handle(&key(KeyCode::Enter));
        }
        draw(&area, 80, 30, true);
        assert_eq!(area.text().lines().count(), 20_000 + 200);
        assert_valid(&area);
        assert!(started.elapsed().as_secs() < 5, "demasiado lento");
    }

    #[test]
    fn snapshot_vacio() {
        let area = TextArea::new("t", "");
        insta::assert_snapshot!(draw(&area, 20, 4, true));
    }

    #[test]
    fn snapshot_un_digito_con_y_sin_foco() {
        let area = TextArea::new("t", "echo hola\nexit 0");
        insta::assert_snapshot!("un_digito_con_foco", draw(&area, 20, 4, true));
        insta::assert_snapshot!("un_digito_sin_foco", draw(&area, 20, 4, false));
    }

    #[test]
    fn snapshot_tres_digitos() {
        let text = (1..=120)
            .map(|i| format!("l{i}"))
            .collect::<Vec<_>>()
            .join("\n");
        let area = TextArea::new("t", &text);
        insta::assert_snapshot!(draw(&area, 20, 4, true));
    }

    #[test]
    fn snapshot_desplazado_en_vertical() {
        let text = (1..=30)
            .map(|i| format!("linea {i}"))
            .collect::<Vec<_>>()
            .join("\n");
        let mut area = TextArea::new("t", &text);
        area.set_cursor(20, 3);
        insta::assert_snapshot!(draw(&area, 20, 5, true));
    }

    #[test]
    fn snapshot_desplazado_en_horizontal() {
        let mut area = TextArea::new("t", "short\n0123456789abcdefghijklmnopqrstuvwxyz\nfin");
        area.set_cursor(1, 30);
        insta::assert_snapshot!(draw(&area, 16, 4, true));
    }

    #[derive(Debug, Clone)]
    enum Op {
        Char(char),
        Paste(String),
        Key(u8),
        Click(u16, u16),
        Scroll(u16, u16, bool),
        SetText(String),
        SetCursor(usize, usize),
        Draw(u16, u16),
    }

    fn arb_op() -> impl Strategy<Value = Op> {
        prop_oneof![
            any::<char>().prop_map(Op::Char),
            "[a-zñ日 \r\n\t]{0,12}".prop_map(Op::Paste),
            (0u8..14).prop_map(Op::Key),
            (0u16..40, 0u16..12).prop_map(|(c, r)| Op::Click(c, r)),
            (0u16..40, 0u16..12, any::<bool>()).prop_map(|(c, r, d)| Op::Scroll(c, r, d)),
            "[a-z日\r\n]{0,20}".prop_map(Op::SetText),
            (0usize..30, 0usize..30).prop_map(|(r, c)| Op::SetCursor(r, c)),
            (0u16..30, 0u16..10).prop_map(|(w, h)| Op::Draw(w, h)),
        ]
    }

    fn apply(area: &mut TextArea, op: &Op) {
        let codes = [
            KeyCode::Enter,
            KeyCode::Backspace,
            KeyCode::Delete,
            KeyCode::Left,
            KeyCode::Right,
            KeyCode::Up,
            KeyCode::Down,
            KeyCode::Home,
            KeyCode::End,
            KeyCode::PageUp,
            KeyCode::PageDown,
            KeyCode::Tab,
            KeyCode::BackTab,
            KeyCode::Esc,
        ];
        match op {
            Op::Char(c) => {
                area.handle(&Input::character(*c));
            }
            Op::Paste(text) => {
                area.handle(&Input::Paste(text.clone()));
            }
            Op::Key(index) => {
                area.handle(&key(codes[usize::from(*index) % codes.len()]));
            }
            Op::Click(column, row) => {
                area.handle(&Input::Click {
                    column: *column,
                    row: *row,
                });
            }
            Op::Scroll(column, row, down) => {
                area.handle(&Input::Scroll {
                    column: *column,
                    row: *row,
                    down: *down,
                });
            }
            Op::SetText(text) => area.set_text(text),
            Op::SetCursor(row, col) => area.set_cursor(*row, *col),
            Op::Draw(width, height) => {
                draw(area, *width, *height, true);
            }
        }
    }

    proptest! {
        #[test]
        fn el_cursor_siempre_es_valido(
            ops in proptest::collection::vec(arb_op(), 0..60),
            max in proptest::option::of(0usize..40),
        ) {
            let mut area = TextArea::new("t", "inicial\ntexto");
            if let Some(max) = max {
                area = area.with_max_bytes(max);
            }
            for op in &ops {
                apply(&mut area, op);
                assert_valid(&area);
            }
        }

        #[test]
        fn escribir_y_leer_es_coherente(text in "[a-zñ日 \r\n]{0,60}") {
            let expected = text.replace("\r\n", "\n").replace('\r', "\n");
            let mut typed = TextArea::new("t", "");
            for c in expected.chars() {
                if c == '\n' {
                    typed.handle(&key(KeyCode::Enter));
                } else {
                    typed.handle(&Input::character(c));
                }
            }
            prop_assert_eq!(typed.text(), expected.clone());
            let mut pasted = TextArea::new("t", "");
            pasted.handle(&Input::Paste(text.clone()));
            prop_assert_eq!(pasted.text(), expected.clone());
            prop_assert_eq!(TextArea::new("t", &text).text(), expected);
        }
    }
}

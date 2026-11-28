//! `PocketoolsDialog`: lista de paquetes, «Crear paquete», «Actualizar» y «Comandos».

use std::any::Any;

use crossterm::event::KeyCode;
use mito_core::Message;
use mito_core::diagnostics::{self, LogLevel};
use mito_core::storage::inside;
use mito_engine::LogLine;
use mito_engine::pocketools::{info, is_live_source, sources, update};
use mito_i18n::Translator;
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::Style;
use ratatui::text::Line as TextLine;
use ratatui::widgets::Paragraph;

use super::commands::PackageCommandsDialog;
use super::package::PackageDialog;
use super::{Back, Env, Flow, Job, Polled, Screen, panel, paragraph, scroll_to};
use crate::dialogs::{Context, navigate, pressed};
use crate::input::Input;
use crate::model::describe;
use crate::theme;
use crate::widgets::modal::Size;
use crate::widgets::{Button, Focus, Stack, Ui, Variant, header, text};
use crate::worker::Report;

const CLOSE: &str = "pocketools-close";
const CREATE: &str = "pocketools-create";
const UPDATE_PREFIX: &str = "pocketool-update-";
const MANAGE_PREFIX: &str = "pocketool-manage-";
/// Filas de cada paquete: separador, tres líneas de texto y un respiro.
const ROW_HEIGHT: u16 = 5;
/// Ancho del botón «Actualizar» (`.pocketool-update`).
const UPDATE_WIDTH: u16 = 14;
/// Ancho del botón «Comandos» (`.pocketool-manage`) más su margen izquierdo.
const MANAGE_WIDTH: u16 = 14;
/// Filas máximas del estado (`max-height: 6`).
const STATUS_ROWS: u16 = 6;
/// Color del separador de cada fila (`#456451`).
const SEPARATOR: ratatui::style::Color = ratatui::style::Color::from_u32(0x0045_6451);

/// Un paquete configurado.
#[derive(Debug, Clone)]
struct Row {
    name: String,
    /// `{nombre}\n{descripción}\n{origen}`.
    text: String,
    /// Origen local vivo: no tiene copia que sincronizar.
    live: bool,
}

/// `PocketoolsDialog(engine, profile)`.
pub(crate) struct PocketoolsDialog {
    focus: Focus,
    rows: Vec<Row>,
    status: String,
    status_error: bool,
    job: Option<(Job<String>, String)>,
    offset: usize,
}

impl PocketoolsDialog {
    /// Lista los paquetes de `config.properties`. Si no se pueden leer, el diálogo se
    /// abre vacío y el estado muestra el error (corrección F1).
    pub(super) fn new(env: &Env, tr: &Translator) -> Self {
        let mut dialog = Self {
            focus: Focus::new(),
            rows: Vec::new(),
            status: String::new(),
            status_error: false,
            job: None,
            offset: 0,
        };
        dialog.fixed_status(tr);
        dialog.reload(env, tr);
        dialog
    }

    fn fixed_status(&mut self, tr: &Translator) {
        tr.text("Compartidas por todos los profiles. Los comandos locales están disponibles al guardar.")
            .clone_into(&mut self.status);
        self.status_error = false;
    }

    /// `reload_packages`: vuelve a leer los orígenes configurados.
    fn reload(&mut self, env: &Env, tr: &Translator) {
        let layout = env.engine.layout();
        match sources(layout) {
            Ok(configured) => {
                self.rows = configured
                    .iter()
                    .map(|(name, source)| Row {
                        name: name.to_owned(),
                        text: description(env, name, source, tr),
                        live: is_live_source(layout, name, source).unwrap_or(false),
                    })
                    .collect();
            }
            Err(error) => {
                self.rows.clear();
                self.status = describe(&error, tr);
                self.status_error = true;
            }
        }
        self.offset = self.offset.min(self.rows.len().saturating_sub(1));
    }

    /// Consulta la sincronización en curso (`finished`).
    fn poll(&mut self, env: &Env, tr: &Translator) {
        let Some((job, name)) = &self.job else {
            return;
        };
        let Polled::Done(result) = job.poll(tr) else {
            return;
        };
        let name = name.clone();
        self.job = None;
        match result {
            Ok(_) => {
                self.status = tr.tr(&Message::new(
                    "{p0} actualizada. Abre una nueva pestaña o aplicación para cargar su PATH.",
                )
                .arg("p0", &name));
                self.status_error = false;
            }
            Err(error) => {
                let message = Message::new("Error: {p1}").arg("p1", &error);
                self.status = tr.tr(&message);
                self.status_error = true;
                log(env, message, true);
            }
        }
        if let Some(row) = self.rows.iter().position(|row| row.name == name) {
            let source = sources(env.engine.layout())
                .ok()
                .and_then(|s| s.get(&name).map(str::to_owned))
                .unwrap_or_default();
            self.rows[row].text = description(env, &name, &source, tr);
        }
    }

    /// Pulsó «Actualizar» en el paquete `name`.
    fn synchronize(&mut self, env: &Env, tr: &Translator, name: &str) {
        self.status = tr.tr(&Message::new("Sincronizando {p1}…").arg("p1", name));
        self.status_error = false;
        let reports = env.reports.clone();
        let target = name.to_owned();
        let job = Job::spawn(
            env,
            tr,
            "pocketools.update",
            Some(name.to_owned()),
            move |engine| {
                let log = |line: LogLine| {
                    diagnostics::write(
                        engine.layout(),
                        LogLevel::Info,
                        "ui",
                        &line.message.to_string(),
                        &[],
                    );
                    if let Some(reports) = &reports {
                        let _ = reports.send(Report::Log {
                            message: line.message,
                            error: false,
                            long_step: None,
                        });
                    }
                };
                update(engine, &target, &log, None)
            },
        );
        self.job = Some((job, name.to_owned()));
    }

    fn row_of(id: &str) -> Option<usize> {
        id.strip_prefix(UPDATE_PREFIX)
            .or_else(|| id.strip_prefix(MANAGE_PREFIX))
            .and_then(|index| index.parse().ok())
    }

    fn draw_row(frame: &mut Frame, area: Rect, ui: &mut Ui, index: usize, row: &Row, busy: bool) {
        let separator = "─".repeat(usize::from(area.width));
        frame.render_widget(
            Paragraph::new(separator).style(Style::new().fg(SEPARATOR).bg(theme::SIDEBAR)),
            Rect::new(area.x, area.y, area.width, 1),
        );
        let buttons = MANAGE_WIDTH + 1 + if row.live { 0 } else { UPDATE_WIDTH };
        let text_width = area.width.saturating_sub(buttons + 2);
        let lines: Vec<TextLine> = row
            .text
            .split('\n')
            .take(3)
            .map(|line| TextLine::from(text::truncate(line, usize::from(text_width))))
            .collect();
        frame.render_widget(
            Paragraph::new(lines).style(theme::panel()),
            Rect::new(area.x, area.y + 1, text_width, 3),
        );
        let middle = area.y + 2;
        let manage_x = area.right().saturating_sub(MANAGE_WIDTH);
        if !row.live {
            let update_x = manage_x.saturating_sub(1 + UPDATE_WIDTH);
            Button::new(format!("{UPDATE_PREFIX}{index}"), ui.tr.text("Actualizar"))
                .disabled(busy)
                .render(frame, Rect::new(update_x, middle, UPDATE_WIDTH, 1), ui);
        }
        Button::new(format!("{MANAGE_PREFIX}{index}"), ui.tr.text("Comandos"))
            .disabled(busy)
            .render(frame, Rect::new(manage_x, middle, MANAGE_WIDTH, 1), ui);
    }
}

/// `description(name)`: nombre, descripción y origen en tres líneas.
fn description(env: &Env, name: &str, source: &str, tr: &Translator) -> String {
    let described = inside(&env.engine.layout().pocketools(), name)
        .map_err(mito_engine::Error::from)
        .and_then(|folder| info(&folder));
    let info = described.unwrap_or_else(|_| {
        tr.text("Sin sincronizar o pocketool.json no válido")
            .to_owned()
    });
    format!("{name}\n{info}\n{source}")
}

/// Línea del log de la aplicación (`app.write_log`) y de `logs/mito.log`.
fn log(env: &Env, message: Message, error: bool) {
    let level = if error {
        LogLevel::Error
    } else {
        LogLevel::Info
    };
    diagnostics::write(env.engine.layout(), level, "ui", &message.to_string(), &[]);
    if let Some(reports) = &env.reports {
        let _ = reports.send(Report::Log {
            message,
            error,
            long_step: None,
        });
    }
}

impl Screen for PocketoolsDialog {
    fn render(&mut self, frame: &mut Frame, screen: Rect, ui: &mut Ui) {
        let busy = self.job.is_some();
        let inner = panel(frame, screen, Size::Percent(80));
        let mut stack = Stack::new(inner);
        let top = stack.take(header::HEIGHT);
        header::render(frame, top, ui, "POCKETOOLS", CLOSE);
        let label = ui.tr.text("Crear paquete");
        let width = u16::try_from(text::width(label) + 4).unwrap_or(16).max(16);
        let create = stack.take(1);
        Button::new(CREATE, label)
            .variant(Variant::Primary)
            .disabled(busy)
            .render(
                frame,
                Rect::new(create.x, create.y, width.min(create.width), 1),
                ui,
            );
        stack.gap(1);
        let status_rows = text::height(&self.status, usize::from(inner.width)).min(STATUS_ROWS);
        let list_height = stack.remaining_height().saturating_sub(status_rows + 1);
        let list = stack.take(list_height);
        if self.rows.is_empty() {
            let note = ui.tr.text(
                "Añade pocketool.<nombre> en Configuración para configurar un repositorio Git o una carpeta local.",
            );
            paragraph(frame, list, note, theme::panel());
        } else {
            let visible = usize::from((list.height / ROW_HEIGHT).max(1));
            let focused = ui.focused().and_then(Self::row_of);
            self.offset = scroll_to(self.offset, focused, visible);
            for (index, row) in self.rows.iter().enumerate() {
                let slot = index
                    .checked_sub(self.offset)
                    .filter(|slot| *slot < visible);
                match slot {
                    Some(slot) => {
                        let y = list.y + u16::try_from(slot).unwrap_or(0) * ROW_HEIGHT;
                        let area = Rect::new(
                            list.x,
                            y,
                            list.width,
                            ROW_HEIGHT.min(list.bottom().saturating_sub(y)),
                        );
                        Self::draw_row(frame, area, ui, index, row, busy);
                    }
                    None if !busy => {
                        // Fuera de la vista siguen en el orden de Tab; el foco las muestra.
                        if !row.live {
                            ui.focusable(&format!("{UPDATE_PREFIX}{index}"), Rect::ZERO);
                        }
                        ui.focusable(&format!("{MANAGE_PREFIX}{index}"), Rect::ZERO);
                    }
                    None => {}
                }
            }
        }
        stack.gap(1);
        let style = if self.status_error {
            Style::new().fg(theme::ERROR_TEXT).bg(theme::SIDEBAR)
        } else {
            theme::panel()
        };
        let status = stack.take(status_rows);
        paragraph(frame, status, &self.status, style);
    }

    fn handle(&mut self, input: &Input, context: &mut Context, env: &Env) -> Flow {
        self.poll(env, context.tr);
        if self.job.is_some() {
            return Flow::Stay;
        }
        if input.is(KeyCode::Esc) {
            return Flow::Close(Back::Done);
        }
        if navigate(&mut self.focus, input, true) {
            return Flow::Stay;
        }
        let Some(id) = pressed(&mut self.focus, input) else {
            return Flow::Stay;
        };
        if id == CLOSE {
            return Flow::Close(Back::Done);
        }
        if id == CREATE {
            return Flow::Push(Box::new(PackageDialog::new(env, context.tr)));
        }
        let Some(index) = Self::row_of(&id) else {
            return Flow::Stay;
        };
        let Some(row) = self.rows.get(index) else {
            return Flow::Stay;
        };
        let name = row.name.clone();
        if id.starts_with(MANAGE_PREFIX) {
            return Flow::Push(Box::new(PackageCommandsDialog::new(
                env,
                context.tr,
                &name,
                env.profile.as_deref(),
            )));
        }
        self.synchronize(env, context.tr, &name);
        Flow::Stay
    }

    fn tick(&mut self, context: &mut Context, env: &Env) -> Flow {
        self.poll(env, context.tr);
        Flow::Stay
    }

    fn resume(&mut self, back: Back, context: &mut Context, env: &Env) -> Flow {
        self.fixed_status(context.tr);
        self.reload(env, context.tr);
        match back {
            Back::Name(Some(name)) if !name.is_empty() => Flow::Push(Box::new(
                PackageCommandsDialog::new(env, context.tr, &name, env.profile.as_deref()),
            )),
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
        "PocketoolsDialog"
    }

    fn as_any(&mut self) -> &mut dyn Any {
        self
    }
}

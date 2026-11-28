//! Pruebas de Pocketools: los 7 tests de `test_pocketool_ui.py` y las de cada diálogo.
//!
//! Todo ocurre en carpetas temporales con la integración falsa: ningún test toca el
//! escritorio, el registro ni la red. Los que necesitan Git usan repositorios locales y
//! se saltan con un aviso si no hay `git`.
#![allow(clippy::unwrap_used, reason = "pruebas")]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

use crossterm::event::KeyCode;
use mito_engine::Engine;
use mito_engine::pocketools::authoring::{Kind, create_package, save_script};
use mito_i18n::Translator;
use serde_json::json;

use super::commands::PackageCommandsDialog;
use super::discard::DiscardDialog;
use super::editor::CommandEditor;
use super::git::GitDialog;
use super::package::PackageDialog;
use super::{Env, PocketoolsDialog, PocketoolsFlow, Screen};
use crate::dialogs::{Context, Dialog, Outcome, Step};
use crate::input::Input;
use crate::integration::testing::{Fakes, pocketools};
use crate::model::fixture::{Fx, fx, spanish};
use crate::widgets::{Notice, testing};
use crate::worker::Report;

/// Pantalla de prueba.
const WIDTH: u16 = 140;
const HEIGHT: u16 = 48;

/// Salta la prueba con un aviso si no hay `git` en el `PATH`.
macro_rules! require_git {
    () => {
        if Command::new("git").arg("--version").output().is_err() {
            eprintln!("AVISO: no hay git en el PATH; se omite la prueba");
            return;
        }
    };
}

/// Un flujo de Pocketools sobre una instancia temporal.
struct Rig {
    f: Fx,
    tr: Translator,
    notices: Vec<Notice>,
    flow: PocketoolsFlow,
    fakes: Fakes,
    reports: Receiver<Report>,
    _desktop: tempfile::TempDir,
}

impl Rig {
    /// El listado de Pocketools con el profile `one` y `setup` ya aplicado.
    fn list(setup: impl FnOnce(&Engine)) -> Self {
        Self::build(setup, Some("one"), |env, tr| {
            Box::new(PocketoolsDialog::new(env, tr))
        })
    }

    /// Un flujo que empieza en la pantalla que construye `root`.
    fn root(
        setup: impl FnOnce(&Engine),
        root: impl FnOnce(&Env, &Translator) -> Box<dyn Screen>,
    ) -> Self {
        Self::build(setup, Some("one"), root)
    }

    fn build(
        setup: impl FnOnce(&Engine),
        profile: Option<&str>,
        root: impl FnOnce(&Env, &Translator) -> Box<dyn Screen>,
    ) -> Self {
        let f = fx();
        f.engine.create_profile("one", None).unwrap();
        setup(&f.engine);
        let tr = spanish();
        let desktop = tempfile::tempdir().unwrap();
        let fakes = Fakes::default();
        let (tx, reports) = channel();
        let env = Env {
            engine: Arc::clone(&f.engine),
            integration: Arc::new(pocketools(desktop.path(), &fakes)),
            reports: Some(tx),
            profile: profile.map(str::to_owned),
        };
        let screen = root(&env, &tr);
        let flow = PocketoolsFlow::rooted(env, screen);
        Self {
            f,
            tr,
            notices: Vec::new(),
            flow,
            fakes,
            reports,
            _desktop: desktop,
        }
    }

    fn root_path(&self) -> PathBuf {
        self.f.engine.root().to_path_buf()
    }

    fn send(&mut self, input: &Input) -> Step {
        let mut context = Context {
            tr: &self.tr,
            engine: &self.f.engine,
            notices: &mut self.notices,
        };
        self.flow.handle(input, &mut context)
    }

    fn key(&mut self, code: KeyCode) -> Step {
        self.send(&Input::key(code))
    }

    fn tick(&mut self) -> Step {
        let mut context = Context {
            tr: &self.tr,
            engine: &self.f.engine,
            notices: &mut self.notices,
        };
        self.flow.tick(&mut context)
    }

    fn text(&mut self, text: &str) {
        for c in text.chars() {
            if c == '\n' {
                self.key(KeyCode::Enter);
            } else {
                self.send(&Input::character(c));
            }
        }
    }

    fn buffer(&mut self, width: u16, height: u16) -> ratatui::buffer::Buffer {
        let flow = &mut self.flow;
        let tr = &self.tr;
        testing::render_buffer(width, height, |frame, area| {
            let mut ui = flow.focus().frame(tr);
            flow.render(frame, area, &mut ui);
        })
    }

    fn draw(&mut self) -> String {
        testing::buffer_text(&self.buffer(WIDTH, HEIGHT))
    }

    /// ¿Está `id` habilitado (dibujado y enfocable)?
    fn has(&mut self, id: &str) -> bool {
        self.draw();
        self.flow.focus().is_registered(id)
    }

    fn focus_on(&mut self, id: &str) {
        self.draw();
        for _ in 0..512 {
            if self.flow.focus().focused() == Some(id) {
                return;
            }
            self.flow.focus().next();
        }
        panic!("el foco no llega a {id}: {:?}", self.flow.focus().order());
    }

    fn click(&mut self, id: &str) -> Step {
        self.draw();
        let area = self
            .flow
            .focus()
            .area_of(id)
            .unwrap_or_else(|| panic!("{id} no está dibujado o está deshabilitado"));
        self.send(&Input::Click {
            column: area.x + area.width / 2,
            row: area.y + area.height / 2,
        })
    }

    /// Espera a que termine el trabajo en curso de la pantalla de arriba.
    fn wait(&mut self) {
        let limit = Instant::now() + Duration::from_secs(60);
        while self.flow.is_busy() {
            assert!(Instant::now() < limit, "tiempo agotado esperando al hilo");
            self.tick();
            std::thread::sleep(Duration::from_millis(5));
        }
        // Un trabajo recién terminado puede haber abierto otra pantalla.
        self.tick();
    }

    fn top_name(&self) -> &'static str {
        self.flow.top_name()
    }

    fn logs(&self) -> Vec<(String, bool)> {
        self.reports
            .try_iter()
            .filter_map(|report| match report {
                Report::Log { message, error, .. } => Some((self.tr.tr(&message), error)),
                _ => None,
            })
            .collect()
    }

    /// La pantalla dibujada con la ruta de la instancia sustituida por `<root>`, para
    /// que las capturas no dependan de la carpeta temporal.
    fn stable(&mut self, width: u16, height: u16) -> String {
        let text = testing::buffer_text(&self.buffer(width, height));
        let root = self.root_path().display().to_string();
        stabilize(&text, &root)
    }
}

/// Sustituye `root` por `<root>` conservando la posición del borde derecho.
fn stabilize(text: &str, root: &str) -> String {
    let removed = root
        .chars()
        .count()
        .saturating_sub("<root>".chars().count());
    text.lines()
        .map(|line| {
            if !line.contains(root) {
                return line.to_owned();
            }
            let mut line = line.replace(root, "<root>");
            if let Some(border) = line.rfind('│') {
                line.insert_str(border, &" ".repeat(removed));
            }
            line
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn package(engine: &Engine, name: &str) {
    create_package(engine, name, "My commands", false, "").unwrap();
}

fn script(engine: &Engine, package: &str, name: &str, text: &str) {
    save_script(engine, package, name, Kind::Cmd, text, None, None, None).unwrap();
}

fn folder(engine: &Engine, name: &str) -> PathBuf {
    engine.root().join("pocketools").join(name)
}

/// Añade una línea a `config.properties`.
fn config(engine: &Engine, lines: &str) {
    let path = engine.root().join("config.properties");
    let mut text = fs::read_to_string(&path).unwrap_or_default();
    text.push_str(lines);
    fs::write(path, text).unwrap();
}

fn git_cli(folder: &Path, arguments: &[&str]) -> String {
    let output = Command::new("git")
        .args([
            "-c",
            "user.name=Test",
            "-c",
            "user.email=test@example.invalid",
        ])
        .args(arguments)
        .current_dir(folder)
        .env("GIT_TERMINAL_PROMPT", "0")
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "git {arguments:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout).trim().to_owned()
}

// --- los 7 tests de test_pocketool_ui.py ------------------------------------------------

#[test]
fn t1_crear_editar_y_generar_el_acceso_directo() {
    let mut rig = Rig::list(|_| {});
    rig.click("pocketools-create");
    assert_eq!(rig.top_name(), "PackageDialog");
    rig.focus_on("package-name");
    rig.text("tools");
    // Sin controles de carpeta: solo se crea dentro de pocketools de MITO.
    for gone in ["package-folder", "package-mode", "package-browse"] {
        assert!(!rig.has(gone), "{gone}");
    }
    let source = folder(&rig.f.engine, "tools");
    let screen = rig.draw();
    assert!(screen.contains(&source.display().to_string()), "{screen}");
    rig.focus_on("package-info");
    rig.text("My commands");
    rig.click("package-save");
    rig.wait();
    // Tras crear se abre directamente el centro del paquete nuevo.
    assert_eq!(rig.top_name(), "PackageCommandsDialog");
    assert!(!rig.has("commands-edit"));
    assert!(!rig.has("commands-shortcut"));
    assert!(!rig.has("commands-apply"));

    rig.click("commands-new");
    assert_eq!(rig.top_name(), "CommandEditor");
    rig.flow
        .top::<CommandEditor>()
        .set("hello", "@echo off\necho hello\n");
    rig.click("command-save");
    rig.wait();
    assert!(source.join("hello.cmd").is_file());
    assert!(rig.root_path().join("pocketools/tools/hello.cmd").is_file());
    rig.click("command-close-bottom");
    assert_eq!(rig.top_name(), "PackageCommandsDialog");

    rig.flow
        .top::<PackageCommandsDialog>()
        .entry_mut()
        .select(0);
    rig.click("commands-shortcut");
    rig.wait();
    assert_eq!(rig.top_name(), "ShortcutDialog");
    assert!(!rig.has("shortcut-coupled"));
    rig.focus_on("shortcut-badge");
    for _ in 0..8 {
        rig.key(KeyCode::Backspace);
    }
    rig.text("TEST");
    rig.focus_on("shortcut-arguments");
    rig.text("\"hello world\" -v");
    rig.click("shortcut-color-verde");
    rig.click("shortcut-confirm");
    rig.wait();
    assert_eq!(rig.top_name(), "PackageCommandsDialog");
    let links = rig.fakes.links.lock().unwrap().clone();
    assert_eq!(
        links,
        vec![(
            "one".to_owned(),
            "tools".to_owned(),
            "hello.cmd".to_owned(),
            "TEST".to_owned(),
            "verde".to_owned(),
            vec!["hello world".to_owned(), "-v".to_owned()],
        )]
    );
    assert!(rig.draw().contains("Acceso creado: "));
}

#[test]
fn t2_la_seleccion_habilita_editar_y_acceso_incluso_tras_refrescar() {
    let mut rig = Rig::root(
        |engine| {
            package(engine, "tools");
            script(engine, "tools", "hello", "echo hello");
        },
        |env, tr| Box::new(PackageCommandsDialog::new(env, tr, "tools", Some("one"))),
    );
    assert!(!rig.has("commands-edit") && !rig.has("commands-shortcut"));
    rig.flow
        .top::<PackageCommandsDialog>()
        .entry_mut()
        .select(0);
    assert!(rig.has("commands-edit") && rig.has("commands-shortcut"));
    rig.flow
        .top::<PackageCommandsDialog>()
        .profile_mut()
        .selected = None;
    assert!(!rig.has("commands-shortcut"));
    assert!(rig.has("commands-edit"));
    rig.flow.top::<PackageCommandsDialog>().entry_mut().selected = None;
    assert!(!rig.has("commands-edit"));

    // Con un trabajo en curso todo queda deshabilitado y después se restaura.
    rig.flow
        .top::<PackageCommandsDialog>()
        .entry_mut()
        .select(0);
    rig.flow
        .top::<PackageCommandsDialog>()
        .profile_mut()
        .select(0);
    assert!(rig.has("commands-edit"));
    rig.fakes.hold_folder.store(true, Ordering::SeqCst);
    rig.click("commands-folder");
    assert!(rig.flow.is_busy());
    for id in [
        "commands-edit",
        "commands-shortcut",
        "commands-new",
        "commands-folder",
    ] {
        assert!(!rig.has(id), "{id} debería estar deshabilitado");
    }
    // Esc no cierra mientras hay un trabajo en curso.
    assert_eq!(rig.key(KeyCode::Esc), Step::Stay);
    rig.fakes.hold_folder.store(false, Ordering::SeqCst);
    rig.wait();
    assert!(rig.has("commands-edit") && rig.has("commands-shortcut"));
    assert_eq!(
        rig.fakes.opened.lock().unwrap().clone(),
        vec![folder(&rig.f.engine, "tools")]
    );

    // Refrescar vuelve a crear el selector de comandos sin valor.
    rig.flow.refresh_hub(&rig.tr);
    assert!(!rig.has("commands-edit") && !rig.has("commands-shortcut"));
}

#[test]
fn t3_un_paquete_vivo_no_tiene_boton_de_actualizar() {
    let mut rig = Rig::list(|engine| package(engine, "tools"));
    assert!(!rig.has("pocketool-update-0"));
    assert!(rig.has("pocketool-manage-0"));
}

#[test]
fn t4_descartar_y_el_conflicto_externo_conservan_el_contenido() {
    let mut rig = Rig::root(
        |engine| package(engine, "tools"),
        |env, tr| {
            Box::new(CommandEditor::new(env, tr, "tools", None, "", None, Some("one")).unwrap())
        },
    );
    rig.flow.top::<CommandEditor>().set("hello", "echo first");
    rig.click("command-save");
    rig.wait();
    fs::write(
        folder(&rig.f.engine, "tools").join("hello.cmd"),
        "echo external",
    )
    .unwrap();
    rig.flow.top::<CommandEditor>().set("hello", "echo editor");
    rig.click("command-save");
    rig.wait();
    assert!(rig.draw().contains("fuera del editor"));
    assert_eq!(
        rig.flow.top::<CommandEditor>().content_text(),
        "echo editor"
    );
    rig.click("command-close-bottom");
    assert_eq!(rig.top_name(), "DiscardDialog");
    rig.click("discard-cancel");
    assert_eq!(rig.top_name(), "CommandEditor");
}

#[test]
fn t5_descartar_cierra_el_editor_sin_errores() {
    let mut rig = Rig::root(
        |engine| package(engine, "tools"),
        |env, tr| {
            Box::new(CommandEditor::new(env, tr, "tools", None, "", None, Some("one")).unwrap())
        },
    );
    rig.flow.top::<CommandEditor>().set("", "echo changed");
    rig.click("command-close-bottom");
    assert_eq!(rig.top_name(), "DiscardDialog");
    let step = rig.click("discard-confirm");
    assert_eq!(step, Step::Close(Outcome::Closed));
    assert_eq!(rig.flow.depth(), 0);
}

#[test]
fn t6_la_plantilla_documenta_el_profile_sin_sobrescribir_lo_editado() {
    let mut rig = Rig::root(
        |engine| {
            package(engine, "tools");
            engine.create_profile("two", Some("shared-work")).unwrap();
            // El profile existe pero su workspace compartido todavía no.
            let _ = fs::remove_dir_all(engine.root().join("workspaces").join("shared-work"));
            let mut profile = engine.profile("two").unwrap();
            profile.env = vec![("API_SECRET".into(), "private-value".into())];
            engine.save_profile("two", &profile).unwrap();
        },
        |env, tr| Box::new(PackageCommandsDialog::new(env, tr, "tools", Some("two"))),
    );
    rig.click("commands-new");
    let root = rig.root_path();
    let text = rig.flow.top::<CommandEditor>().content_text();
    assert!(text.starts_with("@echo off\nchcp 65001 >nul\n"), "{text}");
    assert!(text.contains("::MITO_PROFILE=two"));
    assert!(text.contains(&format!(
        "::MITO_WORKSPACE={}",
        root.join("workspaces").join("shared-work").display()
    )));
    assert!(text.contains(&format!("::HOME={}", root.join("home").display())));
    assert!(!text.contains("private-value") && !text.contains("API_SECRET"));
    assert!(!root.join("workspaces/shared-work").exists());

    choose_kind(&mut rig, 1);
    let text = rig.flow.top::<CommandEditor>().content_text();
    assert!(text.contains("# MITO_PROFILE=two"), "{text}");
    assert!(!text.contains("@echo off"));

    rig.flow.top::<CommandEditor>().set("", "Write-Host custom");
    choose_kind(&mut rig, 0);
    assert_eq!(
        rig.flow.top::<CommandEditor>().content_text(),
        "Write-Host custom"
    );
}

/// Elige la opción `index` de `command-kind` con el teclado: Intro abre, ↓ mueve, Intro elige.
fn choose_kind(rig: &mut Rig, index: usize) {
    rig.focus_on("command-kind");
    rig.key(KeyCode::Enter);
    rig.draw();
    for _ in 0..2 {
        rig.key(KeyCode::Up);
    }
    for _ in 0..index {
        rig.key(KeyCode::Down);
    }
    rig.key(KeyCode::Enter);
}

#[test]
fn t7_git_incluye_solo_lo_marcado_y_permite_reintentar() {
    require_git!();
    let mut rig = Rig::root(
        |engine| {
            create_package(engine, "tools", "My commands", true, "").unwrap();
            script(engine, "tools", "hello", "echo hello");
            fs::write(folder(engine, "tools").join("unrelated.txt"), "x").unwrap();
        },
        |env, tr| Box::new(GitDialog::new(env, tr, "tools", ["hello.cmd".to_owned()]).unwrap()),
    );
    rig.wait();
    assert_eq!(
        rig.flow.top::<GitDialog>().checked(),
        vec![true, false, false]
    );
    let screen = rig.draw();
    assert!(
        screen.contains("??  hello.cmd") && screen.contains("??  unrelated.txt"),
        "{screen}"
    );
    // El push falla (nada escucha en ese puerto); el commit se conserva.
    rig.focus_on("git-url");
    rig.text("http://127.0.0.1:9/offline.git");
    rig.click("git-push");
    rig.wait();
    let message = rig.flow.top::<GitDialog>().message_text().to_owned();
    assert!(
        message.starts_with("Los archivos y commits locales se conservan. Falló la subida: "),
        "{message}"
    );
    assert!(!rig.has("git-push"));
    let tools = folder(&rig.f.engine, "tools");
    let files = git_cli(&tools, &["show", "--name-only", "--format=", "HEAD"]);
    assert_eq!(files, "hello.cmd");

    rig.click("git-refresh");
    rig.wait();
    assert!(rig.has("git-upload"));
    let before = git_cli(&tools, &["rev-parse", "HEAD"]);
    rig.click("git-upload");
    rig.wait();
    assert!(
        rig.flow
            .top::<GitDialog>()
            .message_text()
            .contains("Falló la subida")
    );
    // «Subir commits» no crea ningún commit nuevo.
    assert_eq!(git_cli(&tools, &["rev-parse", "HEAD"]), before);
}

// --- PocketoolsDialog -----------------------------------------------------------------------

#[test]
fn la_lista_vacia_explica_como_configurar_paquetes() {
    let mut rig = Rig::list(|_| {});
    let screen = rig.draw();
    assert!(screen.contains("POCKETOOLS"));
    assert!(screen.contains(
        "Añade pocketool.<nombre> en Configuración para configurar un repositorio Git o una carpeta local."
    ));
    assert!(screen.contains(
        "Compartidas por todos los profiles. Los comandos locales están disponibles al guardar."
    ));
    assert!(rig.has("pocketools-create") && rig.has("pocketools-close"));
}

#[test]
fn la_lista_muestra_nombre_descripcion_y_origen_y_el_aviso_de_sin_sincronizar() {
    let mut rig = Rig::list(|engine| {
        package(engine, "tools");
        config(
            engine,
            "pocketool.remote=https://example.invalid/remote.git\n",
        );
    });
    let screen = rig.draw();
    assert!(
        screen.contains("tools") && screen.contains("My commands"),
        "{screen}"
    );
    assert!(screen.contains("pocketools/tools"));
    assert!(screen.contains("remote") && screen.contains("https://example.invalid/remote.git"));
    assert!(screen.contains("Sin sincronizar o pocketool.json no válido"));
    // El paquete vivo no se actualiza; el remoto sí. «Actualizar» va antes que «Comandos».
    assert!(!rig.has("pocketool-update-0") && rig.has("pocketool-update-1"));
    let order = rig.flow.focus().order();
    let at = |id: &str| order.iter().position(|known| known == id).unwrap();
    assert!(at("pocketools-close") < at("pocketools-create"));
    assert!(at("pocketools-create") < at("pocketool-manage-0"));
    assert!(at("pocketool-manage-0") < at("pocketool-update-1"));
    assert!(at("pocketool-update-1") < at("pocketool-manage-1"));
}

#[test]
fn un_error_al_leer_los_paquetes_se_muestra_en_el_dialogo() {
    let mut rig = Rig::list(|engine| {
        config(
            engine,
            "pocketool.a=pocketools/a\npocketool.A=pocketools/a\n",
        );
    });
    let screen = rig.draw();
    assert!(screen.contains("Pocketool repetida: a"), "{screen}");
    assert!(rig.has("pocketools-create"));
}

#[test]
fn la_lista_se_desplaza_para_mostrar_el_paquete_enfocado() {
    let mut rig = Rig::list(|engine| {
        for index in 0..8 {
            config(
                engine,
                &format!(
                    "pocketool.p{index}=https://example.invalid/p{index}.git
"
                ),
            );
        }
    });
    let screen = rig.stable(100, 24);
    assert!(screen.contains("p0") && !screen.contains("p7"), "{screen}");
    rig.draw();
    for _ in 0..40 {
        rig.flow.focus().next();
        if rig.flow.focus().focused() == Some("pocketool-manage-7") {
            break;
        }
    }
    let screen = testing::buffer_text(&rig.buffer(100, 24));
    assert!(
        screen.contains("https://example.invalid/p7.git"),
        "{screen}"
    );
    assert!(rig.flow.focus().area_of("pocketool-manage-7").is_some());
}

#[test]
fn escape_y_la_cabecera_cierran_la_lista() {
    let mut rig = Rig::list(|_| {});
    assert_eq!(rig.key(KeyCode::Esc), Step::Close(Outcome::Closed));
    let mut rig = Rig::list(|_| {});
    assert_eq!(rig.click("pocketools-close"), Step::Close(Outcome::Closed));
}

/// Origen local fuera de MITO con un `pocketool.json` y un comando.
fn local_source(engine: &Engine, root: &Path) -> PathBuf {
    let source = root.join("origen");
    fs::create_dir_all(&source).unwrap();
    fs::write(
        source.join("pocketool.json"),
        json!({"info": "Corporate tools"}).to_string(),
    )
    .unwrap();
    fs::write(source.join("hello.cmd"), "@echo off\necho hello\n").unwrap();
    config(engine, &format!("pocketool.tools={}\n", source.display()));
    source
}

#[test]
fn actualizar_sincroniza_en_segundo_plano_y_lo_registra() {
    let origin = tempfile::tempdir().unwrap();
    let mut rig = Rig::list(|engine| {
        local_source(engine, origin.path());
    });
    assert!(rig.has("pocketool-update-0"));
    rig.click("pocketool-update-0");
    // Mientras corre, todo está deshabilitado y Esc no cierra.
    assert!(rig.flow.is_busy());
    for id in [
        "pocketool-update-0",
        "pocketool-manage-0",
        "pocketools-create",
    ] {
        assert!(!rig.has(id), "{id}");
    }
    assert!(rig.draw().contains("Sincronizando tools…"));
    rig.wait();
    let screen = rig.draw();
    assert!(
        screen.contains(
            "tools actualizada. Abre una nueva pestaña o aplicación para cargar su PATH."
        ),
        "{screen}"
    );
    assert!(screen.contains("Corporate tools"));
    assert!(folder(&rig.f.engine, "tools").join("hello.cmd").is_file());
    let logs = rig.logs();
    assert!(
        logs.iter()
            .any(|(text, error)| text == "Sincronizando pocketool tools…" && !error),
        "{logs:?}"
    );
    assert!(rig.has("pocketool-update-0"));
    assert_eq!(rig.key(KeyCode::Esc), Step::Close(Outcome::Closed));
}

#[test]
fn un_fallo_al_actualizar_se_muestra_y_va_al_log_como_error() {
    let mut rig = Rig::list(|engine| {
        config(engine, "pocketool.remote=http://127.0.0.1:9/none.git\n");
    });
    rig.click("pocketool-update-0");
    rig.wait();
    let screen = rig.draw();
    assert!(screen.contains("Error: "), "{screen}");
    let logs = rig.logs();
    assert!(
        logs.iter()
            .any(|(text, error)| *error && text.starts_with("Error: ")),
        "{logs:?}"
    );
    // Los botones vuelven a estar habilitados.
    assert!(rig.has("pocketool-update-0") && rig.has("pocketools-create"));
}

#[test]
fn comandos_abre_el_centro_y_al_cerrarlo_se_recarga_la_lista() {
    let mut rig = Rig::list(|engine| package(engine, "tools"));
    rig.click("pocketool-manage-0");
    assert_eq!(rig.top_name(), "PackageCommandsDialog");
    assert_eq!(rig.key(KeyCode::Esc), Step::Stay);
    assert_eq!(rig.top_name(), "PocketoolsDialog");
}

// --- PackageDialog ----------------------------------------------------------------------------

fn package_root() -> Rig {
    Rig::root(|_| {}, |env, tr| Box::new(PackageDialog::new(env, tr)))
}

#[test]
fn el_alta_empieza_sin_url_y_la_casilla_de_git_la_habilita() {
    let mut rig = package_root();
    let screen = rig.draw();
    assert!(screen.contains("Crear carpeta de Pocketools"));
    assert!(screen.contains("La carpeta se creará dentro de pocketools de MITO."));
    assert!(
        screen.contains(
            "El repositorio remoto debe existir. MITO no crea repositorios en el servidor."
        )
    );
    assert!(!rig.has("package-url"));
    rig.click("package-git");
    assert!(rig.has("package-url"));
    rig.click("package-git");
    assert!(!rig.has("package-url"));
}

#[test]
fn el_destino_sigue_al_nombre_y_un_nombre_invalido_no_lo_cambia() {
    let mut rig = package_root();
    let pocketools = rig.root_path().join("pocketools");
    rig.focus_on("package-name");
    rig.text("tools");
    assert!(
        rig.draw()
            .contains(&pocketools.join("tools").display().to_string())
    );
    rig.text(" x");
    let screen = rig.draw();
    assert!(
        !screen.contains(&pocketools.join("tools").display().to_string()),
        "{screen}"
    );
    assert!(screen.contains(&pocketools.display().to_string()));
}

#[test]
fn cancelar_y_escape_cierran_y_no_crean_nada() {
    let mut rig = package_root();
    assert_eq!(rig.click("package-cancel"), Step::Close(Outcome::Closed));
    let mut rig = package_root();
    assert_eq!(rig.key(KeyCode::Esc), Step::Close(Outcome::Closed));
    let mut rig = package_root();
    assert_eq!(rig.click("package-close"), Step::Close(Outcome::Closed));
    assert!(!rig.root_path().join("pocketools/tools").exists());
}

#[test]
fn los_errores_del_alta_se_muestran_en_el_dialogo_y_no_la_cierran() {
    let mut rig = package_root();
    rig.focus_on("package-name");
    rig.text("tools");
    rig.click("package-save");
    assert!(rig.flow.is_busy());
    rig.wait();
    assert_eq!(rig.top_name(), "PackageDialog");
    assert!(
        rig.draw()
            .contains("Introduce una descripción para el paquete.")
    );
    // Otro intento con descripción funciona.
    rig.focus_on("package-info");
    rig.text("My commands");
    rig.click("package-save");
    rig.wait();
    assert!(
        rig.root_path()
            .join("pocketools/tools/pocketool.json")
            .is_file()
    );
}

#[test]
fn intro_en_un_campo_envia_el_alta_y_ocupado_deshabilita_todo() {
    let mut rig = package_root();
    rig.focus_on("package-name");
    rig.text("tools");
    rig.focus_on("package-info");
    rig.text("My commands");
    rig.key(KeyCode::Enter);
    assert!(rig.flow.is_busy());
    let screen = rig.draw();
    assert!(screen.contains("Procesando…"), "{screen}");
    for id in [
        "package-name",
        "package-info",
        "package-git",
        "package-save",
        "package-cancel",
    ] {
        assert!(!rig.has(id), "{id}");
    }
    rig.wait();
    assert!(rig.root_path().join("pocketools/tools").is_dir());
}

#[test]
fn un_nombre_repetido_se_informa() {
    let mut rig = Rig::root(
        |engine| package(engine, "tools"),
        |env, tr| Box::new(PackageDialog::new(env, tr)),
    );
    rig.focus_on("package-name");
    rig.text("tools");
    rig.focus_on("package-info");
    rig.text("Otra");
    rig.click("package-save");
    rig.wait();
    assert!(rig.draw().contains("Pocketool repetida: tools"));
}

// --- DiscardDialog ----------------------------------------------------------------------------

#[test]
fn descartar_empieza_en_cancelar_y_escape_cancela() {
    let mut rig = Rig::root(|_| {}, |_, _| Box::new(DiscardDialog::new()));
    let screen = rig.draw();
    assert!(screen.contains("Hay cambios sin guardar. ¿Descartarlos?"));
    assert_eq!(rig.flow.focus().focused(), Some("discard-cancel"));
    assert_eq!(rig.key(KeyCode::Esc), Step::Close(Outcome::Closed));
}

// --- CommandEditor -------------------------------------------------------------------------------

fn editor_root(profile: &'static str) -> impl FnOnce(&Env, &Translator) -> Box<dyn Screen> {
    move |env, tr| {
        Box::new(CommandEditor::new(env, tr, "tools", None, "", None, Some(profile)).unwrap())
    }
}

#[test]
fn el_editor_nuevo_lleva_la_plantilla_cmd_y_los_botones_del_original() {
    let mut rig = Rig::root(|engine| package(engine, "tools"), editor_root("one"));
    let screen = rig.draw();
    assert!(screen.contains("Editar comando") && screen.contains("tools · "));
    assert!(screen.contains("UTF-8 · CMD: %~dp0 · PowerShell: $PSScriptRoot"));
    assert!(screen.contains("@echo off") && screen.contains("chcp 65001 >nul"));
    assert!(screen.contains("CMD (.cmd)"));
    let order = rig.flow.focus().order();
    assert_eq!(
        order,
        [
            "command-close",
            "command-name",
            "command-kind",
            "command-content",
            "command-folder",
            "command-save",
            "command-close-bottom"
        ]
    );
    // Sin repositorio, «Guardar y revisar Git» está deshabilitado.
    assert!(!rig.has("command-git"));
}

#[test]
fn el_tipo_solo_cambia_la_plantilla_si_el_texto_es_exactamente_una_plantilla() {
    let mut rig = Rig::root(|engine| package(engine, "tools"), editor_root("one"));
    choose_kind(&mut rig, 1);
    assert!(
        rig.flow
            .top::<CommandEditor>()
            .content_text()
            .starts_with("# PowerShell")
    );
    choose_kind(&mut rig, 0);
    assert!(
        rig.flow
            .top::<CommandEditor>()
            .content_text()
            .starts_with("@echo off")
    );
    // Un espacio añadido impide la sustitución.
    rig.focus_on("command-content");
    rig.text(" ");
    let edited = rig.flow.top::<CommandEditor>().content_text();
    choose_kind(&mut rig, 1);
    assert_eq!(rig.flow.top::<CommandEditor>().content_text(), edited);
}

#[test]
fn un_comando_existente_conserva_su_texto_al_cambiar_el_tipo() {
    let mut rig = Rig::root(
        |engine| {
            package(engine, "tools");
            script(engine, "tools", "hello", "echo hello");
        },
        |env, tr| {
            Box::new(
                CommandEditor::new(
                    env,
                    tr,
                    "tools",
                    Some("hello.cmd"),
                    "echo hello",
                    None,
                    None,
                )
                .unwrap(),
            )
        },
    );
    choose_kind(&mut rig, 1);
    assert_eq!(rig.flow.top::<CommandEditor>().content_text(), "echo hello");
    assert_eq!(rig.flow.top::<CommandEditor>().current().0, "hello");
}

#[test]
fn cerrar_sin_cambios_cierra_y_con_cambios_pregunta() {
    let mut rig = Rig::root(|engine| package(engine, "tools"), editor_root("one"));
    assert_eq!(rig.click("command-close"), Step::Close(Outcome::Closed));
    let mut rig = Rig::root(|engine| package(engine, "tools"), editor_root("one"));
    rig.flow.top::<CommandEditor>().set("", "otra cosa");
    assert_eq!(rig.click("command-close"), Step::Stay);
    assert_eq!(rig.top_name(), "DiscardDialog");
    // Esc en el descarte cancela y el editor sigue con su texto.
    rig.key(KeyCode::Esc);
    assert_eq!(rig.top_name(), "CommandEditor");
    assert_eq!(rig.flow.top::<CommandEditor>().content_text(), "otra cosa");
}

#[test]
fn guardar_confirma_y_deja_de_haber_cambios() {
    let mut rig = Rig::root(|engine| package(engine, "tools"), editor_root("one"));
    rig.flow.top::<CommandEditor>().set("hello", "echo hello");
    rig.click("command-save");
    assert!(rig.flow.is_busy());
    assert!(rig.draw().contains("Procesando…"));
    rig.wait();
    assert!(rig.draw().contains("Guardado y disponible en MITO."));
    assert!(folder(&rig.f.engine, "tools").join("hello.cmd").is_file());
    // Guardado: cerrar ya no pregunta.
    assert_eq!(rig.key(KeyCode::Esc), Step::Close(Outcome::Closed));
}

#[test]
fn los_errores_de_guardado_se_muestran_y_no_registran_incidencias() {
    let mut rig = Rig::root(|engine| package(engine, "tools"), editor_root("one"));
    rig.flow.top::<CommandEditor>().set("hello", "  ");
    rig.click("command-save");
    rig.wait();
    assert!(
        rig.draw()
            .contains("Introduce el contenido del script, sin caracteres nulos.")
    );
    rig.flow.top::<CommandEditor>().set("a.b", "echo x");
    rig.click("command-save");
    rig.wait();
    assert!(
        rig.draw()
            .contains("Usa un nombre sin extensión: letras, números, guion o guion bajo.")
    );
    // Son errores de validación esperados: no hay incidencias en el registro local.
    let incidents = rig.root_path().join("logs");
    let files: Vec<_> = fs::read_dir(&incidents)
        .map(|entries| {
            entries
                .filter_map(std::result::Result::ok)
                .map(|e| e.file_name())
                .collect()
        })
        .unwrap_or_default();
    assert!(
        files
            .iter()
            .all(|name| name.to_string_lossy() == "mito.log"),
        "{files:?}"
    );
    // Y el diálogo de descartar sigue apareciendo tras un error de guardado.
    rig.click("command-close-bottom");
    assert_eq!(rig.top_name(), "DiscardDialog");
}

#[test]
fn abrir_carpeta_usa_la_integracion() {
    let mut rig = Rig::root(|engine| package(engine, "tools"), editor_root("one"));
    rig.click("command-folder");
    rig.wait();
    assert_eq!(
        rig.fakes.opened.lock().unwrap().clone(),
        vec![folder(&rig.f.engine, "tools")]
    );
}

#[test]
fn en_el_editor_tab_indenta_cuatro_espacios_y_escape_saca_el_foco() {
    let mut rig = Rig::root(|engine| package(engine, "tools"), editor_root("one"));
    rig.flow.top::<CommandEditor>().set("", "");
    rig.focus_on("command-content");
    rig.key(KeyCode::Tab);
    assert_eq!(rig.flow.top::<CommandEditor>().content_text(), "    ");
    assert_eq!(rig.flow.focus().focused(), Some("command-content"));
    // Esc no cierra el diálogo: pasa el foco al siguiente control.
    assert_eq!(rig.key(KeyCode::Esc), Step::Stay);
    assert_eq!(rig.flow.focus().focused(), Some("command-folder"));
    assert_eq!(rig.top_name(), "CommandEditor");
}

#[test]
fn guardar_y_revisar_git_abre_git_con_lo_guardado_marcado() {
    require_git!();
    let mut rig = Rig::root(
        |engine| {
            create_package(engine, "tools", "My commands", true, "").unwrap();
        },
        editor_root("one"),
    );
    assert!(rig.has("command-git"));
    rig.flow.top::<CommandEditor>().set("hello", "echo hello");
    rig.click("command-git");
    rig.wait();
    assert_eq!(rig.top_name(), "GitDialog");
    rig.wait();
    let checked = rig.flow.top::<GitDialog>().checked();
    assert!(!checked.is_empty() && checked.iter().any(|c| *c));
    let screen = rig.draw();
    assert!(
        screen.contains("hello.cmd") && screen.contains("pocketool.json"),
        "{screen}"
    );
    // El editor queda debajo.
    rig.key(KeyCode::Esc);
    assert_eq!(rig.top_name(), "CommandEditor");
}

// --- GitDialog ---------------------------------------------------------------------------------

fn git_root(
    preferred: &'static [&'static str],
) -> impl FnOnce(&Env, &Translator) -> Box<dyn Screen> {
    move |env, tr| {
        Box::new(
            GitDialog::new(env, tr, "tools", preferred.iter().map(|s| (*s).to_owned())).unwrap(),
        )
    }
}

#[test]
fn git_sin_repositorio_muestra_el_error_y_deja_los_botones_deshabilitados() {
    let mut rig = Rig::root(|engine| package(engine, "tools"), git_root(&[]));
    rig.wait();
    assert!(rig.flow.top::<GitDialog>().message_text().len() > 1);
    for id in ["git-commit", "git-push", "git-upload"] {
        assert!(!rig.has(id), "{id}");
    }
    assert!(rig.has("git-refresh"));
    assert!(rig.draw().contains("Revisar Git"));
}

fn git_ready(engine: &Engine) {
    create_package(engine, "tools", "My commands", true, "").unwrap();
    script(engine, "tools", "hello", "echo hello");
    let tools = folder(engine, "tools");
    git_cli(&tools, &["add", "--all"]);
    git_cli(&tools, &["commit", "-m", "Semilla"]);
}

#[test]
fn git_sin_cambios_ofrece_solo_subir_commits() {
    require_git!();
    let mut rig = Rig::root(git_ready, git_root(&[]));
    rig.wait();
    let screen = rig.draw();
    assert!(
        screen.contains("Sin cambios. Puedes reintentar la subida de commits pendientes."),
        "{screen}"
    );
    assert!(screen.contains("Rama: "));
    assert!(!rig.has("git-commit") && !rig.has("git-push"));
    assert!(rig.has("git-upload"));
}

#[test]
fn git_exige_archivos_marcados_y_mensaje_y_permite_corregir() {
    require_git!();
    let mut rig = Rig::root(
        |engine| {
            git_ready(engine);
            fs::write(folder(engine, "tools").join("nuevo.cmd"), "echo nuevo").unwrap();
        },
        git_root(&[]),
    );
    rig.wait();
    assert_eq!(rig.flow.top::<GitDialog>().checked(), vec![false]);
    rig.click("git-commit");
    assert!(!rig.flow.is_busy());
    assert!(
        rig.draw()
            .contains("Selecciona los archivos que quieres incluir en el commit.")
    );
    rig.click("git-file-0");
    assert_eq!(rig.flow.top::<GitDialog>().checked(), vec![true]);
    // Mensaje vacío: el error del motor se muestra y se puede reintentar.
    rig.focus_on("git-message");
    for _ in 0..40 {
        rig.key(KeyCode::Backspace);
    }
    rig.click("git-commit");
    rig.wait();
    assert!(rig.draw().contains("Introduce el mensaje del commit."));
    assert!(rig.has("git-commit"));
    rig.focus_on("git-message");
    rig.text("Añade nuevo");
    rig.click("git-commit");
    rig.wait();
    assert!(rig.draw().contains("Commit creado."));
    assert_eq!(
        git_cli(
            &folder(&rig.f.engine, "tools"),
            &["log", "-1", "--format=%s"]
        ),
        "Añade nuevo"
    );
    // Tras el commit hay que revisar otra vez.
    assert!(!rig.has("git-commit") && !rig.has("git-upload"));
}

#[test]
fn git_se_cierra_con_escape_y_con_la_cabecera() {
    let mut rig = Rig::root(|engine| package(engine, "tools"), git_root(&[]));
    rig.wait();
    assert_eq!(rig.key(KeyCode::Esc), Step::Close(Outcome::Closed));
    let mut rig = Rig::root(|engine| package(engine, "tools"), git_root(&[]));
    rig.wait();
    assert_eq!(rig.click("git-close"), Step::Close(Outcome::Closed));
}

// --- PackageCommandsDialog -----------------------------------------------------------------------

#[test]
fn un_paquete_por_url_es_de_solo_lectura_y_ofrece_editar_la_copia_local() {
    let mut rig = Rig::root(
        |engine| {
            config(
                engine,
                "pocketool.remote=https://example.invalid/remote.git\n",
            );
        },
        |env, tr| Box::new(PackageCommandsDialog::new(env, tr, "remote", Some("one"))),
    );
    let screen = rig.draw();
    assert!(screen.contains("https://example.invalid/remote.git"));
    assert!(
        screen.contains("Editar copia local conserva los archivos y descarga el"),
        "{screen}"
    );
    assert!(screen.contains("Después, gestiona las"), "{screen}");
    assert!(rig.has("commands-source"));
    for id in [
        "commands-new",
        "commands-edit",
        "commands-folder",
        "commands-git",
    ] {
        assert!(!rig.has(id), "{id}");
    }
    assert!(!rig.flow.top::<PackageCommandsDialog>().has_folder());
}

#[test]
fn un_paquete_local_no_ofrece_editar_la_copia_local() {
    let mut rig = Rig::root(|engine| package(engine, "tools"), commands_root());
    assert!(!rig.has("commands-source"));
    assert!(rig.has("commands-new") && rig.has("commands-folder"));
    assert!(!rig.has("commands-git"));
    assert!(rig.draw().contains("Selecciona un comando"));
}

fn commands_root() -> impl FnOnce(&Env, &Translator) -> Box<dyn Screen> {
    |env, tr| Box::new(PackageCommandsDialog::new(env, tr, "tools", Some("one")))
}

#[test]
fn editar_abre_el_editor_con_el_contenido_del_comando() {
    let mut rig = Rig::root(
        |engine| {
            package(engine, "tools");
            script(engine, "tools", "hello", "echo hi");
        },
        commands_root(),
    );
    rig.flow
        .top::<PackageCommandsDialog>()
        .entry_mut()
        .select(0);
    rig.click("commands-edit");
    rig.wait();
    assert_eq!(rig.top_name(), "CommandEditor");
    assert_eq!(rig.flow.top::<CommandEditor>().content_text(), "echo hi");
    assert_eq!(rig.flow.top::<CommandEditor>().current().0, "hello");
}

#[test]
fn ejecutar_lanza_el_comando_en_una_pestana_por_la_integracion() {
    let mut rig = Rig::root(
        |engine| {
            package(engine, "tools");
            script(engine, "tools", "hello", "echo hi");
        },
        commands_root(),
    );
    assert!(!rig.has("commands-run"));
    rig.flow
        .top::<PackageCommandsDialog>()
        .entry_mut()
        .select(0);
    rig.click("commands-run");
    rig.wait();
    assert_eq!(
        rig.fakes.runs.lock().unwrap().clone(),
        vec![("one".to_owned(), "tools".to_owned(), "hello.cmd".to_owned())]
    );
}

#[test]
fn cancelar_el_acceso_directo_no_crea_nada() {
    let mut rig = Rig::root(
        |engine| {
            package(engine, "tools");
            script(engine, "tools", "hello", "echo hi");
        },
        commands_root(),
    );
    rig.flow
        .top::<PackageCommandsDialog>()
        .entry_mut()
        .select(0);
    rig.click("commands-shortcut");
    rig.wait();
    assert_eq!(rig.top_name(), "ShortcutDialog");
    rig.key(KeyCode::Esc);
    assert_eq!(rig.top_name(), "PackageCommandsDialog");
    assert!(rig.fakes.links.lock().unwrap().is_empty());
}

#[test]
fn un_comando_que_ya_no_existe_se_informa_antes_de_abrir_el_acceso() {
    let mut rig = Rig::root(
        |engine| {
            package(engine, "tools");
            script(engine, "tools", "hello", "echo hi");
        },
        commands_root(),
    );
    rig.flow
        .top::<PackageCommandsDialog>()
        .entry_mut()
        .select(0);
    fs::remove_file(folder(&rig.f.engine, "tools").join("hello.cmd")).unwrap();
    rig.click("commands-shortcut");
    rig.wait();
    assert_eq!(rig.top_name(), "PackageCommandsDialog");
    assert!(rig.draw().contains("No existe hello.cmd"));
}

// --- aspecto ------------------------------------------------------------------------------------

#[test]
fn aspecto_de_la_lista() {
    let mut rig = Rig::list(|engine| {
        package(engine, "tools");
        config(
            engine,
            "pocketool.remote=https://example.invalid/remote.git\n",
        );
    });
    insta::assert_snapshot!(rig.stable(110, 32));
}

#[test]
fn aspecto_del_alta_de_paquete() {
    let mut rig = package_root();
    rig.focus_on("package-name");
    rig.text("tools");
    insta::assert_snapshot!(rig.stable(110, 24));
}

#[test]
fn aspecto_del_descarte() {
    let mut rig = Rig::root(|_| {}, |_, _| Box::new(DiscardDialog::new()));
    insta::assert_snapshot!(rig.stable(80, 12));
}

#[test]
fn aspecto_del_editor() {
    let mut rig = Rig::root(|engine| package(engine, "tools"), editor_root("one"));
    rig.flow
        .top::<CommandEditor>()
        .set("hello", "@echo off\necho hello\n");
    insta::assert_snapshot!(rig.stable(110, 30));
}

#[test]
fn aspecto_de_git_con_cambios() {
    require_git!();
    let mut rig = Rig::root(
        |engine| {
            create_package(engine, "tools", "My commands", true, "").unwrap();
            script(engine, "tools", "hello", "echo hello");
            fs::write(folder(engine, "tools").join("unrelated.txt"), "x").unwrap();
        },
        git_root(&["hello.cmd"]),
    );
    rig.wait();
    let text = rig.stable(110, 30);
    // El nombre de la rama inicial depende de la configuración de Git del equipo.
    let text = text
        .lines()
        .map(|line| {
            let Some(at) = line.find("Rama: ") else {
                return line.to_owned();
            };
            let width = line.chars().count();
            let mut fixed: String = line[..at].to_owned();
            fixed.push_str("Rama: <rama>");
            while fixed.chars().count() + 1 < width {
                fixed.push(' ');
            }
            fixed.push('│');
            fixed
        })
        .collect::<Vec<_>>()
        .join(
            "
",
        );
    insta::assert_snapshot!(text);
}

#[test]
fn aspecto_del_centro_de_un_paquete_local() {
    let mut rig = Rig::root(
        |engine| {
            package(engine, "tools");
            script(engine, "tools", "hello", "echo hi");
        },
        commands_root(),
    );
    rig.flow
        .top::<PackageCommandsDialog>()
        .entry_mut()
        .select(0);
    insta::assert_snapshot!(rig.stable(110, 30));
}

#[test]
fn aspecto_del_centro_de_un_paquete_por_url() {
    let mut rig = Rig::root(
        |engine| {
            config(
                engine,
                "pocketool.remote=https://example.invalid/remote.git\n",
            );
        },
        |env, tr| Box::new(PackageCommandsDialog::new(env, tr, "remote", Some("one"))),
    );
    insta::assert_snapshot!(rig.stable(110, 30));
}

#[test]
fn lo_que_no_esta_enchufado_devuelve_un_error_claro() {
    let integration = crate::integration::Integration::system();
    let f = fx();
    let error = (integration.run_pocketool)(&f.engine, "one", "tools", "hello.cmd").unwrap_err();
    assert!(error.to_string().contains("No disponible"), "{error}");
    let error =
        (integration.link_pocketool)(&f.engine, "one", "tools", "hello.cmd", "AB", "azul", &[])
            .unwrap_err();
    assert!(error.to_string().contains("No disponible"), "{error}");
}

#[test]
fn el_profile_de_referencia_se_ignora_si_no_existe() {
    let mut rig = Rig::root(
        |engine| {
            package(engine, "tools");
            script(engine, "tools", "hello", "echo hi");
        },
        |env, tr| {
            Box::new(PackageCommandsDialog::new(
                env,
                tr,
                "tools",
                Some("no-existe"),
            ))
        },
    );
    rig.flow
        .top::<PackageCommandsDialog>()
        .entry_mut()
        .select(0);
    assert!(rig.has("commands-edit"));
    assert!(!rig.has("commands-shortcut"));
}

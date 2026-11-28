//! Pruebas de `terminal_command`, `launch` y `shortcut_command`
//! (`test_shortcut_launcher_opens_owned_terminal_with_mito_icon` y afines).

use std::cell::RefCell;
use std::fs;

use mito_engine::pocketools::authoring::{Kind, Mode, register, save_script};
use mito_engine::pocketools::execution::decoded_arguments;

use super::*;

/// Instancia con Windows Terminal de pega, el profile `one` y el paquete `tools` con
/// `hello.cmd`.
fn instance() -> (tempfile::TempDir, Engine) {
    let dir = tempfile::tempdir().unwrap();
    let base = dunce::canonicalize(dir.path()).unwrap();
    fs::create_dir_all(base.join("mito")).unwrap();
    let engine = Engine::new(base.join("mito"));
    engine.initialize().unwrap();
    let folder = engine.layout().windows_terminal();
    fs::create_dir_all(&folder).unwrap();
    fs::write(folder.join("WindowsTerminal.exe"), b"terminal").unwrap();
    engine.create_profile("one", None).unwrap();
    register(
        &engine,
        "tools",
        &base.join("source"),
        "My tools",
        Mode::New,
        "",
        None,
    )
    .unwrap();
    save_script(
        &engine,
        "tools",
        "hello",
        Kind::Cmd,
        "echo hello",
        None,
        None,
        None,
    )
    .unwrap();
    (dir, engine)
}

fn arguments() -> Vec<String> {
    ["a;b", "two words"].map(str::to_owned).into()
}

#[test]
fn la_pestana_usa_la_terminal_con_icono_y_argumentos_codificados() {
    let (_dir, engine) = instance();
    let branded = engine.layout().branded_terminal_exe();
    fs::write(&branded, b"yito").unwrap();
    let launched = RefCell::new(Vec::new());
    launch_with(
        &engine,
        "one",
        "tools",
        "hello.cmd",
        &arguments(),
        &|argv| {
            launched.borrow_mut().push(argv.to_vec());
            Ok(())
        },
    )
    .unwrap();
    let launched = launched.into_inner();
    assert_eq!(launched.len(), 1);
    let argv = &launched[0];
    assert_eq!(argv[0], branded.display().to_string());
    let title = argv.iter().position(|a| a == "--title").unwrap();
    assert_eq!(argv[title + 1], "tools/hello.cmd (one)");
    let mito = argv
        .iter()
        .position(|a| *a == engine.layout().mito_exe().display().to_string())
        .unwrap();
    assert_eq!(
        argv[mito + 1..mito + 9],
        [
            "pocketool-run",
            "--owned",
            "--profile",
            "one",
            "--package",
            "tools",
            "--entry",
            "hello.cmd"
        ]
    );
    assert_eq!(argv[mito + 9], "--arguments64");
    assert_eq!(decoded_arguments(&argv[mito + 10]).unwrap(), arguments());
    assert_eq!(argv.len(), mito + 11, "los argumentos van en un solo token");
}

#[test]
fn el_acceso_apunta_a_mitow_sin_owned() {
    let (_dir, engine) = instance();
    let argv = shortcut_command(&engine, "ONE", "Tools", "hello.cmd", &arguments()).unwrap();
    assert_eq!(argv[0], engine.layout().mitow_exe().display().to_string());
    assert_eq!(
        argv[1..9],
        [
            "pocketool-run",
            "--profile",
            "one",
            "--package",
            "tools",
            "--entry",
            "hello.cmd",
            "--arguments64"
        ]
    );
    assert!(!argv.iter().any(|a| a == "--owned"));
    assert_eq!(decoded_arguments(&argv[9]).unwrap(), arguments());
    // El acceso no necesita Windows Terminal.
    fs::remove_file(engine.layout().windows_terminal_exe()).unwrap();
    assert!(shortcut_command(&engine, "one", "tools", "hello.cmd", &[]).is_ok());
}

#[test]
fn los_errores_se_detectan_antes_de_abrir_nada() {
    let (_dir, engine) = instance();
    let spawned = RefCell::new(0);
    let spawn = |_: &[String]| {
        *spawned.borrow_mut() += 1;
        Ok(())
    };
    let message = |result: Result<()>| result.unwrap_err().to_string();
    assert_eq!(
        message(launch_with(
            &engine,
            "one",
            "tools",
            "nada.cmd",
            &[],
            &spawn
        )),
        "No existe nada.cmd"
    );
    assert_eq!(
        message(launch_with(
            &engine,
            "one",
            "nada",
            "hello.cmd",
            &[],
            &spawn
        )),
        "Pocketool no configurada: nada"
    );
    assert!(
        launch_with(&engine, "dos", "tools", "hello.cmd", &[], &spawn).is_err(),
        "profile inexistente"
    );
    assert_eq!(
        message(launch_with(&engine, "one", "tools", "a&b.cmd", &[], &spawn)),
        "Usa un nombre sin extensión: letras, números, guion o guion bajo."
    );
    // Las comillas no caben en un .cmd.
    let quoted = ["di \"algo\"".to_owned()];
    let error = launch_with(&engine, "one", "tools", "hello.cmd", &quoted, &spawn);
    assert!(message(error).contains("INVALID_ARGUMENT"));
    let nul = ["a\0b".to_owned()];
    assert!(terminal_command(&engine, "one", "tools", "hello.cmd", &nul).is_err());
    assert_eq!(*spawned.borrow(), 0);
    // Sin Windows Terminal portable.
    fs::remove_file(engine.layout().windows_terminal_exe()).unwrap();
    let error = terminal_command(&engine, "one", "tools", "hello.cmd", &[]).unwrap_err();
    assert_eq!(
        error.to_string(),
        "Falta Windows Terminal portable. Ejecuta mito.cmd bootstrap."
    );
}

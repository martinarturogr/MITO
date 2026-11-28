//! Resolución y ejecución de comandos (partes del motor de `test_pocketool_authoring.py`:
//! selección vacía, resolución de la copia instalada, argumentos y ejecución).
//!
//! Quedan para otras capas las pruebas de accesos directos (`shortcut`, `mitow.exe`),
//! de la pestaña de la terminal (`launch`) y de la migración de accesos.

use std::collections::BTreeMap;
use std::fs;

use mito_engine::Extensions;
use mito_engine::pocketools::authoring::Kind;
use mito_engine::pocketools::execution::{decoded_arguments, encoded_arguments, execute, target};

use crate::support::{Capture, Fx, Real, error_text, fx, fx_with};

fn capturing() -> (Fx, Capture) {
    let capture = Capture::default();
    let fx = fx_with(Extensions {
        jobs: Box::new(capture.clone()),
        ..Extensions::default()
    });
    (fx, capture)
}

#[test]
fn missing_selection_is_a_user_error_not_a_panic() {
    let fx = fx();
    fx.create();
    for value in [None, Some("")] {
        assert!(
            error_text(target(&fx.engine, "tools", value))
                .starts_with("Nombre de comando no válido"),
            "{value:?}"
        );
    }
}

#[test]
fn target_resolves_the_updated_copy_and_context_carries_profile_and_data() {
    let fx = fx();
    fx.create();
    fx.save("tools", "hello", Kind::Cmd, "echo test");
    fx.profile("one", &[("TEST_PROFILE", "one")]);
    let (env, workspace) = fx.engine.execution_context("one").unwrap();
    assert_eq!(env["TEST_PROFILE"], "one");
    assert_eq!(workspace, fx.root().join("workspaces").join("one"));
    assert_eq!(
        target(&fx.engine, "tools", Some("hello.cmd")).unwrap(),
        fx.root().join("pocketools").join("tools").join("hello.cmd")
    );
    // Los argumentos del acceso viajan en base64 sin posibilidad de inyección.
    let arguments: Vec<String> = ["with spaces", "&echo injected", "semi;colon", "%PATH%", ""]
        .map(str::to_owned)
        .into();
    let encoded = encoded_arguments(&arguments).unwrap();
    assert!(!encoded.contains(['&', ';', '%', ' ']));
    assert_eq!(decoded_arguments(&encoded).unwrap(), arguments);
    fx.config("");
    assert_eq!(
        error_text(target(&fx.engine, "tools", Some("hello.cmd"))),
        "Pocketool no configurada: tools"
    );
}

#[test]
fn target_rejects_unknown_files_paths_and_links() {
    let fx = fx();
    fx.create();
    assert_eq!(
        error_text(target(&fx.engine, "tools", Some("missing.cmd"))),
        "No existe missing.cmd"
    );
    for bad in ["sub/hello.cmd", "hello.txt", "..\\x.cmd"] {
        assert!(
            error_text(target(&fx.engine, "tools", Some(bad)))
                .starts_with("Nombre de comando no válido"),
            "{bad}"
        );
    }
    assert!(target(&fx.engine, "con", Some("hello.cmd")).is_err());
}

#[test]
fn argument_payload_validation() {
    use base64::Engine as _;
    let encode = |text: &str| base64::engine::general_purpose::STANDARD.encode(text);
    for value in ["!!!".to_owned(), encode("{}"), encode("[1]")] {
        assert_eq!(
            error_text(decoded_arguments(&value)),
            "Argumentos no válidos."
        );
    }
}

#[test]
fn execution_uses_profile_context_and_job_without_mutating_host_environment() {
    let (fx, capture) = capturing();
    fx.create();
    fx.save("tools", "hello", Kind::Ps1, "Write-Output test");
    fx.profile("one", &[("POCKETOOL_TEST", "one")]);
    let before: BTreeMap<_, _> = std::env::vars().collect();
    let arguments = ["two words".to_owned(), "&literal".to_owned()];
    assert_eq!(
        execute(&fx.engine, "one", "tools", "hello.ps1", &arguments).unwrap(),
        7
    );
    let commands = capture.commands.lock().unwrap();
    let [command] = commands.as_slice() else {
        panic!("se esperaba un único comando");
    };
    assert_eq!(command.cwd, fx.root().join("workspaces").join("one"));
    assert_eq!(command.env["POCKETOOL_TEST"], "one");
    assert!(command.program.to_lowercase().ends_with("powershell.exe"));
    assert!(command.args.contains(&"-File".to_owned()));
    assert!(command.args.contains(&"Bypass".to_owned()));
    assert_eq!(command.args[command.args.len() - 2..], arguments);
    assert_eq!(
        command.args[command.args.iter().position(|a| a == "-File").unwrap() + 1],
        fx.root()
            .join("pocketools")
            .join("tools")
            .join("hello.ps1")
            .display()
            .to_string()
    );
    drop(commands);
    assert_eq!(before, std::env::vars().collect::<BTreeMap<_, _>>());
}

#[test]
fn cmd_commands_run_through_cmd_with_arguments_in_variables() {
    let (fx, capture) = capturing();
    fx.create();
    fx.save("tools", "hello", Kind::Cmd, "@echo off\r\necho %1");
    fx.profile("one", &[]);
    let arguments = ["a b".to_owned(), "&echo injected".to_owned()];
    execute(&fx.engine, "one", "tools", "hello.cmd", &arguments).unwrap();
    let commands = capture.commands.lock().unwrap();
    let command = &commands[0];
    assert!(command.program.to_lowercase().ends_with("cmd.exe"));
    assert!(command.args.is_empty());
    let raw = command.raw_args.as_deref().unwrap();
    assert!(raw.contains("%MITO_COMMAND_ARG_1%") || raw.contains("MITO_COMMAND_ARG_1"));
    assert!(!raw.contains("injected"));
    assert_eq!(command.env["MITO_COMMAND_ARG_2"], "&echo injected");
    drop(commands);
    let error = execute(
        &fx.engine,
        "one",
        "tools",
        "hello.cmd",
        &["a\"b".to_owned()],
    );
    assert!(error_text(error).starts_with("INVALID_ARGUMENT"));
}

#[test]
fn execution_without_a_jobs_extension_is_reported_as_unsupported() {
    let fx = fx();
    fx.create();
    fx.save("tools", "hello", Kind::Cmd, "echo hi");
    fx.profile("one", &[]);
    assert_eq!(
        error_text(execute(&fx.engine, "one", "tools", "hello.cmd", &[])),
        "Modo de lanzamiento no soportado todavía: --owned"
    );
}

#[test]
fn execute_really_runs_cmd_and_powershell_with_the_profile_variable() {
    let fx = fx_with(Extensions {
        jobs: Box::new(Real),
        ..Extensions::default()
    });
    fx.create();
    fx.save(
        "tools",
        "hello",
        Kind::Cmd,
        "@echo off\r\n> \"%MITO_WORKSPACE%\\cmd.txt\" echo %MITO_PROFILE%:%1\r\nexit /b 3",
    );
    fx.save(
        "tools",
        "run",
        Kind::Ps1,
        "Set-Content -Path (Join-Path $env:MITO_WORKSPACE 'ps1.txt') -Value \"${env:MITO_PROFILE}:$($args[0])\"\r\nexit 4",
    );
    fx.profile("one", &[]);
    let workspace = fx.root().join("workspaces").join("one");
    assert_eq!(
        execute(&fx.engine, "one", "tools", "hello.cmd", &["x y".to_owned()]).unwrap(),
        3
    );
    assert_eq!(
        fs::read_to_string(workspace.join("cmd.txt"))
            .unwrap()
            .trim(),
        "one:\"x y\""
    );
    assert_eq!(
        execute(&fx.engine, "one", "tools", "run.ps1", &["x y".to_owned()]).unwrap(),
        4
    );
    assert_eq!(
        fs::read_to_string(workspace.join("ps1.txt"))
            .unwrap()
            .trim(),
        "one:x y"
    );
    // El lanzador generado del `.ps1` también ejecuta el script.
    assert_eq!(
        execute(&fx.engine, "one", "tools", "run.cmd", &["z".to_owned()]).unwrap(),
        4
    );
    assert_eq!(
        fs::read_to_string(workspace.join("ps1.txt"))
            .unwrap()
            .trim(),
        "one:z"
    );
}

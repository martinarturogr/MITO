//! Pestañas y líneas de comando de Pocketools (`terminal_command`, `launch` y
//! `shortcut_command` de `pocketool_execution.py`).
//!
//! La pestaña ejecuta `mito.exe pocketool-run --owned …`; el acceso de escritorio usa el
//! mismo subcomando sin `--owned` a través de `core\bin\mitow.exe` (ADR 0013). Los
//! argumentos viajan siempre como un único token base64 (`--arguments64`), de modo que
//! `;` y las comillas no se reinterpretan.

use mito_core::storage::identifier;
use mito_engine::pocketools::authoring::{Kind, command_filename};
use mito_engine::pocketools::execution::{encoded_arguments, target};
use mito_engine::{Engine, Env};

use crate::command::{application_command, spawn};
use crate::error::Result;
use crate::settings::prepare;

/// Parámetros de `pocketool-run` tras el nombre del subcomando.
fn run_arguments(
    profile: &str,
    package: &str,
    filename: &str,
    encoded: &str,
    owned: bool,
) -> Vec<String> {
    let mut child = vec!["pocketool-run".to_owned()];
    if owned {
        child.push("--owned".to_owned());
    }
    child.extend(
        [
            "--profile",
            profile,
            "--package",
            package,
            "--entry",
            filename,
            "--arguments64",
            encoded,
        ]
        .map(str::to_owned),
    );
    child
}

/// Valida el comando (nombre, profile, paquete, archivo y argumentos de `.cmd`) antes de
/// crear una pestaña o un acceso. Devuelve el profile, el paquete y los argumentos
/// codificados.
fn validated(
    engine: &Engine,
    profile: &str,
    package: &str,
    filename: &str,
    arguments: &[String],
) -> Result<(String, String, String)> {
    let profile = identifier(profile)?;
    let package = identifier(package)?;
    let (stem, extension) = match filename.rsplit_once('.') {
        Some((stem, extension)) => (stem, extension.to_ascii_lowercase()),
        None => (filename, String::new()),
    };
    match extension.as_str() {
        "cmd" => {
            command_filename(stem, Kind::Cmd)?;
        }
        "ps1" => {
            command_filename(stem, Kind::Ps1)?;
        }
        _ => {}
    }
    engine.profile(&profile)?;
    let path = target(engine, &package, Some(filename))?;
    if extension == "cmd" {
        // Solo para rechazar comillas y saltos de línea antes de crear nada.
        mito_engine::launch::batch_command(&path, arguments, &mut Env::new())?;
    }
    let encoded = encoded_arguments(arguments)?;
    Ok((profile, package, encoded))
}

/// Línea `wt` que abre una pestaña con `pocketool-run --owned` (`terminal_command`).
/// El título es `<paquete>/<archivo> (<profile>)`.
///
/// # Errors
///
/// Los de `command_filename`, `identifier`, `Engine::profile`, `target`, `batch_command`
/// («Argumentos no válidos.» incluido) y `Falta Windows Terminal portable…`.
pub fn terminal_command(
    engine: &Engine,
    profile: &str,
    package: &str,
    filename: &str,
    arguments: &[String],
) -> Result<Vec<String>> {
    let (profile, package, encoded) = validated(engine, profile, package, filename, arguments)?;
    let title = format!("{package}/{filename} ({profile})");
    let child = run_arguments(&profile, &package, filename, &encoded, true);
    application_command(engine, &profile, &title, &child)
}

/// Argv del acceso de escritorio (`shortcut_command`): `core\bin\mitow.exe pocketool-run
/// --profile … --package … --entry … --arguments64 …`, sin `--owned`.
///
/// # Errors
///
/// Los de [`terminal_command`], salvo la falta de Windows Terminal, que aquí no hace
/// falta.
pub fn shortcut_command(
    engine: &Engine,
    profile: &str,
    package: &str,
    filename: &str,
    arguments: &[String],
) -> Result<Vec<String>> {
    let (profile, package, encoded) = validated(engine, profile, package, filename, arguments)?;
    let mut argv = vec![engine.layout().mitow_exe().display().to_string()];
    argv.extend(run_arguments(&profile, &package, filename, &encoded, false));
    Ok(argv)
}

/// Abre la pestaña con `spawn` (inyectable en pruebas) tras preparar los ajustes.
///
/// # Errors
///
/// Los de [`prepare`], [`terminal_command`] y los de `spawn`.
pub fn launch_with(
    engine: &Engine,
    profile: &str,
    package: &str,
    filename: &str,
    arguments: &[String],
    spawn: &dyn Fn(&[String]) -> Result<()>,
) -> Result<()> {
    prepare(engine, None)?;
    let argv = terminal_command(engine, profile, package, filename, arguments)?;
    spawn(&argv)
}

/// Abre una pestaña de la terminal de MITO que ejecuta el comando (`launch`). No espera
/// al proceso.
///
/// # Errors
///
/// Los de [`launch_with`] y los de E/S al arrancar la terminal.
pub fn launch(
    engine: &Engine,
    profile: &str,
    package: &str,
    filename: &str,
    arguments: &[String],
) -> Result<()> {
    launch_with(engine, profile, package, filename, arguments, &|argv| {
        spawn(engine.root(), argv)
    })
}

#[cfg(test)]
mod tests;

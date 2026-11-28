//! `pocketool-run` y la terminal que migra los accesos antiguos de Pocketools.
//!
//! Sin `--owned` abre una pestaña de la terminal de MITO que vuelve a ejecutar este
//! subcomando con `--owned` y devuelve `0` (es lo que hacen los accesos de escritorio, a
//! través de `mitow.exe`). Con `--owned` ejecuta el comando en el proceso actual con el
//! entorno del profile, espera a todo su árbol y devuelve su código; la pausa la aplica
//! el despachador.

use mito_desktop::shortcuts::migrate_pocketool_links;
use mito_engine::pocketools::execution::{decoded_arguments, execute};
use mito_engine::{Engine, Terminal};
use mito_terminal::PrivateTerminal;

use crate::app::without_separator;
use crate::cli::PocketoolRun;

/// Argumentos del comando: `--arguments64` (vacío cuenta como ausente) o, si no, los
/// que siguen a `--`.
fn arguments(args: &PocketoolRun) -> anyhow::Result<Vec<String>> {
    match args
        .arguments64
        .as_deref()
        .filter(|value| !value.is_empty())
    {
        Some(encoded) => Ok(decoded_arguments(encoded)?),
        None => Ok(without_separator(&args.arguments)),
    }
}

/// Ejecuta `pocketool-run` y devuelve el código de salida.
pub fn run(engine: &Engine, args: &PocketoolRun) -> anyhow::Result<i32> {
    let arguments = arguments(args)?;
    if args.owned {
        return Ok(execute(
            engine,
            &args.profile,
            &args.package,
            &args.entry,
            &arguments,
        )?);
    }
    migrate_pocketool_links(engine);
    mito_terminal::pocketool::launch(
        engine,
        &args.profile,
        &args.package,
        &args.entry,
        &arguments,
    )?;
    Ok(0)
}

/// [`PrivateTerminal`] que, como `terminal.prepare` del original, también reapunta a
/// `mitow.exe` los accesos antiguos de Pocketools cada vez que se regenera la terminal.
/// La migración vive aquí porque `mito-terminal` no puede depender de `mito-desktop`.
#[derive(Debug, Clone, Copy, Default)]
pub struct DesktopTerminal;

impl Terminal for DesktopTerminal {
    fn prepare(&self, engine: &Engine) -> mito_engine::Result<()> {
        PrivateTerminal.prepare(engine)?;
        migrate_pocketool_links(engine);
        Ok(())
    }

    fn launch(&self, engine: &Engine, profile: &str) -> mito_engine::Result<i32> {
        PrivateTerminal.launch(engine, profile)
    }
}

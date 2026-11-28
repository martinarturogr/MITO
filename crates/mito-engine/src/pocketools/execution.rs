//! Lanzadores, argumentos y ejecución de los comandos de un paquete
//! (`pocketool_execution.py` del original).
//!
//! Contrato: `docs/spec/modules/pocketool_execution.md`. Aquí viven las piezas que no
//! dependen de la terminal ni del escritorio: el lanzador `.cmd` generado para cada `.ps1`,
//! la resolución del comando instalado ([`target`]), los argumentos en base64 y
//! [`execute`], que ejecuta el comando en el contexto de un profile con la extensión
//! [`crate::Jobs`]. La pestaña de terminal y los accesos directos pertenecen a
//! `mito-terminal` y `mito-desktop`.
//!
//! # Corrección respecto al original
//!
//! El lanzador `.cmd` generado se escribe de forma atómica, de modo que un corte no deja
//! un archivo truncado que se tomaría por un comando personalizado.

use std::fmt::Write as _;
use std::fs;
use std::io::Read as _;
use std::path::{Path, PathBuf};

use base64::Engine as _;
use base64::engine::{DecodePaddingMode, GeneralPurpose, GeneralPurposeConfig, general_purpose};
use mito_core::Message;
use mito_core::storage::{identifier, inside, write_atomic};
use serde_json::Value;

use super::authoring::{Kind, command_filename, script_path};
use super::{info, sources};
use crate::engine::Engine;
use crate::error::{Error, Result, bail, io_error};
use crate::fsutil::is_link;
use crate::launch::{LaunchCommand, batch_command};

/// Primera línea de un lanzador generado.
pub const LAUNCHER_HEADER: &str = "@rem MITO generated PowerShell launcher\n";

/// Contenido (con LF) del lanzador `.cmd` de un `.ps1` (`launcher_content`).
pub fn launcher_content(filename: &str) -> String {
    format!(
        "{LAUNCHER_HEADER}@echo off\n\"%SystemRoot%\\System32\\WindowsPowerShell\\v1.0\\powershell.exe\" -NoLogo -NoProfile -ExecutionPolicy Bypass -File \"%~dp0{filename}\" %*\nexit /b %errorlevel%\n"
    )
}

/// Bytes en disco del lanzador (CRLF).
fn launcher_bytes(filename: &str) -> Vec<u8> {
    launcher_content(filename)
        .replace('\n', "\r\n")
        .into_bytes()
}

fn has_extension(path: &Path, extension: &str) -> bool {
    path.extension()
        .is_some_and(|e| e.eq_ignore_ascii_case(extension))
}

/// ¿Es `path` un lanzador generado sin modificar? (`generated_launcher`). Se compara byte
/// a byte con `len + 1` bytes leídos: cualquier byte de más o de menos lo hace
/// personalizado.
pub fn generated_launcher(path: &Path) -> bool {
    if !has_extension(path, "cmd") || is_link(path) {
        return false;
    }
    let expected = launcher_bytes(
        &path
            .with_extension("ps1")
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default(),
    );
    let Ok(file) = fs::File::open(path) else {
        return false;
    };
    let mut content = Vec::new();
    let limit = u64::try_from(expected.len() + 1).unwrap_or(u64::MAX);
    file.take(limit).read_to_end(&mut content).is_ok() && content == expected
}

/// Prepara los comandos de un paquete antes de publicarlo (`prepare_commands`): retira los
/// lanzadores generados huérfanos y crea el de cada `.ps1` que no tiene un `.cmd`, `.bat`,
/// `.exe` ni `.com` homónimo. Un lanzador personalizado nunca se toca.
///
/// # Errors
///
/// Los de E/S al listar la carpeta, borrar o escribir.
pub fn prepare_commands(payload: &Path) -> Result<()> {
    let entries: Vec<PathBuf> = fs::read_dir(payload)
        .map_err(io_error(payload))?
        .filter_map(|entry| entry.ok().map(|e| e.path()))
        .collect();
    for path in entries.iter().filter(|p| has_extension(p, "cmd")) {
        if path.is_file() && !path.with_extension("ps1").exists() && generated_launcher(path) {
            fs::remove_file(path).map_err(io_error(path))?;
        }
    }
    for path in entries.iter().filter(|p| has_extension(p, "ps1")) {
        let stem = path
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        if command_filename(&stem, Kind::Ps1).is_err() {
            continue;
        }
        if ["cmd", "bat", "exe", "com"]
            .iter()
            .any(|extension| path.with_extension(extension).exists())
        {
            continue;
        }
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        write_atomic(&path.with_extension("cmd"), &launcher_bytes(&name))?;
    }
    Ok(())
}

/// Comando instalado `filename` del paquete `package` (`target`). Es el único punto de
/// resolución de comandos: un comando ausente nunca crea un acceso ni abre una pestaña.
/// `None` o vacío (sin selección) es un error de usuario.
///
/// # Errors
///
/// «Pocketool no configurada: {p1}», «La pocketool contiene enlaces no admitidos», los de
/// [`info`] y [`script_path`] y «No existe {p1}».
pub fn target(engine: &Engine, package: &str, filename: Option<&str>) -> Result<PathBuf> {
    let package = identifier(package)?;
    let layout = engine.layout();
    if !sources(layout)?.contains(&package) {
        return bail(Message::new("Pocketool no configurada: {p1}").arg("p1", package));
    }
    let folder = inside(&layout.pocketools(), &package)?;
    if is_link(&folder) {
        return bail(Message::new("La pocketool contiene enlaces no admitidos"));
    }
    info(&folder)?;
    let filename = filename.unwrap_or_default();
    let path = script_path(&folder, filename)?;
    if !path.is_file() {
        return bail(Message::new("No existe {p1}").arg("p1", filename));
    }
    Ok(path)
}

fn invalid_arguments() -> Error {
    Error::domain(Message::new("Argumentos no válidos."))
}

/// Cadena JSON de `text` con todo lo no ASCII escapado como `\uXXXX` (`ensure_ascii`).
fn ascii_json(text: &str) -> String {
    let encoded = Value::String(text.to_owned()).to_string();
    let mut out = String::with_capacity(encoded.len());
    for c in encoded.chars() {
        if c.is_ascii() {
            out.push(c);
        } else {
            let mut units = [0_u16; 2];
            for unit in c.encode_utf16(&mut units) {
                let _ = write!(out, "\\u{unit:04x}");
            }
        }
    }
    out
}

/// Codifica los argumentos como base64 de un JSON ASCII (`encoded_arguments`). Viajan así
/// en la línea de comandos para que `;` y comillas no se reinterpreten.
///
/// # Errors
///
/// «Argumentos no válidos.» si algún argumento contiene `\0`.
pub fn encoded_arguments(arguments: &[String]) -> Result<String> {
    if arguments.iter().any(|a| a.contains('\0')) {
        return Err(invalid_arguments());
    }
    let items: Vec<String> = arguments.iter().map(|a| ascii_json(a)).collect();
    let json = format!("[{}]", items.join(", "));
    Ok(general_purpose::STANDARD.encode(json))
}

/// Decodifica los argumentos de [`encoded_arguments`] (`decoded_arguments`).
///
/// # Errors
///
/// «Argumentos no válidos.» si no es base64 canónico, no es JSON, no es una lista de
/// cadenas o alguna contiene `\0`.
pub fn decoded_arguments(value: &str) -> Result<Vec<String>> {
    const ENGINE: GeneralPurpose = GeneralPurpose::new(
        &base64::alphabet::STANDARD,
        GeneralPurposeConfig::new()
            .with_decode_allow_trailing_bits(true)
            .with_decode_padding_mode(DecodePaddingMode::RequireCanonical),
    );
    let bytes = ENGINE.decode(value).map_err(|_| invalid_arguments())?;
    let parsed: Value = serde_json::from_slice(&bytes).map_err(|_| invalid_arguments())?;
    let Value::Array(items) = parsed else {
        return Err(invalid_arguments());
    };
    let arguments: Option<Vec<String>> = items
        .into_iter()
        .map(|item| match item {
            Value::String(text) if !text.contains('\0') => Some(text),
            _ => None,
        })
        .collect();
    arguments.ok_or_else(invalid_arguments)
}

fn system_root() -> String {
    std::env::var("SystemRoot").unwrap_or_else(|_| "C:/Windows".to_owned())
}

/// Comando de `cmd.exe` o de PowerShell que ejecuta `path` con los argumentos y el entorno
/// del profile. Con `.cmd` los datos viajan en variables (`batch_command`).
fn command_for(
    path: &Path,
    arguments: &[String],
    mut env: crate::environment::Env,
    cwd: PathBuf,
) -> Result<LaunchCommand> {
    if has_extension(path, "cmd") {
        let raw = batch_command(path, arguments, &mut env)?;
        return Ok(LaunchCommand {
            program: format!(r"{}\System32\cmd.exe", system_root()),
            args: Vec::new(),
            raw_args: Some(raw),
            cwd,
            env,
        });
    }
    let powershell =
        Path::new(&system_root()).join("System32/WindowsPowerShell/v1.0/powershell.exe");
    let mut args: Vec<String> = [
        "-NoLogo",
        "-NoProfile",
        "-ExecutionPolicy",
        "Bypass",
        "-File",
    ]
    .map(str::to_owned)
    .into();
    args.push(path.display().to_string());
    args.extend(arguments.iter().cloned());
    Ok(LaunchCommand {
        program: powershell.display().to_string(),
        args,
        raw_args: None,
        cwd,
        env,
    })
}

/// Ejecuta `filename` de `package` con el entorno de `profile`, dentro de un Job que
/// espera a todo su árbol, y devuelve el código de salida (`execute`). El entorno del
/// proceso de MITO no cambia.
///
/// # Errors
///
/// Los de [`target`], del entorno del profile, de `batch_command` y de la extensión
/// [`crate::Jobs`] (por defecto «Modo de lanzamiento no soportado todavía: --owned»).
pub fn execute(
    engine: &Engine,
    profile: &str,
    package: &str,
    filename: &str,
    arguments: &[String],
) -> Result<i32> {
    let path = target(engine, package, Some(filename))?;
    let (env, workspace) = engine.execution_context(profile)?;
    let command = command_for(&path, arguments, env, workspace)?;
    engine.extensions().jobs.owned(&command)
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn el_lanzador_generado_es_el_del_original() {
        let content = launcher_content("hello.ps1");
        assert_eq!(
            content,
            "@rem MITO generated PowerShell launcher\n@echo off\n\"%SystemRoot%\\System32\\WindowsPowerShell\\v1.0\\powershell.exe\" -NoLogo -NoProfile -ExecutionPolicy Bypass -File \"%~dp0hello.ps1\" %*\nexit /b %errorlevel%\n"
        );
        assert_eq!(launcher_bytes("hello.ps1").len(), 206);
    }

    #[test]
    fn solo_el_lanzador_exacto_se_reconoce() {
        let folder = tempfile::tempdir().unwrap();
        let launcher = folder.path().join("hello.cmd");
        fs::write(&launcher, launcher_bytes("hello.ps1")).unwrap();
        assert!(generated_launcher(&launcher));
        fs::write(&launcher, launcher_content("hello.ps1")).unwrap();
        assert!(!generated_launcher(&launcher), "LF en lugar de CRLF");
        let mut longer = launcher_bytes("hello.ps1");
        longer.push(b'\n');
        fs::write(&launcher, longer).unwrap();
        assert!(!generated_launcher(&launcher), "un byte de más");
        let mut shorter = launcher_bytes("hello.ps1");
        shorter.pop();
        fs::write(&launcher, shorter).unwrap();
        assert!(!generated_launcher(&launcher), "un byte de menos");
        assert!(!generated_launcher(&folder.path().join("missing.cmd")));
        let other = folder.path().join("hello.bat");
        fs::write(&other, launcher_bytes("hello.ps1")).unwrap();
        assert!(!generated_launcher(&other));
    }

    #[test]
    fn prepare_commands_crea_y_retira_solo_lanzadores_generados() {
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path();
        fs::write(root.join("one.ps1"), "Write-Host one").unwrap();
        fs::write(root.join("custom.ps1"), "Write-Host custom").unwrap();
        fs::write(root.join("custom.cmd"), "echo mine").unwrap();
        fs::write(root.join("a&b.ps1"), "x").unwrap();
        fs::write(root.join("orphan.cmd"), launcher_bytes("orphan.ps1")).unwrap();
        fs::write(root.join("edited.cmd"), "echo edited").unwrap();
        prepare_commands(root).unwrap();
        assert!(generated_launcher(&root.join("one.cmd")));
        assert_eq!(fs::read(root.join("custom.cmd")).unwrap(), b"echo mine");
        assert!(!root.join("a&b.cmd").exists());
        assert!(!root.join("orphan.cmd").exists());
        assert!(root.join("edited.cmd").exists());
        // Idempotente.
        prepare_commands(root).unwrap();
        assert!(generated_launcher(&root.join("one.cmd")));
    }

    #[test]
    fn los_argumentos_viajan_en_base64_de_json_ascii() {
        let arguments: Vec<String> = [
            "with spaces",
            "&echo injected",
            "semi;colon",
            "%PATH%",
            "",
            "áé😀",
        ]
        .map(str::to_owned)
        .into();
        let encoded = encoded_arguments(&arguments).unwrap();
        assert!(encoded.is_ascii());
        let json = String::from_utf8(general_purpose::STANDARD.decode(&encoded).unwrap()).unwrap();
        assert!(json.is_ascii());
        assert_eq!(
            json,
            r#"["with spaces", "&echo injected", "semi;colon", "%PATH%", "", "\u00e1\u00e9\ud83d\ude00"]"#
        );
        assert_eq!(decoded_arguments(&encoded).unwrap(), arguments);
        assert_eq!(encoded_arguments(&[]).unwrap(), "W10=");
    }

    #[test]
    fn los_argumentos_no_validos_se_rechazan() {
        let b64 = |text: &str| general_purpose::STANDARD.encode(text);
        for value in [
            "!!!".to_owned(),
            b64("{}"),
            b64("[1]"),
            b64(r#"["a\u0000b"]"#),
            b64("no json"),
            "W10".to_owned(),
        ] {
            assert_eq!(
                decoded_arguments(&value).unwrap_err().to_string(),
                "Argumentos no válidos.",
                "{value}"
            );
        }
        assert_eq!(
            encoded_arguments(&["a\0b".to_owned()])
                .unwrap_err()
                .to_string(),
            "Argumentos no válidos."
        );
    }

    proptest! {
        #[test]
        fn los_argumentos_dan_la_vuelta(items in proptest::collection::vec("[^\u{0}]{0,12}", 0..6)) {
            let encoded = encoded_arguments(&items).unwrap();
            prop_assert!(encoded.is_ascii());
            prop_assert_eq!(decoded_arguments(&encoded).unwrap(), items);
        }
    }
}

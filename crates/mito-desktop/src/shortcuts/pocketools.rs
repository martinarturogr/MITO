//! Accesos de escritorio de los comandos de Pocketools (`shortcut` y `migrate_shortcuts`
//! de `pocketool_execution.py`).
//!
//! El destino es `core\bin\mitow.exe pocketool-run …` (sin `--owned`, ADR 0013) y el
//! registro de cada acceso vive en `core/state/pocketool-shortcuts/<tag>.json` con
//! `"launcher": "mitow"`. Las correcciones al original son las del contrato: un registro
//! corrupto cuenta como vacío (F2), la ruta registrada se compara sin distinguir
//! mayúsculas (F5) y la migración aísla cada registro (F1).

use std::path::{Path, PathBuf};

use mito_core::diagnostics::{self, LogLevel};
use mito_core::storage::{identifier, read_json, write_atomic, write_json};
use mito_engine::{Engine, Result};
use mito_terminal::list2cmdline;
use mito_terminal::pocketool::{shortcut_command, terminal_command};
use mito_win::shell::{Link, read_link};
use serde_json::{Value, json};

use super::{Desktop, domain};
use super::{application_icon, badge_color, badge_text, free_path, tag, write_desktop_link};

/// Icono de Pocketools incluido en el binario: se escribe en `core/assets/branding` si la
/// instancia no lo tiene.
const POCKETOOLS_ICON: &[u8] = include_bytes!("../../../../assets/branding/pocketools.ico");

/// Valor de `launcher` de los registros que apuntan a `mitow.exe`.
const LAUNCHER: &str = "mitow";

/// `core/assets/branding/pocketools.ico`, creado si falta.
fn pocketools_icon(engine: &Engine) -> Result<PathBuf> {
    let icon = engine
        .layout()
        .core()
        .join("assets")
        .join("branding")
        .join("pocketools.ico");
    if !icon.is_file() {
        write_atomic(&icon, POCKETOOLS_ICON)?;
    }
    Ok(icon)
}

/// Ruta registrada del acceso. Un registro ilegible o sin ruta cuenta como vacío.
fn previous_path(registry: &Path) -> Option<String> {
    let old: Value = read_json(registry).ok()?;
    old.get("path").and_then(Value::as_str).map(str::to_owned)
}

/// Crea o actualiza el acceso de escritorio de un comando de Pocketools en un profile
/// (`shortcut`) y devuelve la ruta del `.lnk`.
///
/// Nombre `<profile> - <paquete>-<archivo sin extensión>.lnk` (con `(2)`, … si el nombre
/// es de otro acceso), icono de Pocketools con insignia y destino
/// `core\bin\mitow.exe pocketool-run --profile … --package … --entry … --arguments64 …`.
/// Antes migra los accesos antiguos de la terminal, como `prepare` del original.
///
/// # Errors
///
/// Los de `shortcut_command` (comando, profile, paquete y argumentos), de la insignia, del
/// icono, del escritorio y de E/S.
#[allow(clippy::too_many_arguments, reason = "reproduce la firma del original")]
pub fn pocketool_link(
    engine: &Engine,
    desktop: Desktop<'_>,
    profile: &str,
    package: &str,
    filename: &str,
    badge: Option<&str>,
    color: Option<&str>,
    arguments: &[String],
) -> Result<PathBuf> {
    let profile = identifier(profile)?;
    let package = identifier(package)?;
    migrate_pocketool_links(engine);
    let argv = shortcut_command(engine, &profile, &package, filename, arguments)?;
    let badge = badge_text(engine, badge)?;
    let color = badge_color(engine, color)?;
    let tag = tag(&format!("{profile}/{package}/{filename}"));
    let source = pocketools_icon(engine)?;
    let icon = application_icon(
        engine,
        &format!("pocketool-{tag}"),
        &badge,
        Some(&source),
        &color,
    )?;
    let folder = desktop()?;
    std::fs::create_dir_all(&folder).map_err(|error| mito_engine::Error::io(&folder, error))?;
    let registry = engine
        .layout()
        .state()
        .join("pocketool-shortcuts")
        .join(format!("{tag}.json"));
    let previous = previous_path(&registry);
    let stem = format!(
        "{profile} - {package}-{}",
        Path::new(filename)
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default()
    );
    let path = free_path(&folder, &stem, previous.as_deref());
    let link = Link {
        target: engine.layout().mitow_exe(),
        arguments: list2cmdline(&argv[1..]),
        working_directory: Some(engine.root().to_path_buf()),
        icon: Some((icon, 0)),
    };
    write_desktop_link(&path, &link)?;
    write_json(
        &registry,
        &json!({
            "path": path.display().to_string(),
            "profile": profile,
            "package": package,
            "command": filename,
            "badge": badge,
            "color": color,
            "arguments": arguments,
            "launcher": LAUNCHER,
        }),
    )?;
    Ok(path)
}

/// Texto de un campo obligatorio del registro.
fn field<'a>(data: &'a Value, key: &str) -> Result<&'a str> {
    data.get(key)
        .and_then(Value::as_str)
        .ok_or_else(|| domain(mito_core::Message::new("Acceso registrado no válido")))
}

/// Reapunta un acceso antiguo (destino en la terminal de MITO) a `mitow.exe`. Devuelve
/// `false` si el `.lnk` ya no coincide con el que creó MITO: no se toca.
fn migrate_one(engine: &Engine, data: &Value) -> Result<bool> {
    let path = PathBuf::from(field(data, "path")?);
    let is_link = path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("lnk"));
    let symlink = std::fs::symlink_metadata(&path).is_ok_and(|m| m.file_type().is_symlink());
    if !path.is_file() || !is_link || symlink {
        return Ok(false);
    }
    let arguments: Vec<String> = match data.get("arguments") {
        None => Vec::new(),
        Some(Value::Array(items)) => items
            .iter()
            .map(|item| item.as_str().map(str::to_owned))
            .collect::<Option<_>>()
            .ok_or_else(|| domain(mito_core::Message::new("Acceso registrado no válido")))?,
        Some(_) => {
            return Err(domain(mito_core::Message::new(
                "Acceso registrado no válido",
            )));
        }
    };
    let values = (
        field(data, "profile")?,
        field(data, "package")?,
        field(data, "command")?,
    );
    let old = terminal_command(engine, values.0, values.1, values.2, &arguments)?;
    let new = shortcut_command(engine, values.0, values.1, values.2, &arguments)?;
    let layout = engine.layout();
    let targets = [layout.windows_terminal_exe(), layout.branded_terminal_exe()];
    let link = read_link(&path).map_err(|error| mito_engine::Error::io(&path, error))?;
    let target = link.target.display().to_string().to_lowercase();
    let known = targets
        .iter()
        .any(|candidate| candidate.display().to_string().to_lowercase() == target);
    if !known || link.arguments != list2cmdline(&old[1..]) {
        return Ok(false);
    }
    let migrated = Link {
        target: layout.mitow_exe(),
        arguments: list2cmdline(&new[1..]),
        ..link
    };
    write_desktop_link(&path, &migrated)?;
    Ok(true)
}

/// Reapunta una vez a `mitow.exe` los accesos antiguos de Pocketools que abrían la
/// terminal de MITO (`WindowsTerminal.exe` o `YitoTerminal.exe`), conservando icono,
/// carpeta de trabajo y el resto del registro, que pasa a `"launcher": "mitow"`. Devuelve
/// cuántos accesos migró.
///
/// Cada registro se aísla: cualquier error se anota en el log y se sigue con el
/// siguiente. Los registros `"mitow"` y `"pythonw"` no se tocan (los segundos son de la
/// instalación Python previa, tarea de F11), y un `.lnk` que ya no coincide con el
/// creado por MITO se deja intacto.
pub fn migrate_pocketool_links(engine: &Engine) -> usize {
    // Sin Windows Terminal portable no hay terminal que reapuntar (igual que `prepare`).
    if !engine.layout().windows_terminal_exe().is_file() {
        return 0;
    }
    let folder = engine.layout().state().join("pocketool-shortcuts");
    let Ok(entries) = std::fs::read_dir(&folder) else {
        return 0;
    };
    let mut registries: Vec<PathBuf> = entries
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|e| e == "json") && path.is_file())
        .collect();
    registries.sort();
    let mut migrated = 0;
    for registry in registries {
        let outcome = (|| -> Result<bool> {
            let data: Value = read_json(&registry)?;
            if !data.is_object() {
                return Err(domain(mito_core::Message::new(
                    "Acceso registrado no válido",
                )));
            }
            if matches!(
                data.get("launcher").and_then(Value::as_str),
                Some(LAUNCHER | "pythonw")
            ) {
                return Ok(false);
            }
            if !migrate_one(engine, &data)? {
                return Ok(false);
            }
            let mut updated = data;
            if let Value::Object(map) = &mut updated {
                map.insert("launcher".to_owned(), Value::String(LAUNCHER.to_owned()));
            }
            write_json(&registry, &updated)?;
            Ok(true)
        })();
        match outcome {
            Ok(true) => migrated += 1,
            Ok(false) => {}
            Err(error) => {
                diagnostics::write(
                    engine.layout(),
                    LogLevel::Warning,
                    "pocketools.shortcuts",
                    &format!(
                        "Could not migrate Pocketool shortcut {}: {error}",
                        registry.display()
                    ),
                    &[],
                );
            }
        }
    }
    migrated
}

#[cfg(test)]
mod tests;

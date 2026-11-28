//! Autoría de paquetes en la carpeta de trabajo del usuario
//! (`pocketool_authoring.py` del original).
//!
//! Contrato: `docs/spec/modules/pocketool_authoring.md`. Crear o adoptar un paquete
//! ([`register`], [`create_package`]), clonar un remoto para editarlo con su historial
//! ([`edit_local_copy`]), leer y guardar scripts `.cmd`/`.ps1` con control optimista de
//! conflictos ([`read_script`], [`save_script`]) y publicar la copia en
//! `pocketools/<nombre>` cuando el origen es externo. Guardar nunca ejecuta un comando.
//!
//! # Orden de locks
//!
//! `pocketool-author.lock` va antes que `mutation.lock` (`Configuration::save` y
//! [`edit_local_copy`] lo toman con el de autoría ya adquirido). Nunca al revés.
//!
//! # Correcciones respecto al original
//!
//! - Leer un script que no existe dice «No existe {p1}», no el límite de 1 MiB.
//! - Si no se puede borrar el archivo anterior al renombrar o cambiar el tipo, se informa
//!   en [`SaveResult::cleanup_error`].

use std::fs;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process::Command;

use mito_core::Message;
use mito_core::config::Configuration;
use mito_core::config::validate_url;
use mito_core::storage::{identifier, inside, resolve_lenient, write_json};
use serde_json::json;
use sha2::{Digest as _, Sha256};

use super::execution::generated_launcher;
use super::git::{clone, hex, initialize, repository};
use super::{info, is_url, same_path, source_path, sources, update, validate_local_tree, within};
use crate::LogLine;
use crate::engine::Engine;
use crate::error::{Error, Result, bail, io_error};
use crate::fsutil::{is_link, rename_retry};

/// Tamaño máximo de un script del editor (1 MiB).
pub const MAX_SCRIPT: usize = 1024 * 1024;

/// Tipo de comando de un paquete.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// Script de CMD (`.cmd`).
    Cmd,
    /// Script de PowerShell (`.ps1`).
    Ps1,
}

impl Kind {
    /// Extensión sin punto.
    pub fn extension(self) -> &'static str {
        match self {
            Self::Cmd => "cmd",
            Self::Ps1 => "ps1",
        }
    }

    /// Tipo de la extensión `cmd` o `ps1`.
    ///
    /// # Errors
    ///
    /// «Usa un nombre sin extensión: letras, números, guion o guion bajo.» si no lo es.
    pub fn parse(value: &str) -> Result<Self> {
        match value {
            "cmd" => Ok(Self::Cmd),
            "ps1" => Ok(Self::Ps1),
            _ => Err(invalid_name()),
        }
    }
}

/// Cómo se crea o adopta una carpeta en [`register`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// Carpeta existente.
    Existing,
    /// Carpeta nueva (no debe existir).
    New,
    /// Carpeta nueva con repositorio Git.
    Git,
    /// Clonar un remoto en la carpeta (no debe existir).
    Clone,
    /// Carpeta existente a la que se le crea un repositorio si no lo tiene.
    Init,
}

impl Mode {
    /// Modo de su nombre original (`existing`, `new`, `git`, `clone`, `init`).
    ///
    /// # Errors
    ///
    /// «Modo de creación no válido.»
    pub fn parse(value: &str) -> Result<Self> {
        match value {
            "existing" => Ok(Self::Existing),
            "new" => Ok(Self::New),
            "git" => Ok(Self::Git),
            "clone" => Ok(Self::Clone),
            "init" => Ok(Self::Init),
            _ => bail(Message::new("Modo de creación no válido.")),
        }
    }
}

fn invalid_name() -> Error {
    Error::domain(Message::new(
        "Usa un nombre sin extensión: letras, números, guion o guion bajo.",
    ))
}

fn outside_mito() -> Error {
    Error::domain(Message::new(
        "Elige una carpeta de trabajo, fuera de las copias y archivos internos de MITO.",
    ))
}

fn folder_mismatch() -> Error {
    Error::domain(Message::new(
        "La carpeta local debe coincidir con el nombre del paquete.",
    ))
}

fn config_changed() -> Error {
    Error::domain(Message::new(
        "La configuración cambió fuera del diálogo. Ciérralo y vuelve a abrirlo.",
    ))
}

fn links_error() -> Error {
    Error::domain(Message::new("La pocketool contiene enlaces no admitidos"))
}

/// Plantilla de referencia de un script (`script_template`): solo documenta el entorno
/// gestionado, nunca variables del usuario. `translate` traduce los dos textos fijos.
///
/// # Errors
///
/// Los de [`Engine::context_variables`] si se indica `profile`.
pub fn script_template(
    engine: &Engine,
    kind: Kind,
    profile: Option<&str>,
    translate: &dyn Fn(&Message) -> String,
) -> Result<String> {
    let root = engine.root();
    let values: Vec<(String, String)> = match profile {
        None => vec![
            ("MITO_PROFILE".to_owned(), "<profile>".to_owned()),
            ("MITO_ROOT".to_owned(), root.display().to_string()),
            (
                "MITO_WORKSPACE".to_owned(),
                root.join("workspaces")
                    .join("<workspace>")
                    .display()
                    .to_string(),
            ),
            ("HOME".to_owned(), root.join("home").display().to_string()),
        ],
        Some(profile) => {
            let env = engine.context_variables(profile)?;
            [
                "MITO_PROFILE",
                "MITO_ROOT",
                "MITO_WORKSPACE",
                "HOME",
                "USERPROFILE",
                "APPDATA",
                "LOCALAPPDATA",
                "TEMP",
                "TMP",
                "HOMEDRIVE",
                "HOMEPATH",
            ]
            .into_iter()
            .filter_map(|key| Some((key.to_owned(), env.get(key)?.clone())))
            .collect()
        }
    };
    let (prefix, header) = match kind {
        Kind::Cmd => ("::", "@echo off\nchcp 65001 >nul\n\n"),
        Kind::Ps1 => ("# ", "# PowerShell\n\n"),
    };
    let mut lines = vec![translate(&Message::new(
        "Valores de referencia; las variables se calculan con el profile al ejecutar.",
    ))];
    lines.extend(values.iter().map(|(key, value)| format!("{key}={value}")));
    lines.push(translate(&Message::new(
        "Usa %MITO_WORKSPACE% en CMD o $env:MITO_WORKSPACE en PowerShell.",
    )));
    let body: Vec<String> = lines.iter().map(|line| format!("{prefix}{line}")).collect();
    Ok(format!("{header}{}\n\n", body.join("\n")))
}

/// Nombre de archivo de un comando (`command_filename`).
///
/// # Errors
///
/// «Usa un nombre sin extensión: letras, números, guion o guion bajo.» y los de
/// `identifier` (nombres reservados de Windows).
pub fn command_filename(name: &str, kind: Kind) -> Result<String> {
    let mut chars = name.chars();
    let valid = (1..=80).contains(&name.len())
        && chars.next().is_some_and(|c| c.is_ascii_alphanumeric())
        && chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-'));
    if !valid {
        return Err(invalid_name());
    }
    identifier(name)?;
    Ok(format!("{name}.{}", kind.extension()))
}

/// Valida una carpeta elegida por el usuario antes de usarla como paquete y la devuelve
/// resuelta (`checked_folder`).
///
/// # Errors
///
/// «Selecciona una carpeta con ruta absoluta.», «La pocketool contiene enlaces no
/// admitidos», «Elige una carpeta de trabajo, fuera de las copias y archivos internos de
/// MITO.» y «La carpeta local debe coincidir con el nombre del paquete.».
pub fn checked_folder(engine: &Engine, value: &Path) -> Result<PathBuf> {
    if !value.is_absolute() {
        return bail(Message::new("Selecciona una carpeta con ruta absoluta."));
    }
    if value.ancestors().any(is_link) {
        return Err(links_error());
    }
    let folder = resolve_lenient(value);
    if folder
        .components()
        .any(|part| part.as_os_str().to_string_lossy().to_lowercase() == ".git")
    {
        return Err(outside_mito());
    }
    let root = resolve_lenient(engine.root());
    let pocketools = root.join("pocketools");
    if within(&folder, &pocketools) {
        if !folder.parent().is_some_and(|p| same_path(p, &pocketools)) {
            return Err(folder_mismatch());
        }
        identifier(&folder.file_name().unwrap_or_default().to_string_lossy())?;
    }
    if within(&root, &folder)
        || ["core", "profiles", "logs", "update", ".git"]
            .iter()
            .any(|name| within(&folder, &root.join(name)))
    {
        return Err(outside_mito());
    }
    Ok(folder)
}

/// Carpeta de trabajo local del paquete `name` (`source_folder`).
///
/// # Errors
///
/// «Este paquete necesita una carpeta de trabajo local para editarlo.», «La carpeta local
/// debe coincidir con el nombre del paquete.» y los de [`checked_folder`] e [`info`].
pub fn source_folder(engine: &Engine, name: &str) -> Result<PathBuf> {
    let name = identifier(name)?;
    let layout = engine.layout();
    let configured = sources(layout)?;
    let source = configured.get(&name).unwrap_or_default();
    if source.is_empty() || is_url(source) {
        return bail(Message::new(
            "Este paquete necesita una carpeta de trabajo local para editarlo.",
        ));
    }
    let folder = checked_folder(engine, &source_path(layout, source)?)?;
    if within(&folder, &layout.pocketools())
        && folder
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .to_lowercase()
            != name
    {
        return Err(folder_mismatch());
    }
    info(&folder)?;
    Ok(folder)
}

/// ¿Tiene `.git` la carpeta? (`is_repository`).
pub fn is_repository(folder: &Path) -> bool {
    folder.join(".git").exists()
}

/// Comandos propios del paquete: archivos `.cmd` y `.ps1` de primer nivel que no son un
/// lanzador generado, ordenados sin distinguir mayúsculas (`commands`). Los archivos de
/// soporte no aparecen.
pub fn commands(folder: &Path) -> Vec<String> {
    let Ok(entries) = fs::read_dir(folder) else {
        return Vec::new();
    };
    let mut names: Vec<String> = entries
        .filter_map(|entry| entry.ok().map(|e| e.path()))
        .filter(|path| {
            path.extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("cmd") || e.eq_ignore_ascii_case("ps1"))
                && path.is_file()
                && !is_link(path)
                && !generated_launcher(path)
        })
        .map(|path| {
            path.file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned()
        })
        .collect();
    names.sort_by_key(|name| name.to_lowercase());
    names
}

/// Ruta de un comando dentro de `folder`, sin comprobar que exista (`script_path`).
///
/// # Errors
///
/// «Nombre de comando no válido: {p1}», «La pocketool contiene enlaces no admitidos» y los
/// de `inside`.
pub fn script_path(folder: &Path, filename: &str) -> Result<PathBuf> {
    let candidate = Path::new(filename);
    let simple = !filename.is_empty()
        && !filename.contains(['/', '\\', ':'])
        && candidate.file_name().is_some_and(|n| n == filename);
    let typed = candidate
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("cmd") || e.eq_ignore_ascii_case("ps1"));
    if !simple || !typed {
        return bail(Message::new("Nombre de comando no válido: {p1}").arg("p1", filename));
    }
    let path = inside(folder, filename)?;
    if is_link(&path) {
        return Err(links_error());
    }
    Ok(path)
}

/// SHA-256 de los bytes del archivo, o `None` si no existe (`revision`).
///
/// # Errors
///
/// El error de E/S de leerlo.
pub fn revision(path: &Path) -> Result<Option<String>> {
    if !path.exists() {
        return Ok(None);
    }
    let bytes = fs::read(path).map_err(io_error(path))?;
    Ok(Some(hex(&Sha256::digest(bytes))))
}

/// Lee un script del paquete: el texto con `\n` y su revisión, el SHA-256 de los bytes en
/// disco, BOM incluido (`read_script`).
///
/// # Errors
///
/// «No existe {p1}», «El editor admite scripts de hasta 1 MiB.», «El editor requiere
/// UTF-8. Convierte el archivo o edítalo desde su carpeta.» y los de [`source_folder`] y
/// [`script_path`].
pub fn read_script(engine: &Engine, name: &str, filename: &str) -> Result<(String, String)> {
    let path = script_path(&source_folder(engine, name)?, filename)?;
    if !path.exists() {
        return bail(Message::new("No existe {p1}").arg("p1", filename));
    }
    let metadata = fs::metadata(&path).map_err(io_error(&path))?;
    if !metadata.is_file() || metadata.len() > MAX_SCRIPT as u64 {
        return bail(Message::new("El editor admite scripts de hasta 1 MiB."));
    }
    let data = fs::read(&path).map_err(io_error(&path))?;
    let content = data.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(&data);
    let Ok(text) = std::str::from_utf8(content) else {
        return bail(Message::new(
            "El editor requiere UTF-8. Convierte el archivo o edítalo desde su carpeta.",
        ));
    };
    Ok((
        text.replace("\r\n", "\n").replace('\r', "\n"),
        hex(&Sha256::digest(&data)),
    ))
}

/// Escribe `data` en `path` con un temporal `.mito-*.tmp` en la misma carpeta, `fsync` y
/// reemplazo atómico (`atomic_bytes`).
///
/// # Errors
///
/// Los de E/S.
pub fn atomic_bytes(path: &Path, data: &[u8]) -> Result<()> {
    let parent = path.parent().unwrap_or_else(|| Path::new("."));
    let mut temporary = tempfile::Builder::new()
        .prefix(".mito-")
        .suffix(".tmp")
        .tempfile_in(parent)
        .map_err(io_error(parent))?;
    temporary
        .write_all(data)
        .and_then(|()| temporary.as_file().sync_all())
        .map_err(io_error(path))?;
    temporary
        .persist(path)
        .map_err(|e| Error::io(path, e.error))?;
    Ok(())
}

/// Crea o adopta un origen, lo configura y lo publica (`register`). Devuelve el nombre
/// normalizado. El contenido existente se conserva.
///
/// # Errors
///
/// «Pocketool repetida: {p1}», «La configuración cambió fuera del diálogo. Ciérralo y
/// vuelve a abrirlo.», «Esta carpeta ya pertenece al paquete {p1}.», «Introduce una
/// descripción para el paquete.», «La carpeta ya existe. Elige usar una carpeta
/// existente.», «Selecciona una carpeta existente», «La URL no coincide con origin.
/// Cambia el remoto desde Git.» y los de [`checked_folder`], Git, [`info`], la
/// configuración y [`update`].
pub fn register(
    engine: &Engine,
    name: &str,
    folder: &Path,
    description: &str,
    mode: Mode,
    url: &str,
    replace_source: Option<&str>,
) -> Result<String> {
    let name = identifier(name)?;
    let folder = checked_folder(engine, folder)?;
    let layout = engine.layout();
    let live = folder
        .parent()
        .is_some_and(|parent| same_path(parent, &layout.pocketools()));
    if live
        && folder
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .to_lowercase()
            != name
    {
        return Err(folder_mismatch());
    }
    let mut config = Configuration::global(layout)?;
    let configured = sources(layout)?;
    if configured
        .get(&name)
        .is_some_and(|existing| Some(existing) != replace_source)
    {
        return bail(Message::new("Pocketool repetida: {p1}").arg("p1", &name));
    }
    if replace_source.is_some_and(|replace| configured.get(&name) != Some(replace)) {
        return Err(config_changed());
    }
    // Una carpeta nunca es dos paquetes (sin distinguir mayúsculas, como Windows).
    for (key, value) in configured.iter() {
        if key != name
            && !is_url(value)
            && same_path(&resolve_lenient(&source_path(layout, value)?), &folder)
        {
            return bail(Message::new("Esta carpeta ya pertenece al paquete {p1}.").arg("p1", key));
        }
    }
    let marker = folder.join("pocketool.json");
    if !marker.exists() && description.trim().is_empty() && mode != Mode::Clone {
        return bail(Message::new("Introduce una descripción para el paquete."));
    }
    let local_source = if live {
        format!("pocketools/{name}")
    } else {
        folder.display().to_string()
    };
    {
        let _lock = engine.lock("pocketool-author.lock")?;
        match mode {
            Mode::Clone => clone(engine, url, &folder)?,
            Mode::New | Mode::Git => {
                if folder.exists() {
                    return bail(Message::new(
                        "La carpeta ya existe. Elige usar una carpeta existente.",
                    ));
                }
                fs::create_dir_all(&folder).map_err(io_error(&folder))?;
                if mode == Mode::Git {
                    initialize(engine, &folder, url)?;
                }
            }
            Mode::Existing | Mode::Init => {
                if !folder.is_dir() {
                    return bail(Message::new("Selecciona una carpeta existente"));
                }
            }
        }
        if mode == Mode::Init && !is_repository(&folder) {
            initialize(engine, &folder, url)?;
        }
        if is_repository(&folder) {
            let git = repository(engine, &folder)?;
            if !url.is_empty() && mode != Mode::Clone {
                validate_url(url)?;
                let remotes = git.text(&["remote"])?;
                if remotes.lines().any(|remote| remote == "origin") {
                    if git.text(&["remote", "get-url", "origin"])? != url {
                        return bail(Message::new(
                            "La URL no coincide con origin. Cambia el remoto desde Git.",
                        ));
                    }
                } else {
                    git.run(&["remote", "add", "origin", url], false)?;
                }
            }
        }
        if marker.exists() {
            // Valida y conserva el archivo con sus campos extra.
            info(&folder)?;
        } else {
            if description.trim().is_empty() {
                return bail(Message::new("Introduce una descripción para el paquete."));
            }
            write_json(&marker, &json!({"info": description.trim()}))?;
        }
        // `Configuration::save` comprueba cambios externos y toma su propio lock.
        let mut values: Vec<(String, String)> = Vec::new();
        for (key, value) in config.values().iter() {
            if let Some(rest) = key.strip_prefix("pocketool.")
                && identifier(rest)? == name
            {
                continue;
            }
            values.push((key.to_owned(), value.to_owned()));
        }
        values.push((format!("pocketool.{name}"), local_source.clone()));
        config.save(values)?;
    }
    update(engine, &name, &|_: LogLine| {}, Some(&local_source))?;
    Ok(name)
}

/// Crea un paquete en `pocketools/<nombre>` (`create_package`). Reutiliza una carpeta
/// vacía; con `git` crea el repositorio y, si hay `url`, el remoto `origin`.
///
/// # Errors
///
/// «Pocketool repetida: {p1}», «La carpeta ya contiene archivos. Usa Comandos si el
/// paquete está registrado o elige otro nombre.» y los de [`register`].
pub fn create_package(
    engine: &Engine,
    name: &str,
    description: &str,
    git: bool,
    url: &str,
) -> Result<String> {
    let name = identifier(name)?;
    let layout = engine.layout();
    let folder = inside(&layout.pocketools(), &name)?;
    if sources(layout)?.contains(&name) {
        return bail(Message::new("Pocketool repetida: {p1}").arg("p1", &name));
    }
    let mut mode = if git { Mode::Git } else { Mode::New };
    if folder.is_dir()
        && fs::read_dir(&folder)
            .map_err(io_error(&folder))?
            .next()
            .is_none()
    {
        mode = if git { Mode::Init } else { Mode::Existing };
    } else if folder.exists() {
        return bail(Message::new(
            "La carpeta ya contiene archivos. Usa Comandos si el paquete está registrado o elige otro nombre.",
        ));
    }
    register(
        engine,
        &name,
        &folder,
        description,
        mode,
        if git { url } else { "" },
        None,
    )
}

/// Convierte la copia instalada de un paquete por URL en una carpeta de trabajo editable:
/// conserva sus archivos y adjunta el historial remoto (`edit_local_copy`).
///
/// # Errors
///
/// «La configuración cambió fuera del diálogo. Ciérralo y vuelve a abrirlo.», «La URL no
/// coincide con origin. Cambia el remoto desde Git.» y los de [`clone`], [`repository`],
/// [`validate_local_tree`] y [`register`].
pub fn edit_local_copy(engine: &Engine, name: &str) -> Result<PathBuf> {
    let name = identifier(name)?;
    let layout = engine.layout();
    let configured = sources(layout)?;
    let source = configured.get(&name).unwrap_or_default().to_owned();
    if !is_url(&source) {
        return source_folder(engine, &name);
    }
    let folder = checked_folder(engine, &layout.pocketools().join(&name))?;
    {
        let _author = engine.lock("pocketool-author.lock")?;
        if !is_repository(&folder) {
            let staging = layout.staging();
            fs::create_dir_all(&staging).map_err(io_error(&staging))?;
            let temporary = tempfile::Builder::new()
                .prefix("pocketool-edit-")
                .tempdir_in(&staging)
                .map_err(io_error(&staging))?;
            let checkout = temporary.path().join("repo");
            clone(engine, &source, &checkout)?;
            let _mutation = engine.mutation()?;
            if sources(layout)?.get(&name) != Some(source.as_str()) {
                return Err(config_changed());
            }
            let retry = std::time::Duration::from_secs(10);
            if folder.exists() {
                validate_local_tree(&folder)?;
                rename_retry(&checkout.join(".git"), &folder.join(".git"), retry)?;
            } else {
                validate_local_tree(&checkout)?;
                if let Some(parent) = folder.parent() {
                    fs::create_dir_all(parent).map_err(io_error(parent))?;
                }
                rename_retry(&checkout, &folder, retry)?;
            }
        }
        if repository(engine, &folder)?.text(&["remote", "get-url", "origin"])? != source {
            return bail(Message::new(
                "La URL no coincide con origin. Cambia el remoto desde Git.",
            ));
        }
    }
    register(
        engine,
        &name,
        &folder,
        "",
        Mode::Existing,
        "",
        Some(&source),
    )?;
    Ok(folder)
}

/// Resultado de [`save_script`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SaveResult {
    /// Nombre del archivo guardado.
    pub filename: String,
    /// SHA-256 de los bytes guardados (la revisión para el siguiente guardado).
    pub revision: String,
    /// Fallo al publicar la copia; el archivo guardado no se revierte.
    pub publish_error: Option<String>,
    /// No se pudo borrar el archivo anterior tras renombrar o cambiar el tipo.
    pub cleanup_error: Option<String>,
}

/// Guarda un script en la carpeta de trabajo y publica la copia (`save_script`). Nunca lo
/// ejecuta. Con `original` y `expected` se protege un cambio externo: si la revisión de
/// `original` en disco no es `expected`, no se escribe nada.
///
/// El texto se guarda con CRLF y UTF-8; `.ps1` lleva BOM. Un fallo de publicación no
/// pierde el script: queda en [`SaveResult::publish_error`].
///
/// # Errors
///
/// «Introduce el contenido del script, sin caracteres nulos.», «El editor admite scripts
/// de hasta 1 MiB.», «La configuración cambió fuera del diálogo. Ciérralo y vuelve a
/// abrirlo.», «El script cambió fuera del editor. Vuelve a abrirlo antes de guardar.»,
/// «Ya existe el comando {p1}.» y los de [`command_filename`], [`source_folder`] y
/// [`script_path`].
#[allow(clippy::too_many_arguments, reason = "reproduce la firma del original")]
pub fn save_script(
    engine: &Engine,
    package: &str,
    name: &str,
    kind: Kind,
    text: &str,
    original: Option<&str>,
    expected: Option<&str>,
    expected_folder: Option<&Path>,
) -> Result<SaveResult> {
    let filename = command_filename(name, kind)?;
    if text.trim().is_empty() || text.contains('\0') {
        return bail(Message::new(
            "Introduce el contenido del script, sin caracteres nulos.",
        ));
    }
    let normalized = text.replace("\r\n", "\n").replace('\r', "\n");
    let mut data = Vec::new();
    if kind == Kind::Ps1 {
        // Windows PowerShell 5.1 reconoce UTF-8 con BOM.
        data.extend_from_slice(b"\xEF\xBB\xBF");
    }
    data.extend_from_slice(normalized.replace('\n', "\r\n").as_bytes());
    if data.len() > MAX_SCRIPT {
        return bail(Message::new("El editor admite scripts de hasta 1 MiB."));
    }
    let layout = engine.layout();
    let package = identifier(package)?;
    let (configured_source, mut result) = {
        let _lock = engine.lock("pocketool-author.lock")?;
        let configured_source = sources(layout)?.get(&package).map(str::to_owned);
        let folder = source_folder(engine, &package)?;
        let configured = configured_source.as_deref().unwrap_or_default();
        if expected_folder.is_some_and(|expected| !same_path(&folder, expected))
            || !same_path(&resolve_lenient(&source_path(layout, configured)?), &folder)
        {
            return Err(config_changed());
        }
        let target = script_path(&folder, &filename)?;
        let old = original
            .filter(|o| !o.is_empty())
            .map(|o| script_path(&folder, o))
            .transpose()?;
        if let Some(old) = &old
            && revision(old)?.as_deref() != expected
        {
            return bail(Message::new(
                "El script cambió fuera del editor. Vuelve a abrirlo antes de guardar.",
            ));
        }
        let replacing_wrapper = old.as_ref().is_some_and(|old| {
            old.extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("ps1"))
                && same_path(&target, &old.with_extension("cmd"))
                && target.is_file()
                && generated_launcher(&target)
        });
        let same_as_old = |path: &Path| old.as_ref().is_some_and(|old| same_path(path, old));
        if target.exists() && !same_as_old(&target) && !replacing_wrapper {
            return bail(Message::new("Ya existe el comando {p1}.").arg("p1", &filename));
        }
        for existing in commands(&folder) {
            let stem = Path::new(&existing)
                .file_stem()
                .map(|s| s.to_string_lossy().to_lowercase())
                .unwrap_or_default();
            if stem == name.to_lowercase() && !same_as_old(&folder.join(&existing)) {
                return bail(Message::new("Ya existe el comando {p1}.").arg("p1", existing));
            }
        }
        atomic_bytes(&target, &data)?;
        let mut cleanup_error = None;
        if let Some(old) = old.as_ref().filter(|old| !same_path(old, &target))
            && let Err(error) = fs::remove_file(old)
        {
            cleanup_error = Some(format!("{}: {error}", old.display()));
        }
        (
            configured_source,
            SaveResult {
                filename,
                revision: hex(&Sha256::digest(&data)),
                publish_error: None,
                cleanup_error,
            },
        )
    };
    if let Err(error) = update(
        engine,
        &package,
        &|_: LogLine| {},
        configured_source.as_deref(),
    ) {
        result.publish_error = Some(error.to_string());
    }
    if let Some(problem) = &result.cleanup_error {
        tracing::warn!(problem, "no se pudo borrar el comando anterior");
    }
    Ok(result)
}

/// Abre la carpeta de trabajo del paquete en el Explorador (`open_source`).
///
/// # Errors
///
/// Los de [`source_folder`] y el error de E/S de lanzar `explorer.exe`.
pub fn open_source(engine: &Engine, name: &str) -> Result<()> {
    open_source_with(engine, name, |folder| {
        Command::new("explorer.exe").arg(folder).spawn().map(drop)
    })
}

/// Como [`open_source`], con el lanzamiento inyectado (los tests no abren ventanas).
///
/// # Errors
///
/// Los de [`source_folder`] y el error de E/S de `open`.
pub fn open_source_with(
    engine: &Engine,
    name: &str,
    open: impl FnOnce(&Path) -> std::io::Result<()>,
) -> Result<()> {
    let folder = source_folder(engine, name)?;
    open(&folder).map_err(io_error(&folder))
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn los_nombres_de_comando() {
        for valid in ["hello", "Tool-2", "a_b", "x"] {
            assert!(command_filename(valid, Kind::Cmd).is_ok(), "{valid}");
        }
        assert_eq!(command_filename("hello", Kind::Ps1).unwrap(), "hello.ps1");
        for invalid in [
            "CON",
            "nul",
            "COM1",
            "../bad",
            "two words",
            "a.cmd",
            "a&b",
            "-option",
            "",
            "ñ",
        ] {
            assert!(command_filename(invalid, Kind::Cmd).is_err(), "{invalid}");
        }
        assert!(command_filename(&"a".repeat(80), Kind::Cmd).is_ok());
        assert!(command_filename(&"a".repeat(81), Kind::Cmd).is_err());
        assert!(Kind::parse("exe").is_err());
        assert!(Mode::parse("other").is_err());
    }

    #[test]
    fn la_ruta_de_un_script_solo_admite_nombres_simples_cmd_o_ps1() {
        let folder = tempfile::tempdir().unwrap();
        for ok in ["a.cmd", "B.PS1", "a b.cmd"] {
            assert!(script_path(folder.path(), ok).is_ok(), "{ok}");
        }
        for bad in [
            "",
            "a.txt",
            "sub/a.cmd",
            "..\\a.cmd",
            ".cmd",
            "a",
            "c:a.cmd",
            "..",
            "a.cmd.",
        ] {
            assert!(script_path(folder.path(), bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn la_plantilla_es_la_del_original() {
        let folder = tempfile::tempdir().unwrap();
        let engine = Engine::new(folder.path());
        let text = script_template(&engine, Kind::Cmd, None, &|m: &Message| {
            m.template().to_owned()
        })
        .unwrap();
        let root = engine.root().display();
        assert_eq!(
            text,
            format!(
                "@echo off\nchcp 65001 >nul\n\n::Valores de referencia; las variables se calculan con el profile al ejecutar.\n::MITO_PROFILE=<profile>\n::MITO_ROOT={root}\n::MITO_WORKSPACE={root}\\workspaces\\<workspace>\n::HOME={root}\\home\n::Usa %MITO_WORKSPACE% en CMD o $env:MITO_WORKSPACE en PowerShell.\n\n"
            )
        );
        let ps1 = script_template(&engine, Kind::Ps1, None, &|m: &Message| {
            m.template().to_owned()
        })
        .unwrap();
        assert!(ps1.starts_with("# PowerShell\n\n# Valores de referencia"));
    }

    proptest! {
        #[test]
        fn un_nombre_aceptado_nunca_trae_separadores_ni_extension(name in "[A-Za-z0-9_.\\-/ ]{0,12}") {
            if let Ok(file) = command_filename(&name, Kind::Cmd) {
                prop_assert!(!name.contains(['/', '\\', '.', ' ']));
                prop_assert_eq!(file, format!("{name}.cmd"));
            }
        }
    }
}

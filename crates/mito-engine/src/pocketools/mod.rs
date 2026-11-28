//! Pocketools: paquetes de scripts compartidos (`pocketools.py` del original).
//!
//! Contratos: `docs/spec/modules/pocketools.md` y `pocketools_api.md`. Lee las claves
//! `pocketool.<nombre>` de `config.properties`, valida cada origen (URL Git HTTP/HTTPS,
//! carpeta local absoluta o la ruta portable `pocketools/<nombre>`), obtiene una copia
//! validada en `pocketools/<nombre>` bajo el lock de mutación y devuelve las raíces de
//! esos paquetes para el `PATH` de todos los profiles. Ninguna operación ejecuta un
//! script ni un hook.
//!
//! Submódulos: [`git`] (operaciones Git explícitas del autor), [`authoring`] (crear,
//! editar y registrar paquetes) y [`execution`] (lanzadores `.cmd`, argumentos y
//! ejecución en el contexto de un profile).
//!
//! # Orden de locks
//!
//! `pocketool-author.lock` va siempre antes que `mutation.lock`; nunca al revés.
//!
//! # Correcciones respecto al original
//!
//! - [`paths`] ignora (y registra) las claves `pocketool.` inválidas en lugar de romper
//!   el entorno de todos los profiles.
//! - [`git_executable`] salta los componentes con rutas `bins` no portables.
//! - [`git_snapshot`] limpia el entorno de Git igual que [`git::Git`].
//! - Un directorio ilegible en la copia local es un error con mensaje.
//! - Los `rename` de la publicación reintentan unos segundos si se deniega el acceso.
//! - `core/staging` se crea si falta.

pub mod authoring;
pub mod execution;
pub mod git;
mod process;

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use mito_core::config::read_global;
use mito_core::storage::{identifier, inside, read_json, resolve_lenient};
use mito_core::{Layout, Message};
use serde_json::Value;

use crate::engine::Engine;
use crate::error::{Result, bail, io_error};
use crate::extensions::Pocketools;
use crate::fsutil::{is_link, relative_posix, rename_retry};
use crate::{Log, LogLine};

/// Tamaño máximo de `pocketool.json`.
const MARKER_LIMIT: u64 = 65536;

/// Plazo de reintento de los `rename` de la publicación.
const RENAME_RETRY: Duration = Duration::from_secs(10);

/// Orígenes configurados: nombre del paquete → origen, en orden de inserción.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Sources(Vec<(String, String)>);

impl Sources {
    /// Origen del paquete `name`, si está configurado.
    pub fn get(&self, name: &str) -> Option<&str> {
        self.0
            .iter()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.as_str())
    }

    /// ¿Está configurado el paquete?
    pub fn contains(&self, name: &str) -> bool {
        self.get(name).is_some()
    }

    /// Pares `(nombre, origen)` en orden.
    pub fn iter(&self) -> impl Iterator<Item = (&str, &str)> {
        self.0.iter().map(|(k, v)| (k.as_str(), v.as_str()))
    }

    /// Nombres en orden.
    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.0.iter().map(|(k, _)| k.as_str())
    }

    /// Número de paquetes.
    pub fn len(&self) -> usize {
        self.0.len()
    }

    /// ¿No hay ninguno?
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

/// ¿Es el origen una URL HTTP/HTTPS? (comparación sensible a mayúsculas, como el original).
pub fn is_url(source: &str) -> bool {
    source.starts_with("http://") || source.starts_with("https://")
}

/// Componentes de `path` en minúsculas, para comparar rutas como lo hace Windows.
fn components(path: &Path) -> Vec<String> {
    path.components()
        .map(|c| c.as_os_str().to_string_lossy().to_lowercase())
        .collect()
}

/// ¿Son la misma ruta? Sin distinguir mayúsculas, como `PureWindowsPath`.
pub(crate) fn same_path(a: &Path, b: &Path) -> bool {
    components(a) == components(b)
}

/// ¿Está `path` dentro de `base` (o es `base`)? Sin distinguir mayúsculas.
pub(crate) fn within(path: &Path, base: &Path) -> bool {
    let (path, base) = (components(path), components(base));
    path.starts_with(&base)
}

/// Valida un origen (`validate_source`).
///
/// # Errors
///
/// «Configura una URL HTTP/HTTPS sin credenciales», «Nombre no válido: {p1}»,
/// «Nombre reservado: {p1}» o «Pocketool: usa una URL Git HTTP/HTTPS o una carpeta local
/// absoluta».
pub fn validate_source(source: &str) -> Result<()> {
    Ok(mito_core::config::validate_source(source)?)
}

/// Carpeta local de un origen no URL (`source_path`).
///
/// # Errors
///
/// Los de [`validate_source`], «Este paquete necesita una carpeta de trabajo local para
/// editarlo.» si es una URL y «Ruta fuera de su raíz: {p1}».
pub fn source_path(layout: &Layout, source: &str) -> Result<PathBuf> {
    validate_source(source)?;
    if is_url(source) {
        return bail(Message::new(
            "Este paquete necesita una carpeta de trabajo local para editarlo.",
        ));
    }
    if Path::new(source).is_absolute() {
        Ok(PathBuf::from(source))
    } else {
        Ok(inside(layout.root(), source)?)
    }
}

/// ¿Apunta el origen a la propia carpeta instalada del paquete? (`is_live_source`). En
/// ese caso no hay copia: la carpeta de trabajo es la fuente.
///
/// # Errors
///
/// Los de [`source_path`] (solo si el origen no es una URL) y de `identifier`.
pub fn is_live_source(layout: &Layout, name: &str, source: &str) -> Result<bool> {
    if is_url(source) {
        return Ok(false);
    }
    let installed = inside(&layout.pocketools(), &identifier(name)?)?;
    Ok(same_path(
        &resolve_lenient(&source_path(layout, source)?),
        &resolve_lenient(&installed),
    ))
}

/// Valida una clave `pocketool.<nombre>` con su valor. Devuelve `(nombre, origen)`.
fn entry(key: &str, value: &str) -> Result<Option<(String, String)>> {
    let Some(rest) = key.strip_prefix("pocketool.") else {
        return Ok(None);
    };
    let name = identifier(rest)?;
    validate_source(value)?;
    if !is_url(value) && !Path::new(value).is_absolute() && value != format!("pocketools/{name}") {
        return bail(Message::new(
            "La carpeta local debe coincidir con el nombre del paquete.",
        ));
    }
    Ok(Some((name, value.to_owned())))
}

/// Orígenes configurados en `config.properties` (`sources`).
///
/// # Errors
///
/// «Pocketool repetida: {p1}» (con el nombre en minúsculas), «La carpeta local debe
/// coincidir con el nombre del paquete.», los de [`validate_source`] e `identifier` sobre
/// la clave, y los de leer `config.properties`.
pub fn sources(layout: &Layout) -> Result<Sources> {
    let mut result: Vec<(String, String)> = Vec::new();
    for (key, value) in read_global(layout)?.iter() {
        let Some(rest) = key.strip_prefix("pocketool.") else {
            continue;
        };
        let name = identifier(rest)?;
        if result.iter().any(|(existing, _)| *existing == name) {
            return bail(Message::new("Pocketool repetida: {p1}").arg("p1", name));
        }
        if let Some(found) = entry(key, value)? {
            result.push(found);
        }
    }
    Ok(Sources(result))
}

/// Descripción de `pocketool.json` (`info`).
///
/// # Errors
///
/// «Falta un pocketool.json válido en la raíz del paquete», «pocketool.json no contiene
/// JSON válido» y «pocketool.json requiere un campo info de texto no vacío».
pub fn info(folder: &Path) -> Result<String> {
    let marker = folder.join("pocketool.json");
    let regular = fs::symlink_metadata(&marker)
        .is_ok_and(|m| m.file_type().is_file() && m.len() <= MARKER_LIMIT);
    if !regular {
        return bail(Message::new(
            "Falta un pocketool.json válido en la raíz del paquete",
        ));
    }
    let Ok(data) = read_json::<Value>(&marker) else {
        return bail(Message::new("pocketool.json no contiene JSON válido"));
    };
    match data.get("info").and_then(Value::as_str).map(str::trim) {
        Some(text) if !text.is_empty() => Ok(text.to_owned()),
        _ => bail(Message::new(
            "pocketool.json requiere un campo info de texto no vacío",
        )),
    }
}

/// Raíces de los paquetes instalados con `pocketool.json` válido, en el orden de la
/// configuración (`paths`). Son las carpetas que entran en el `PATH`.
///
/// Respecto al original, una clave `pocketool.` inválida o repetida se ignora y se
/// registra: no rompe el entorno de todos los profiles. Un paquete sin copia, con enlace
/// o con `info` inválido se omite en silencio.
pub fn paths(layout: &Layout) -> Vec<PathBuf> {
    let values = match read_global(layout) {
        Ok(values) => values,
        Err(error) => {
            tracing::warn!(%error, "no se pudo leer config.properties para las pocketools");
            return Vec::new();
        }
    };
    let mut seen: Vec<String> = Vec::new();
    let mut result = Vec::new();
    for (key, value) in values.iter() {
        let name = match entry(key, value) {
            Ok(Some((name, _))) if seen.contains(&name) => {
                tracing::warn!(key, "pocketool repetida; se ignora");
                continue;
            }
            Ok(Some((name, _))) => name,
            Ok(None) => continue,
            Err(error) => {
                tracing::warn!(key, %error, "pocketool no válida; se ignora");
                continue;
            }
        };
        seen.push(name.clone());
        let Ok(folder) = inside(&layout.pocketools(), &name) else {
            continue;
        };
        if is_link(&folder) || info(&folder).is_err() {
            continue;
        }
        result.push(folder);
    }
    result
}

/// Extensión [`Pocketools`] del motor: lee `config.properties` en cada llamada.
#[derive(Debug, Clone, Copy, Default)]
pub struct ConfigPocketools;

impl Pocketools for ConfigPocketools {
    fn paths(&self, layout: &Layout) -> Vec<PathBuf> {
        paths(layout)
    }
}

/// Busca `name` en el `PATH` del proceso (`shutil.which`, sin la carpeta actual).
fn which(name: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path)
        .map(|dir| dir.join(name))
        .find(|candidate| candidate.is_file())
}

/// Ruta de `git.exe`: el del `PATH` o el de un componente instalado que declare un
/// comando `git` o un `env_add_path` con `git.exe` (`git_executable`).
///
/// # Errors
///
/// «Se necesita Git para sincronizar repositorios remotos. Instálalo en MITO o en el
/// host.» y los de leer el inventario.
pub fn git_executable(engine: &Engine) -> Result<PathBuf> {
    if let Some(found) = which("git.exe") {
        return Ok(found);
    }
    for (_, record) in &engine.installed()? {
        let manifest = record.effective()?;
        let payload = inside(engine.root(), &record.path)?;
        let mut candidates: Vec<PathBuf> = Vec::new();
        // Un componente con una ruta no portable se salta en vez de cortar la búsqueda.
        for bin in Engine::bins(&manifest)? {
            if bin.alias.to_lowercase() == "git"
                && let Ok(path) = inside(&payload, &bin.executable)
            {
                candidates.push(path);
            }
        }
        for value in mito_catalog::array(manifest.get("env_add_path")) {
            if let Ok(path) = inside(&payload, &mito_catalog::pyjson::py_str(value)) {
                candidates.push(path.join("git.exe"));
            }
        }
        if let Some(found) = candidates.into_iter().find(|candidate| {
            candidate.is_file()
                && candidate
                    .extension()
                    .is_some_and(|e| e.eq_ignore_ascii_case("exe"))
        }) {
            return Ok(found);
        }
    }
    bail(Message::new(
        "Se necesita Git para sincronizar repositorios remotos. Instálalo en MITO o en el host.",
    ))
}

/// Argumentos de `git clone` de un snapshot: superficial, sin checkout ni submódulos y
/// sin plantilla (sin hooks).
pub(crate) fn snapshot_clone_arguments(
    source: &str,
    empty: &Path,
    repository: &Path,
) -> Vec<String> {
    [
        "clone",
        "--depth=1",
        "--single-branch",
        "--no-checkout",
        "--no-recurse-submodules",
    ]
    .into_iter()
    .map(str::to_owned)
    .chain([
        format!("--template={}", empty.display()),
        "--".to_owned(),
        source.to_owned(),
        repository.display().to_string(),
    ])
    .collect()
}

/// Copia validada de un repositorio remoto en `payload` con `git clone --depth=1
/// --no-checkout` y `git archive` (`git_snapshot`). `payload` no debe existir.
///
/// No hay checkout: los atributos del repositorio no pueden disparar filtros `smudge`. Se
/// desactivan los hooks con `core.hooksPath` apuntando a una carpeta vacía.
///
/// # Errors
///
/// «Git agotó el tiempo de sincronización», «Git: {stderr}» (últimos 3000 caracteres), los
/// de [`git_executable`] y los de extraer el ZIP.
pub fn git_snapshot(engine: &Engine, source: &str, stage: &Path, payload: &Path) -> Result<()> {
    let executable = git_executable(engine)?;
    let program = executable.display().to_string();
    let environment = git::environment(engine)?;
    let empty = stage.join("empty-template");
    fs::create_dir(&empty).map_err(io_error(&empty))?;
    let repository = stage.join("repository");
    let archive = stage.join("snapshot.zip");
    let run = |arguments: &[String]| -> Result<()> {
        let mut command = std::process::Command::new(&executable);
        command
            .arg("-c")
            .arg(format!("core.hooksPath={}", empty.display()))
            .args(arguments)
            .current_dir(stage)
            .env_clear()
            .envs(&environment);
        let output = process::run(&mut command, &program, process::TIMEOUT)?;
        if output.status.success() {
            Ok(())
        } else {
            Err(process::git_failure(&output))
        }
    };
    run(&snapshot_clone_arguments(source, &empty, &repository))?;
    run(&[
        "-C".to_owned(),
        repository.display().to_string(),
        "archive".to_owned(),
        "--format=zip".to_owned(),
        format!("--output={}", archive.display()),
        "HEAD".to_owned(),
    ])?;
    mito_transfer::extract_zip(&archive, payload)?;
    Ok(())
}

/// Valida que la carpeta local sea un paquete sin enlaces ni rutas no portables
/// (`validate_local_tree`). No entra en ningún `.git`.
///
/// # Errors
///
/// Los de [`info`], «La pocketool contiene enlaces no admitidos», «Ruta no portable» o
/// «Ruta reservada» y el error de E/S de un directorio ilegible.
pub fn validate_local_tree(source: &Path) -> Result<()> {
    let source = resolve_lenient(source);
    info(&source)?;
    let mut pending = vec![source.clone()];
    while let Some(current) = pending.pop() {
        for item in fs::read_dir(&current).map_err(io_error(&current))? {
            let item = item.map_err(io_error(&current))?;
            let path = item.path();
            let directory = item.file_type().map_err(io_error(&path))?.is_dir();
            if directory && item.file_name() == ".git" {
                continue;
            }
            if is_link(&path) {
                return bail(Message::new("La pocketool contiene enlaces no admitidos"));
            }
            let relative = relative_posix(&path, &source).unwrap_or_default();
            inside(&source, &relative)?;
            if directory {
                pending.push(path);
            }
        }
    }
    Ok(())
}

/// Copia un árbol sin ningún `.git` a ningún nivel (`copytree` con `ignore_patterns`).
fn copy_tree(from: &Path, to: &Path) -> Result<()> {
    fs::create_dir_all(to).map_err(io_error(to))?;
    for item in fs::read_dir(from).map_err(io_error(from))? {
        let item = item.map_err(io_error(from))?;
        if item.file_name().eq_ignore_ascii_case(".git") {
            continue;
        }
        let target = to.join(item.file_name());
        let path = item.path();
        if item.file_type().map_err(io_error(&path))?.is_dir() {
            copy_tree(&path, &target)?;
        } else {
            crate::fsutil::copy_file(&path, &target).map_err(io_error(&path))?;
        }
    }
    Ok(())
}

/// Copia validada de una carpeta local en `payload` (`local_snapshot`). `payload` no debe
/// existir.
///
/// # Errors
///
/// «La carpeta de origen no puede contener el staging de MITO» y los de
/// [`validate_local_tree`] y de copia.
pub fn local_snapshot(source: &Path, payload: &Path) -> Result<()> {
    let source = resolve_lenient(source);
    if within(&resolve_lenient(payload), &source) {
        return bail(Message::new(
            "La carpeta de origen no puede contener el staging de MITO",
        ));
    }
    validate_local_tree(&source)?;
    copy_tree(&source, payload)
}

/// Sincroniza el paquete `name` desde su origen y publica `pocketools/<nombre>`
/// (`update`). Devuelve la descripción de `pocketool.json`.
///
/// Todo ocurre bajo el lock de mutación. La copia anterior sigue intacta hasta que la
/// nueva ha pasado [`info`] y `prepare_commands`; se retira a un respaldo y, si la
/// publicación falla, se restaura. Con `expected_source` se comprueba que la
/// configuración no cambió desde que el diálogo la leyó.
///
/// # Errors
///
/// «Pocketool no configurada: {p1}», «La configuración cambió fuera del diálogo. Ciérralo
/// y vuelve a abrirlo.», «La carpeta de destino no puede ser un enlace», «El paquete
/// contiene un repositorio local. Actualízalo desde Git.», «Otra instancia está
/// modificando MITO. Espera a que termine.» y los de las capas inferiores.
pub fn update(
    engine: &Engine,
    name: &str,
    log: Log<'_>,
    expected_source: Option<&str>,
) -> Result<String> {
    let name = identifier(name)?;
    let _lock = engine.mutation()?;
    engine.initialize()?;
    let layout = engine.layout();
    let configured = sources(layout)?;
    let Some(source) = configured.get(&name) else {
        return bail(Message::new("Pocketool no configurada: {p1}").arg("p1", &name));
    };
    if expected_source.is_some_and(|expected| expected != source) {
        return bail(Message::new(
            "La configuración cambió fuera del diálogo. Ciérralo y vuelve a abrirlo.",
        ));
    }
    let destination = inside(&layout.pocketools(), &name)?;
    if is_link(&destination) {
        return bail(Message::new("La carpeta de destino no puede ser un enlace"));
    }
    if is_live_source(layout, &name, source)? {
        validate_local_tree(&destination)?;
        execution::prepare_commands(&destination)?;
        return info(&destination);
    }
    // Un repositorio local nunca se destruye reemplazando su copia.
    if destination.join(".git").exists() {
        return bail(Message::new(
            "El paquete contiene un repositorio local. Actualízalo desde Git.",
        ));
    }
    let staging = layout.staging();
    fs::create_dir_all(&staging).map_err(io_error(&staging))?;
    let temporary = tempfile::Builder::new()
        .prefix("pocketool-")
        .tempdir_in(&staging)
        .map_err(io_error(&staging))?;
    let stage = temporary.path();
    let payload = stage.join("payload");
    log(LogLine::from(
        Message::new("Sincronizando pocketool {p1}…").arg("p1", &name),
    ));
    if is_url(source) {
        git_snapshot(engine, source, stage, &payload)?;
    } else {
        local_snapshot(&source_path(layout, source)?, &payload)?;
    }
    let description = info(&payload)?;
    execution::prepare_commands(&payload)?;
    if let Some(parent) = destination.parent() {
        fs::create_dir_all(parent).map_err(io_error(parent))?;
    }
    let backup = stage.join("previous");
    if destination.exists() {
        rename_retry(&destination, &backup, RENAME_RETRY)?;
    }
    if let Err(error) = rename_retry(&payload, &destination, RENAME_RETRY) {
        if backup.exists() {
            rename_retry(&backup, &destination, RENAME_RETRY)?;
        }
        return Err(error);
    }
    if backup.exists() && crate::fsutil::remove_tree(&backup).is_err() {
        log(LogLine::from(
            Message::new("Aviso: quedan archivos antiguos bloqueados en {p1}")
                .arg("p1", backup.display()),
        ));
    }
    log(LogLine::from(
        Message::new("Pocketool {p1} actualizada. Disponible al abrir un nuevo entorno.")
            .arg("p1", &name),
    ));
    Ok(description)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn las_rutas_se_comparan_sin_distinguir_mayusculas() {
        assert!(same_path(
            Path::new(r"C:\Tools\A"),
            Path::new(r"c:\tools\a")
        ));
        assert!(within(Path::new(r"C:\Tools\A\b"), Path::new(r"c:\tools")));
        assert!(!within(Path::new(r"C:\Tools2"), Path::new(r"C:\Tools")));
    }

    #[test]
    fn los_argumentos_del_clon_del_snapshot_no_hacen_checkout() {
        let arguments = snapshot_clone_arguments(
            "https://example.org/a.git",
            Path::new(r"C:\s\empty"),
            Path::new(r"C:\s\repository"),
        );
        assert_eq!(arguments[0], "clone");
        for expected in ["--depth=1", "--no-checkout", "--no-recurse-submodules"] {
            assert!(arguments.iter().any(|a| a == expected), "{expected}");
        }
        let separator = arguments.iter().position(|a| a == "--").unwrap();
        assert_eq!(arguments[separator + 1], "https://example.org/a.git");
    }
}

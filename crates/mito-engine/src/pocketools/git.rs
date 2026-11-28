//! Operaciones Git explícitas sobre la carpeta de trabajo de un paquete
//! (`pocketool_git.py` del original).
//!
//! Contrato: `docs/spec/modules/pocketool_git.md`. Crear o adoptar un repositorio,
//! clonar un remoto materializando solo blobs regulares, revisar el estado y crear un
//! commit solo con los archivos seleccionados, con push explícito. Git se ejecuta siempre
//! como proceso (`git.exe`) sin hooks, filtros ni fsmonitor, con `stdin` nulo y sin ventana.
//!
//! `commit` toma `pocketool-author.lock`; `clone` no toma lock porque solo escribe en una
//! carpeta temporal que se renombra al final.
//!
//! # Correcciones respecto al original
//!
//! - Con HEAD separado, [`review`] dice que hay que estar en una rama.
//! - `stdin` nulo en todas las llamadas.
//! - Un fallo al limpiar la carpeta temporal del clon no sustituye al error real.
//! - Un nombre de archivo que no es UTF-8 es un error con mensaje.
//! - `clone` lee los blobs con un único `git cat-file --batch`.

use std::collections::BTreeSet;
use std::ffi::OsStr;
use std::fs;
use std::io::{BufRead as _, BufReader, Read as _, Write as _};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use mito_core::Message;
use mito_core::config::validate_url;
use mito_core::storage::{inside, portable_path, resolve_lenient};
use sha2::{Digest as _, Sha256};

use super::process::{self, TIMEOUT};
use super::{git_executable, same_path};
use crate::engine::Engine;
use crate::environment::{Env, process_env};
use crate::error::{Error, Result, bail, io_error};
use crate::fsutil::{is_link, rename_retry};

/// Archivos máximos de un repositorio clonado.
const MAX_FILES: usize = 10_000;
/// Tamaño máximo de un blob (16 MiB).
const MAX_BLOB: u64 = 16 * 1024 * 1024;
/// Tamaño total máximo del árbol (64 MiB).
const MAX_TOTAL: u64 = 64 * 1024 * 1024;
/// Plazo de reintento del rename final del clon.
const RENAME_RETRY: Duration = Duration::from_secs(10);

/// Entorno de Git: el del proceso con el proxy de `config.properties`, sin ninguna `GIT_*`
/// heredada y sin prompts de credenciales ni atributos del sistema.
///
/// # Errors
///
/// Los del proxy de `config.properties`.
pub(crate) fn environment(engine: &Engine) -> Result<Env> {
    let mut env = process_env();
    engine
        .extensions()
        .network
        .proxy_environment(engine.layout(), &mut env)?;
    env.retain(|key, _| !key.to_uppercase().starts_with("GIT_"));
    env.insert("GIT_TERMINAL_PROMPT".to_owned(), "0".to_owned());
    env.insert("GCM_INTERACTIVE".to_owned(), "Never".to_owned());
    env.insert("GIT_ATTR_NOSYSTEM".to_owned(), "1".to_owned());
    Ok(env)
}

/// Ejecutor de Git sobre una carpeta, con los `-c` y el entorno del original.
#[derive(Debug, Clone)]
pub struct Git {
    folder: PathBuf,
    environment: Env,
    argv: Vec<String>,
}

impl Git {
    /// Prepara Git para `folder` (debe existir) y anula los filtros `clean`, `smudge`,
    /// `process` y `required` configurados en el repositorio o en el global.
    ///
    /// # Errors
    ///
    /// Los de [`git_executable`], del proxy y de `git config`.
    pub fn new(engine: &Engine, folder: &Path) -> Result<Self> {
        let environment = environment(engine)?;
        let empty = engine.layout().state().join("pocketool-git-empty");
        fs::create_dir_all(&empty).map_err(io_error(&empty))?;
        let executable = git_executable(engine)?;
        let mut argv = vec![
            executable.display().to_string(),
            "--literal-pathspecs".to_owned(),
        ];
        for setting in [
            format!("core.hooksPath={}", empty.display()),
            "core.fsmonitor=false".to_owned(),
            "submodule.recurse=false".to_owned(),
            "commit.gpgSign=false".to_owned(),
            "protocol.allow=never".to_owned(),
            "protocol.http.allow=always".to_owned(),
            "protocol.https.allow=always".to_owned(),
        ] {
            argv.push("-c".to_owned());
            argv.push(setting);
        }
        let mut git = Self {
            folder: folder.to_path_buf(),
            environment,
            argv,
        };
        let filters = git.run(
            &[
                "config",
                "--name-only",
                "--get-regexp",
                r"^filter\..*\.(clean|smudge|process|required)$",
            ],
            true,
        )?;
        for key in String::from_utf8_lossy(&filters).lines() {
            git.argv.push("-c".to_owned());
            git.argv.push(format!(
                "{key}{}",
                if key.ends_with(".required") {
                    "=false"
                } else {
                    "="
                }
            ));
        }
        Ok(git)
    }

    /// Carpeta sobre la que opera.
    pub fn folder(&self) -> &Path {
        &self.folder
    }

    /// Ejecuta Git y devuelve su salida estándar. Con `optional` el código de salida 1 no
    /// es un error (`rev-parse --quiet`, `config --get-regexp`).
    ///
    /// # Errors
    ///
    /// «Git agotó el tiempo de sincronización» a los 180 s y «Git: {detalle}» con los
    /// últimos 3000 caracteres de `stderr` (o de `stdout` si `stderr` está vacío).
    pub fn run<S: AsRef<OsStr>>(&self, arguments: &[S], optional: bool) -> Result<Vec<u8>> {
        let mut command = Command::new(&self.argv[0]);
        command
            .args(&self.argv[1..])
            .args(arguments)
            .current_dir(&self.folder)
            .env_clear()
            .envs(&self.environment);
        let output = process::run(&mut command, &self.argv[0], TIMEOUT)?;
        if !(output.status.success() || optional && output.status.code() == Some(1)) {
            return Err(process::git_failure(&output));
        }
        Ok(output.stdout)
    }

    /// Como [`Self::run`], con la salida como UTF-8 estricto sin espacios en los extremos.
    ///
    /// # Errors
    ///
    /// Los de [`Self::run`] y un error con mensaje si la salida no es UTF-8.
    pub fn text<S: AsRef<OsStr>>(&self, arguments: &[S]) -> Result<String> {
        Ok(utf8(self.run(arguments, false)?)?.trim().to_owned())
    }
}

/// Texto UTF-8 estricto de la salida de Git.
fn utf8(bytes: Vec<u8>) -> Result<String> {
    String::from_utf8(bytes).map_err(|error| {
        Error::domain(
            Message::new("Git devolvió un nombre o texto que no es UTF-8: {p1}")
                .arg("p1", String::from_utf8_lossy(error.as_bytes())),
        )
    })
}

/// Git sobre `folder`, que debe ser la raíz de su repositorio (`repository`).
///
/// # Errors
///
/// «Selecciona la raíz del repositorio Git.» y los de [`Git`].
pub fn repository(engine: &Engine, folder: &Path) -> Result<Git> {
    let git = Git::new(engine, folder)?;
    let top = git.text(&["rev-parse", "--show-toplevel"])?;
    if !same_path(&resolve_lenient(Path::new(&top)), &resolve_lenient(folder)) {
        return bail(Message::new("Selecciona la raíz del repositorio Git."));
    }
    Ok(git)
}

/// Crea un repositorio en `folder` con la rama `main` y, si hay `url`, el remoto `origin`
/// (`initialize`).
///
/// # Errors
///
/// «Configura una URL HTTP/HTTPS sin credenciales» y los de Git.
pub fn initialize(engine: &Engine, folder: &Path, url: &str) -> Result<()> {
    if !url.is_empty() {
        validate_url(url)?;
    }
    let git = Git::new(engine, folder)?;
    git.run(
        &["init", "--initial-branch=main", "--template=", "."],
        false,
    )?;
    if !url.is_empty() {
        git.run(&["remote", "add", "origin", url], false)?;
    }
    Ok(())
}

/// Entrada validada de `git ls-tree`.
#[derive(Debug)]
struct Blob {
    oid: String,
    size: u64,
    target: PathBuf,
}

/// Lee los blobs con un único `git cat-file --batch` y los escribe en su destino.
fn materialize(git: &Git, blobs: &[Blob]) -> Result<()> {
    let program = git.argv[0].clone();
    let mut command = Command::new(&program);
    command
        .args(&git.argv[1..])
        .args(["cat-file", "--batch"])
        .current_dir(&git.folder)
        .env_clear()
        .envs(&git.environment)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    std::os::windows::process::CommandExt::creation_flags(&mut command, process::CREATE_NO_WINDOW);
    let mut child = command.spawn().map_err(|e| Error::io(&program, e))?;
    let mut stdin = child.stdin.take();
    let mut stdout = BufReader::new(
        child
            .stdout
            .take()
            .ok_or_else(|| Error::untranslated("Git: no se pudo leer la salida de cat-file"))?,
    );
    let stderr = process::collect(child.stderr.take());
    let child = Arc::new(Mutex::new(child));
    let finished = Arc::new(AtomicBool::new(false));
    let expired = Arc::new(AtomicBool::new(false));
    let watchdog = {
        let (child, finished, expired) = (child.clone(), finished.clone(), expired.clone());
        std::thread::spawn(move || {
            let deadline = Instant::now() + TIMEOUT;
            while !finished.load(Ordering::Relaxed) {
                if Instant::now() >= deadline {
                    expired.store(true, Ordering::Relaxed);
                    if let Ok(mut child) = child.lock() {
                        let _ = child.kill();
                    }
                    return;
                }
                std::thread::sleep(Duration::from_millis(20));
            }
        })
    };
    let result = read_blobs(stdin.as_mut(), &mut stdout, blobs);
    drop(stdin);
    finished.store(true, Ordering::Relaxed);
    let _ = watchdog.join();
    let status = child
        .lock()
        .map_err(|_| Error::untranslated("Git: cat-file interrumpido"))
        .and_then(|mut child| {
            if result.is_err() {
                let _ = child.kill();
            }
            child.wait().map_err(|e| Error::io(&program, e))
        });
    let detail = stderr.join().unwrap_or_default();
    if expired.load(Ordering::Relaxed) {
        return Err(process::timeout_error());
    }
    result?;
    if !status?.success() {
        return Err(Error::untranslated(format!(
            "Git: {}",
            process::tail(&String::from_utf8_lossy(&detail), 3000)
        )));
    }
    Ok(())
}

fn read_blobs(
    stdin: Option<&mut std::process::ChildStdin>,
    stdout: &mut BufReader<std::process::ChildStdout>,
    blobs: &[Blob],
) -> Result<()> {
    let broken = || Error::untranslated("Git: respuesta no válida de cat-file");
    let Some(stdin) = stdin else {
        return Err(broken());
    };
    for blob in blobs {
        writeln!(stdin, "{}", blob.oid)
            .and_then(|()| stdin.flush())
            .map_err(|e| Error::io(&blob.target, e))?;
        let mut header = String::new();
        stdout
            .read_line(&mut header)
            .map_err(|e| Error::io(&blob.target, e))?;
        let fields: Vec<&str> = header.split_whitespace().collect();
        let [_, "blob", size] = fields.as_slice() else {
            return Err(broken());
        };
        if size.parse::<u64>().ok() != Some(blob.size) {
            return Err(broken());
        }
        let mut content = vec![0_u8; usize::try_from(blob.size).map_err(|_| broken())?];
        stdout
            .read_exact(&mut content)
            .map_err(|e| Error::io(&blob.target, e))?;
        let mut newline = [0_u8; 1];
        stdout
            .read_exact(&mut newline)
            .map_err(|e| Error::io(&blob.target, e))?;
        if let Some(parent) = blob.target.parent() {
            fs::create_dir_all(parent).map_err(io_error(parent))?;
        }
        fs::write(&blob.target, content).map_err(io_error(&blob.target))?;
    }
    Ok(())
}

/// Entradas de `git ls-tree -r -l -z` validadas contra los límites de un paquete.
fn validate_tree(listing: &[u8], folder: &Path) -> Result<Vec<Blob>> {
    let limits = || {
        Error::domain(Message::new(
            "El repositorio excede los límites de un paquete de scripts.",
        ))
    };
    let entries: Vec<&[u8]> = listing
        .split(|b| *b == 0)
        .filter(|e| !e.is_empty())
        .collect();
    if entries.len() > MAX_FILES {
        return Err(limits());
    }
    let mut total = 0_u64;
    let mut seen = BTreeSet::new();
    let mut blobs = Vec::with_capacity(entries.len());
    for entry in entries {
        let invalid = || Error::untranslated("Git: entrada de ls-tree no válida");
        let tab = entry.iter().position(|b| *b == b'\t').ok_or_else(invalid)?;
        let metadata = String::from_utf8_lossy(&entry[..tab]);
        let relative = utf8(entry[tab + 1..].to_vec())?;
        let fields: Vec<&str> = metadata.split_whitespace().collect();
        let [mode, kind, oid, size] = fields.as_slice() else {
            return Err(invalid());
        };
        portable_path(&relative)?;
        let in_git = relative
            .split(['/', '\\'])
            .any(|part| part.to_lowercase() == ".git");
        if !matches!(*mode, "100644" | "100755") || *kind != "blob" || in_git {
            return bail(Message::new(
                "La pocketool contiene enlaces o submódulos no admitidos.",
            ));
        }
        if !seen.insert(relative.to_lowercase()) {
            return bail(Message::new(
                "El repositorio contiene rutas repetidas en Windows.",
            ));
        }
        let size: u64 = size.parse().map_err(|_| invalid())?;
        total += size;
        if size > MAX_BLOB || total > MAX_TOTAL {
            return Err(limits());
        }
        blobs.push(Blob {
            oid: (*oid).to_owned(),
            size,
            target: inside(folder, &relative)?,
        });
    }
    Ok(blobs)
}

/// Clona `url` en `destination` (que no debe existir) sin checkout, materializando solo
/// blobs regulares, sin hooks, filtros ni submódulos (`clone`). El clon se descarga con su
/// historial completo y no aparece en `destination` hasta estar completo.
///
/// # Errors
///
/// «Configura una URL HTTP/HTTPS sin credenciales», «Para clonar, elige una carpeta que
/// todavía no exista.», «El repositorio excede los límites de un paquete de scripts.»,
/// «La pocketool contiene enlaces o submódulos no admitidos.», «El repositorio contiene
/// rutas repetidas en Windows.», los de rutas no portables y los de Git.
pub fn clone(engine: &Engine, url: &str, destination: &Path) -> Result<()> {
    validate_url(url)?;
    if destination.exists() {
        return bail(Message::new(
            "Para clonar, elige una carpeta que todavía no exista.",
        ));
    }
    let parent = destination.parent().unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(parent).map_err(io_error(parent))?;
    // Si la limpieza de la carpeta temporal falla, `TempDir` lo ignora: no tapa el error real.
    let temporary = tempfile::Builder::new()
        .prefix(".mito-clone-")
        .tempdir_in(parent)
        .map_err(io_error(parent))?;
    let stage = temporary.path();
    let folder = stage.join("repo");
    Git::new(engine, stage)?.run(
        &[
            "clone",
            "--no-checkout",
            "--no-recurse-submodules",
            "--single-branch",
            "--template=",
            "--",
            url,
            &folder.display().to_string(),
        ],
        false,
    )?;
    let git = Git::new(engine, &folder)?;
    // Un remoto vacío tiene HEAD sin nacer: es un repositorio nuevo válido.
    if !git
        .run(&["rev-parse", "--verify", "--quiet", "HEAD"], true)?
        .is_empty()
    {
        let listing = git.run(&["ls-tree", "-r", "-l", "-z", "HEAD"], false)?;
        let blobs = validate_tree(&listing, &folder)?;
        materialize(&git, &blobs)?;
        git.run(&["read-tree", "HEAD"], false)?;
    }
    rename_retry(&folder, destination, RENAME_RETRY)
}

/// SHA-256 de un archivo del paquete, o `None` si ya no existe (`file_stamp`).
///
/// # Errors
///
/// «No se puede incluir metadata de Git.», «La pocketool contiene enlaces no admitidos»,
/// «Selecciona archivos normales del paquete.» y los de rutas no portables.
pub fn file_stamp(folder: &Path, relative: &str) -> Result<Option<String>> {
    portable_path(relative)?;
    if relative
        .split(['/', '\\'])
        .any(|part| part.to_lowercase() == ".git")
    {
        return bail(Message::new("No se puede incluir metadata de Git."));
    }
    let path = inside(folder, relative)?;
    for item in path.ancestors() {
        if item == folder {
            break;
        }
        if is_link(item) {
            return bail(Message::new("La pocketool contiene enlaces no admitidos"));
        }
    }
    if !path.exists() {
        return Ok(None);
    }
    if !path.is_file() {
        return bail(Message::new("Selecciona archivos normales del paquete."));
    }
    let mut digest = Sha256::new();
    let mut stream = fs::File::open(&path).map_err(io_error(&path))?;
    let mut block = vec![0_u8; 1024 * 1024];
    loop {
        let read = stream.read(&mut block).map_err(io_error(&path))?;
        if read == 0 {
            break;
        }
        digest.update(&block[..read]);
    }
    Ok(Some(hex(&digest.finalize())))
}

/// Hexadecimal en minúsculas.
pub(crate) fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    bytes
        .iter()
        .fold(String::with_capacity(bytes.len() * 2), |mut text, byte| {
            let _ = write!(text, "{byte:02x}");
            text
        })
}

/// Un cambio pendiente de la revisión.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Change {
    /// Ruta relativa con `/`.
    pub path: String,
    /// Pareja `XY` de `git status --porcelain=v1`.
    pub status: String,
    /// SHA-256 del archivo, o `None` si se borró.
    pub stamp: Option<String>,
}

/// Estado del repositorio en el momento de la revisión (`review`). `commit` lo compara
/// entero con el estado actual: cualquier cambio invalida la revisión.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Review {
    /// Rama actual.
    pub branch: String,
    /// Commit de HEAD, vacío si no hay commits.
    pub head: String,
    /// URL de `origin`, vacía si no hay.
    pub url: String,
    /// Cambios pendientes.
    pub changes: Vec<Change>,
}

/// Revisa el repositorio de `folder` (`review`).
///
/// # Errors
///
/// «Cambia a una rama de Git antes de revisar los cambios.» con HEAD separado, «Termina
/// la operación pendiente de Git antes de guardar un commit.», «Resuelve los conflictos de
/// Git antes de crear el commit.» y los de [`repository`] y [`file_stamp`].
pub fn review(engine: &Engine, folder: &Path) -> Result<Review> {
    let git = repository(engine, folder)?;
    let branch = utf8(git.run(&["symbolic-ref", "--quiet", "--short", "HEAD"], true)?)?
        .trim()
        .to_owned();
    if branch.is_empty() {
        return bail(Message::new(
            "Cambia a una rama de Git antes de revisar los cambios.",
        ));
    }
    for state in [
        "MERGE_HEAD",
        "CHERRY_PICK_HEAD",
        "REVERT_HEAD",
        "rebase-merge",
        "rebase-apply",
    ] {
        let path = PathBuf::from(git.text(&["rev-parse", "--git-path", state])?);
        let path = if path.is_absolute() {
            path
        } else {
            folder.join(path)
        };
        if path.exists() {
            return bail(Message::new(
                "Termina la operación pendiente de Git antes de guardar un commit.",
            ));
        }
    }
    let status = git.run(
        &[
            "status",
            "--porcelain=v1",
            "-z",
            "--untracked-files=all",
            "--no-renames",
        ],
        false,
    )?;
    let mut changes = Vec::new();
    for entry in status.split(|b| *b == 0).filter(|e| !e.is_empty()) {
        let state = String::from_utf8_lossy(entry.get(..2).unwrap_or_default()).into_owned();
        let relative = utf8(entry.get(3..).unwrap_or_default().to_vec())?;
        if state.contains('U') || state == "AA" || state == "DD" {
            return bail(Message::new(
                "Resuelve los conflictos de Git antes de crear el commit.",
            ));
        }
        let stamp = file_stamp(folder, &relative)?;
        changes.push(Change {
            path: relative,
            status: state,
            stamp,
        });
    }
    let remotes = git.text(&["remote"])?;
    let url = if remotes.lines().any(|remote| remote == "origin") {
        git.text(&["remote", "get-url", "origin"])?
    } else {
        String::new()
    };
    let head = utf8(git.run(&["rev-parse", "--verify", "--quiet", "HEAD"], true)?)?
        .trim()
        .to_owned();
    Ok(Review {
        branch,
        head,
        url,
        changes,
    })
}

/// Resultado de [`commit`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommitResult {
    /// Si se creó un commit.
    pub committed: bool,
    /// Si el push tuvo éxito.
    pub pushed: bool,
    /// Error del push; el commit se conserva.
    pub push_error: Option<String>,
}

/// Crea un commit solo con `selected` y, si `push`, sube la rama a `url` (`commit`).
///
/// Bajo `pocketool-author.lock`. Nunca usa `--force`, `pull` ni cambia de rama, y nunca
/// cambia un `origin` existente. El trabajo ya preparado que no está en `selected` no
/// entra en el commit. Un fallo del push no pierde el commit: queda en `push_error`.
///
/// # Errors
///
/// «Introduce el mensaje del commit.», «El repositorio cambió desde la revisión. Vuelve a
/// abrir Git.», «Selecciona los archivos que quieres incluir en el commit.», «La URL no
/// coincide con origin. Cambia el remoto desde Git.», «Otra instancia está modificando
/// MITO. Espera a que termine.» y los de [`review`] y Git.
pub fn commit(
    engine: &Engine,
    folder: &Path,
    reviewed: &Review,
    selected: &[String],
    message: &str,
    url: &str,
    push: bool,
) -> Result<CommitResult> {
    if message.trim().is_empty() || message.contains('\0') {
        return bail(Message::new("Introduce el mensaje del commit."));
    }
    if push {
        validate_url(url)?;
    }
    let chosen: Vec<String> = selected
        .iter()
        .cloned()
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    let _lock = engine.lock("pocketool-author.lock")?;
    let current = review(engine, folder)?;
    if &current != reviewed {
        return bail(Message::new(
            "El repositorio cambió desde la revisión. Vuelve a abrir Git.",
        ));
    }
    let available: BTreeSet<&str> = current.changes.iter().map(|c| c.path.as_str()).collect();
    if !chosen.iter().all(|path| available.contains(path.as_str())) || (chosen.is_empty() && !push)
    {
        return bail(Message::new(
            "Selecciona los archivos que quieres incluir en el commit.",
        ));
    }
    let git = repository(engine, folder)?;
    if !url.is_empty() {
        validate_url(url)?;
        if !current.url.is_empty() && current.url != url {
            return bail(Message::new(
                "La URL no coincide con origin. Cambia el remoto desde Git.",
            ));
        }
        if current.url.is_empty() {
            git.run(&["remote", "add", "origin", url], false)?;
        }
    }
    if !chosen.is_empty() {
        let mut add = vec!["add".to_owned(), "--".to_owned()];
        add.extend(chosen.iter().cloned());
        git.run(&add, false)?;
        let mut commit = vec![
            "commit".to_owned(),
            "--only".to_owned(),
            "-m".to_owned(),
            message.trim().to_owned(),
            "--".to_owned(),
        ];
        commit.extend(chosen.iter().cloned());
        git.run(&commit, false)?;
    }
    let mut result = CommitResult {
        committed: !chosen.is_empty(),
        pushed: false,
        push_error: None,
    };
    if push {
        // La URL revisada evita que un `pushurl` oculto elija otro destino.
        let target = format!("HEAD:refs/heads/{}", current.branch);
        match git.run(&["push", "--", url, &target], false) {
            Ok(_) => result.pushed = true,
            Err(error) => result.push_error = Some(error.to_string()),
        }
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn el_arbol_rechaza_enlaces_submodulos_y_duplicados() {
        let folder = Path::new(r"C:\clone");
        let oid = "a".repeat(40);
        let entry = |mode: &str, kind: &str, size: &str, path: &str| {
            format!("{mode} {kind} {oid} {size}\t{path}\0").into_bytes()
        };
        let ok = validate_tree(&entry("100644", "blob", "11", "hello.cmd"), folder).unwrap();
        assert_eq!(ok.len(), 1);
        assert_eq!(ok[0].size, 11);
        for (mode, kind, path) in [
            ("120000", "blob", "link"),
            ("160000", "commit", "module"),
            ("100644", "blob", ".git/config"),
            ("100644", "blob", "sub/.GIT/x"),
        ] {
            let text = validate_tree(&entry(mode, kind, "-", path), folder)
                .unwrap_err()
                .to_string();
            assert_eq!(
                text,
                "La pocketool contiene enlaces o submódulos no admitidos."
            );
        }
        let duplicated = [
            entry("100644", "blob", "1", "A.cmd"),
            entry("100644", "blob", "1", "a.cmd"),
        ]
        .concat();
        assert_eq!(
            validate_tree(&duplicated, folder).unwrap_err().to_string(),
            "El repositorio contiene rutas repetidas en Windows."
        );
        assert!(validate_tree(&entry("100644", "blob", "1", "../x"), folder).is_err());
        assert!(validate_tree(&entry("100644", "blob", "1", "nul.txt"), folder).is_err());
    }

    #[test]
    fn el_arbol_respeta_los_limites() {
        let folder = Path::new(r"C:\clone");
        let oid = "b".repeat(40);
        let big = format!("100644 blob {oid} {}\tbig.bin\0", MAX_BLOB + 1).into_bytes();
        let limit = "El repositorio excede los límites de un paquete de scripts.";
        assert_eq!(validate_tree(&big, folder).unwrap_err().to_string(), limit);
        let total: Vec<u8> = (0..5)
            .flat_map(|i| format!("100644 blob {oid} {}\tf{i}.bin\0", MAX_BLOB).into_bytes())
            .collect();
        assert_eq!(
            validate_tree(&total, folder).unwrap_err().to_string(),
            limit
        );
        let many: Vec<u8> = (0..=MAX_FILES)
            .flat_map(|i| format!("100644 blob {oid} 1\tf{i}\0").into_bytes())
            .collect();
        assert_eq!(validate_tree(&many, folder).unwrap_err().to_string(), limit);
        let exact: Vec<u8> = (0..MAX_FILES)
            .flat_map(|i| format!("100644 blob {oid} 1\tf{i}\0").into_bytes())
            .collect();
        assert_eq!(validate_tree(&exact, folder).unwrap().len(), MAX_FILES);
    }

    #[test]
    fn un_nombre_que_no_es_utf8_es_un_error_con_mensaje() {
        let mut entry = b"100644 blob ".to_vec();
        entry.extend(b"a".repeat(40));
        entry.extend(b" 1\tf\xff\0");
        let text = validate_tree(&entry, Path::new(r"C:\clone"))
            .unwrap_err()
            .to_string();
        assert!(text.starts_with("Git devolvió un nombre o texto que no es UTF-8"));
    }

    #[test]
    fn el_hash_hexadecimal() {
        assert_eq!(hex(&[0, 15, 255]), "000fff");
    }
}

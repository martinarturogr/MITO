//! Utilidades de las pruebas de Pocketools: instancias temporales, repositorios Git
//! reales servidos por HTTP en `127.0.0.1` con `git http-backend` y un `Jobs` de pruebas.
//!
//! Ninguna prueba toca el escritorio, el registro, el `PATH` ni Internet. Las que usan Git
//! se saltan con un aviso si no hay `git.exe`.
#![allow(dead_code, reason = "cada módulo de pruebas usa una parte distinta")]

use std::fs;
use std::io::{BufRead as _, BufReader, Read as _, Write as _};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

use mito_core::storage::write_json;
use mito_engine::pocketools::authoring::{Kind, Mode, SaveResult, register, save_script};
use mito_engine::{Engine, Extensions, Jobs, LaunchCommand, LogLine, Profile};
use serde_json::json;

/// Salta la prueba con un aviso si no hay `git.exe` en el `PATH`.
macro_rules! require_git {
    () => {
        if !$crate::support::git_available() {
            eprintln!("AVISO: no hay git.exe en el PATH; se omite la prueba");
            return;
        }
    };
}

/// ¿Hay `git.exe` en el `PATH`?
pub fn git_available() -> bool {
    std::env::var_os("PATH")
        .is_some_and(|path| std::env::split_paths(&path).any(|dir| dir.join("git.exe").is_file()))
}

/// Registro de una línea que se descarta.
pub fn quiet(_: LogLine) {}

/// Instancia temporal con su motor.
pub struct Fx {
    pub dir: tempfile::TempDir,
    /// Carpeta temporal canónica (donde viven la instancia y el resto de carpetas).
    pub base: PathBuf,
    pub engine: Engine,
    /// Carpeta de trabajo externa de la instancia (`base/source`), sin crear.
    pub folder: PathBuf,
}

pub fn fx() -> Fx {
    fx_with(Extensions::default())
}

pub fn fx_with(extensions: Extensions) -> Fx {
    let dir = tempfile::tempdir().unwrap();
    let base = dunce::canonicalize(dir.path()).unwrap();
    fs::create_dir_all(base.join("mito")).unwrap();
    let engine = Engine::with_extensions(base.join("mito"), extensions);
    engine.initialize().unwrap();
    Fx {
        folder: base.join("source"),
        dir,
        base,
        engine,
    }
}

impl Fx {
    pub fn root(&self) -> &Path {
        self.engine.root()
    }

    /// Escribe `config.properties` (reemplaza todo) con el servidor local fuera del proxy.
    pub fn config(&self, lines: &str) {
        fs::write(
            self.root().join("config.properties"),
            format!("no_proxy=127.0.0.1\n{lines}"),
        )
        .unwrap();
    }

    pub fn installed(&self, relative: &str) -> PathBuf {
        let mut path = self.root().join("pocketools");
        path.extend(relative.split('/'));
        path
    }

    /// `register(engine, 'tools', self.folder, 'My tools', 'new')`.
    pub fn create(&self) {
        register(
            &self.engine,
            "tools",
            &self.folder,
            "My tools",
            Mode::New,
            "",
            None,
        )
        .unwrap();
    }

    /// Guarda un script del paquete sin condiciones de edición.
    pub fn save(&self, package: &str, name: &str, kind: Kind, text: &str) -> SaveResult {
        save_script(&self.engine, package, name, kind, text, None, None, None).unwrap()
    }

    /// Guarda un script que reemplaza a `original` con su revisión.
    pub fn resave(
        &self,
        package: &str,
        name: &str,
        kind: Kind,
        text: &str,
        original: &str,
        revision: &str,
    ) -> SaveResult {
        save_script(
            &self.engine,
            package,
            name,
            kind,
            text,
            Some(original),
            Some(revision),
            None,
        )
        .unwrap()
    }

    /// Perfil `name` con variables de entorno propias.
    pub fn profile(&self, name: &str, env: &[(&str, &str)]) {
        let mut profile = Profile::new(name);
        profile.env = env
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect();
        self.engine.save_profile(name, &profile).unwrap();
    }
}

/// Origen de pruebas: carpeta con `pocketool.json` y `hello.cmd` y `pocketool.tools=<ruta>`.
pub fn source_fx() -> Fx {
    let fx = fx();
    fs::create_dir_all(&fx.folder).unwrap();
    write_json(
        &fx.folder.join("pocketool.json"),
        &json!({"info": "Corporate tools"}),
    )
    .unwrap();
    fs::write(fx.folder.join("hello.cmd"), "@echo off\necho hello\n").unwrap();
    fx.config(&format!("pocketool.tools={}\n", fx.folder.display()));
    fx
}

/// Copia un árbol completo.
pub fn copy_dir(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for entry in fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let target = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_dir(&entry.path(), &target);
        } else {
            fs::copy(entry.path(), target).unwrap();
        }
    }
}

/// Texto de un archivo.
pub fn read(path: &Path) -> String {
    fs::read_to_string(path).unwrap()
}

/// Texto de error de un resultado que debe fallar.
pub fn error_text<T: std::fmt::Debug, E: std::fmt::Display>(result: Result<T, E>) -> String {
    result.unwrap_err().to_string()
}

/// Ejecuta `git` real (fuera del motor) y devuelve su salida sin espacios finales.
pub fn git(folder: &Path, arguments: &[&str]) -> String {
    let output = Command::new("git")
        .args([
            "-c",
            "user.name=Test",
            "-c",
            "user.email=test@example.invalid",
            "-c",
            "init.defaultBranch=main",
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

/// `Jobs` de pruebas que guarda el comando recibido y devuelve un código fijo.
#[derive(Clone, Default)]
pub struct Capture {
    pub commands: Arc<Mutex<Vec<LaunchCommand>>>,
}

impl Jobs for Capture {
    fn owned(&self, command: &LaunchCommand) -> mito_engine::Result<i32> {
        self.commands.lock().unwrap().push(command.clone());
        Ok(7)
    }
}

/// `Jobs` que ejecuta de verdad el comando y espera a que termine.
pub struct Real;

impl Jobs for Real {
    fn owned(&self, command: &LaunchCommand) -> mito_engine::Result<i32> {
        let status = command
            .to_command()
            .status()
            .map_err(|e| mito_engine::Error::io(&command.program, e))?;
        Ok(status.code().unwrap_or(1))
    }
}

/// Servidor HTTP mínimo de repositorios Git (`git http-backend` como CGI) en `127.0.0.1`.
pub struct GitServer {
    port: u16,
    stop: Arc<AtomicBool>,
    handle: Option<JoinHandle<()>>,
}

impl GitServer {
    /// Sirve los repositorios bare de `root` (`<root>/<nombre>.git`).
    pub fn start(root: &Path) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let port = listener.local_addr().unwrap().port();
        let stop = Arc::new(AtomicBool::new(false));
        let root = root.to_path_buf();
        let flag = stop.clone();
        let handle = std::thread::spawn(move || {
            while !flag.load(Ordering::Relaxed) {
                match listener.accept() {
                    Ok((stream, _)) => {
                        let root = root.clone();
                        std::thread::spawn(move || {
                            let _ = serve(stream, &root);
                        });
                    }
                    Err(_) => std::thread::sleep(Duration::from_millis(10)),
                }
            }
        });
        Self {
            port,
            stop,
            handle: Some(handle),
        }
    }

    /// URL HTTP del repositorio `name` (sin `.git`).
    pub fn url(&self, name: &str) -> String {
        format!("http://127.0.0.1:{}/{name}.git", self.port)
    }
}

impl Drop for GitServer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

fn serve(stream: TcpStream, root: &Path) -> std::io::Result<()> {
    stream.set_nonblocking(false)?;
    stream.set_read_timeout(Some(Duration::from_secs(60)))?;
    let mut reader = BufReader::new(stream.try_clone()?);
    let mut request = String::new();
    reader.read_line(&mut request)?;
    let mut parts = request.split_whitespace();
    let method = parts.next().unwrap_or_default().to_owned();
    let target = parts.next().unwrap_or_default().to_owned();
    let mut headers: Vec<(String, String)> = Vec::new();
    loop {
        let mut line = String::new();
        reader.read_line(&mut line)?;
        let line = line.trim_end();
        if line.is_empty() {
            break;
        }
        if let Some((name, value)) = line.split_once(':') {
            headers.push((name.trim().to_lowercase(), value.trim().to_owned()));
        }
    }
    let header = |name: &str| {
        headers
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, v)| v.clone())
    };
    let mut writer = stream;
    if header("expect").is_some_and(|v| v.eq_ignore_ascii_case("100-continue")) {
        writer.write_all(b"HTTP/1.1 100 Continue\r\n\r\n")?;
    }
    let mut body = Vec::new();
    if header("transfer-encoding").is_some_and(|v| v.eq_ignore_ascii_case("chunked")) {
        loop {
            let mut size = String::new();
            reader.read_line(&mut size)?;
            let size = usize::from_str_radix(size.trim().split(';').next().unwrap_or("0"), 16)
                .unwrap_or(0);
            if size == 0 {
                let mut end = String::new();
                reader.read_line(&mut end)?;
                break;
            }
            let mut chunk = vec![0; size];
            reader.read_exact(&mut chunk)?;
            body.extend(chunk);
            let mut crlf = [0; 2];
            reader.read_exact(&mut crlf)?;
        }
    } else if let Some(length) = header("content-length").and_then(|v| v.parse::<usize>().ok()) {
        body = vec![0; length];
        reader.read_exact(&mut body)?;
    }
    let (path, query) = target.split_once('?').unwrap_or((target.as_str(), ""));
    let mut command = Command::new("git");
    command
        .arg("http-backend")
        .env("GIT_PROJECT_ROOT", root)
        .env("GIT_HTTP_EXPORT_ALL", "1")
        .env("REQUEST_METHOD", &method)
        .env("PATH_INFO", path)
        .env("QUERY_STRING", query)
        .env("CONTENT_LENGTH", body.len().to_string())
        .env("REMOTE_USER", "tester")
        .env("REMOTE_ADDR", "127.0.0.1")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    if let Some(kind) = header("content-type") {
        command.env("CONTENT_TYPE", kind);
    }
    if let Some(encoding) = header("content-encoding") {
        command.env("HTTP_CONTENT_ENCODING", encoding);
    }
    let mut child = command.spawn()?;
    let mut stdin = child.stdin.take().unwrap();
    let feeder = std::thread::spawn(move || {
        let _ = stdin.write_all(&body);
    });
    let mut output = Vec::new();
    child.stdout.take().unwrap().read_to_end(&mut output)?;
    let _ = feeder.join();
    let _ = child.wait();
    let split = output
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .map(|i| (i, 4))
        .or_else(|| output.windows(2).position(|w| w == b"\n\n").map(|i| (i, 2)));
    let (head, content) = match split {
        Some((index, gap)) => (output[..index].to_vec(), output[index + gap..].to_vec()),
        None => (Vec::new(), output),
    };
    let mut status = "200 OK".to_owned();
    let mut response = String::new();
    for line in String::from_utf8_lossy(&head).lines() {
        match line.split_once(':') {
            Some((name, value)) if name.eq_ignore_ascii_case("status") => {
                value.trim().clone_into(&mut status);
            }
            Some(_) => {
                response.push_str(line);
                response.push_str("\r\n");
            }
            None => {}
        }
    }
    write!(
        writer,
        "HTTP/1.1 {status}\r\n{response}Content-Length: {}\r\nConnection: close\r\n\r\n",
        content.len()
    )?;
    writer.write_all(&content)?;
    writer.flush()
}

/// Repositorios remotos de una prueba, servidos por HTTP.
pub struct Remote {
    pub root: PathBuf,
    pub server: GitServer,
}

impl Remote {
    /// Servidor sobre `<base>/remotes`.
    pub fn start(base: &Path) -> Self {
        let root = base.join("remotes");
        fs::create_dir_all(&root).unwrap();
        Self {
            server: GitServer::start(&root),
            root,
        }
    }

    /// Repositorio bare vacío `name` aceptando pushes por HTTP. Devuelve su URL.
    pub fn empty(&self, name: &str) -> String {
        let bare = self.root.join(format!("{name}.git"));
        fs::create_dir_all(&bare).unwrap();
        git(&bare, &["init", "--bare", "--initial-branch=main", "."]);
        git(&bare, &["config", "http.receivepack", "true"]);
        self.server.url(name)
    }

    /// Repositorio `name` con un commit con `files` en `main`.
    pub fn with_files(&self, name: &str, files: &[(&str, &str)]) -> String {
        let url = self.empty(name);
        let work = self.root.join(format!("{name}-work"));
        fs::create_dir_all(&work).unwrap();
        git(&work, &["init", "--initial-branch=main", "."]);
        for (path, content) in files {
            let target = work.join(path);
            fs::create_dir_all(target.parent().unwrap()).unwrap();
            fs::write(target, content).unwrap();
        }
        git(&work, &["add", "--all"]);
        git(&work, &["commit", "-m", "Semilla"]);
        let bare = self.root.join(format!("{name}.git"));
        git(
            &work,
            &["push", &bare.display().to_string(), "HEAD:refs/heads/main"],
        );
        url
    }

    /// Carpeta bare de `name`.
    pub fn bare(&self, name: &str) -> PathBuf {
        self.root.join(format!("{name}.git"))
    }
}

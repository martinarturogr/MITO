//! Ejecución de `git.exe` con límite de tiempo, sin consola y sin `stdin`.

use std::os::windows::process::CommandExt as _;
use std::process::{Command, Output, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use mito_core::Message;

use crate::error::{Error, Result};

/// `CREATE_NO_WINDOW`.
pub(crate) const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Límite de cada llamada a Git (`timeout=180` del original).
pub(crate) const TIMEOUT: Duration = Duration::from_secs(180);

/// Últimos caracteres de los mensajes de Git que se muestran (`[-3000:]`).
const DETAIL: usize = 3000;

/// Mensaje de Git agotado.
pub(crate) fn timeout_error() -> Error {
    Error::domain(Message::new("Git agotó el tiempo de sincronización"))
}

/// Últimos `limit` caracteres de `text`, sin espacios en los extremos.
pub(crate) fn tail(text: &str, limit: usize) -> &str {
    let text = text.trim();
    let count = text.chars().count();
    if count <= limit {
        return text;
    }
    let skip = count - limit;
    text.char_indices()
        .nth(skip)
        .map_or(text, |(index, _)| &text[index..])
}

/// Error de Git (`Git: {detalle}`) con el detalle recortado.
pub(crate) fn git_failure(output: &Output) -> Error {
    let bytes = if output.stderr.is_empty() {
        &output.stdout
    } else {
        &output.stderr
    };
    let text = String::from_utf8_lossy(bytes);
    Error::untranslated(format!("Git: {}", tail(&text, DETAIL)))
}

/// Lee `stream` entero en un hilo.
pub(crate) fn collect<R: std::io::Read + Send + 'static>(
    stream: Option<R>,
) -> thread::JoinHandle<Vec<u8>> {
    thread::spawn(move || {
        let mut bytes = Vec::new();
        if let Some(mut stream) = stream {
            // Un error de lectura solo acorta la salida capturada.
            let _ = stream.read_to_end(&mut bytes);
        }
        bytes
    })
}

/// Ejecuta `command` sin consola ni `stdin`, captura su salida y lo mata si pasa
/// `timeout`.
///
/// # Errors
///
/// «Git agotó el tiempo de sincronización» al vencer el plazo y el error de E/S de
/// arrancarlo o esperarlo, con `program` como ruta.
pub(crate) fn run(command: &mut Command, program: &str, timeout: Duration) -> Result<Output> {
    command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .creation_flags(CREATE_NO_WINDOW);
    let mut child = command.spawn().map_err(|e| Error::io(program, e))?;
    let stdout = collect(child.stdout.take());
    let stderr = collect(child.stderr.take());
    let deadline = Instant::now() + timeout;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => {}
            Err(error) => {
                let _ = child.kill();
                return Err(Error::io(program, error));
            }
        }
        if Instant::now() >= deadline {
            // Los lectores no se esperan: un nieto puede conservar las tuberías.
            let _ = child.kill();
            let _ = child.wait();
            return Err(timeout_error());
        }
        thread::sleep(Duration::from_millis(5));
    };
    Ok(Output {
        status,
        stdout: stdout.join().unwrap_or_default(),
        stderr: stderr.join().unwrap_or_default(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn el_detalle_conserva_el_final() {
        assert_eq!(tail("  abc  ", 10), "abc");
        assert_eq!(tail("abcdef", 3), "def");
        assert_eq!(tail("áéíóú", 2), "óú");
    }
}

//! Pruebas de integración de Pocketools (F10): orígenes y publicación, Git, autoría y
//! ejecución. Equivalen a `test_pocketools.py` y a las del motor de
//! `test_pocketool_authoring.py` del original.
//!
//! Los repositorios Git son reales: bare en una carpeta temporal servidos por HTTP en
//! `127.0.0.1` (el motor solo admite los protocolos http y https). Sin `git.exe` esas
//! pruebas se saltan con un aviso.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::needless_pass_by_value,
    clippy::assert_is_empty,
    clippy::too_many_lines
)]

#[macro_use]
mod support;

mod authoring;
mod cycle;
mod execution;
mod git;
mod sources;

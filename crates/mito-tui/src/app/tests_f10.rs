//! Pruebas de F10 de la aplicación: el botón «Pocketools», su diálogo y el log de la
//! sincronización. El escritorio, el registro y el Explorador son falsos.

use std::fs;
use std::time::Duration;

use crossterm::event::KeyCode;

use super::testing::Rig;
use crate::model::fixture::Fx;

fn plain(_: &Fx) {}

#[test]
fn el_boton_abre_pocketools_y_escape_lo_cierra() {
    let mut rig = Rig::with(plain);
    assert!(rig.has("pocketools"));
    rig.click("pocketools");
    assert_eq!(rig.dialogs(), 1);
    let screen = rig.draw();
    assert!(
        screen.contains("POCKETOOLS") && screen.contains("Crear paquete"),
        "{screen}"
    );
    rig.press(KeyCode::Esc);
    assert_eq!(rig.dialogs(), 0);
    // El botón sigue disponible durante una operación (el original no lo deshabilita).
    rig.app.begin(crate::worker::Action::CheckUpdates);
    assert!(rig.has("pocketools"));
    rig.settle();
}

#[test]
fn un_error_al_leer_la_configuracion_se_muestra_dentro_del_dialogo() {
    let mut rig = Rig::with(|f| {
        fs::write(
            f.engine.root().join("config.properties"),
            "pocketool.a=pocketools/a\npocketool.A=pocketools/a\n",
        )
        .unwrap();
    });
    rig.click("pocketools");
    assert_eq!(rig.dialogs(), 1);
    assert!(rig.draw().contains("Pocketool repetida: a"));
    assert_eq!(rig.notices(), Vec::<String>::new());
}

#[test]
fn la_sincronizacion_va_al_log_de_la_aplicacion() {
    let origin = tempfile::tempdir().unwrap();
    let source = origin.path().join("origen");
    fs::create_dir_all(&source).unwrap();
    fs::write(
        source.join("pocketool.json"),
        r#"{"info": "Corporate tools"}"#,
    )
    .unwrap();
    fs::write(source.join("hello.cmd"), "@echo off\n").unwrap();
    let line = format!("pocketool.tools={}\n", source.display());
    let mut rig = Rig::with(move |f| {
        fs::write(f.engine.root().join("config.properties"), line).unwrap();
    });
    rig.click("pocketools");
    rig.click("pocketool-update-0");
    for _ in 0..200 {
        rig.advance(Duration::from_millis(250));
        rig.app.poll_reports(rig.now);
        if rig.draw().contains("tools actualizada.") {
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(rig.draw().contains("tools actualizada."));
    assert!(
        rig.logged("Sincronizando pocketool tools…"),
        "{:?}",
        rig.log_lines()
    );
}

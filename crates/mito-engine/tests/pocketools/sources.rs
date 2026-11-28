//! Orígenes, `info`, `paths`, snapshots y `update` (`test_pocketools.py` y la API de F10).

use std::fs;

use mito_core::storage::write_json;
use mito_engine::pocketools::{
    git_snapshot, info, is_live_source, paths, source_path, sources, update, validate_local_tree,
    validate_source,
};
use mito_engine::{Env, Profile};
use serde_json::json;

use crate::support::{Remote, error_text, fx, quiet, read, source_fx};

fn base_env() -> Env {
    Env::from([("PATH".to_owned(), r"C:\host".to_owned())])
}

#[test]
fn shared_path_update_removes_stale_files_and_keeps_subfolders() {
    let fx = source_fx();
    let layout = fx.engine.layout();
    fs::create_dir_all(fx.folder.join("support")).unwrap();
    fs::write(fx.folder.join("support/data.txt"), "data").unwrap();
    fs::create_dir_all(fx.folder.join(".git")).unwrap();
    fs::write(fx.folder.join(".git/config"), "private repository metadata").unwrap();
    assert!(paths(layout).is_empty());

    update(&fx.engine, "tools", &quiet, None).unwrap();
    let destination = fx.root().join("pocketools").join("tools");
    assert_eq!(info(&destination).unwrap(), "Corporate tools");
    assert!(!destination.join(".git").exists());
    assert_eq!(read(&destination.join("support/data.txt")), "data");
    for profile in ["one", "two"] {
        fx.engine
            .save_profile(profile, &Profile::new(profile))
            .unwrap();
        let env = fx.engine.environment_from(profile, base_env()).unwrap();
        let path: Vec<&str> = env["PATH"].split(';').collect();
        assert!(path.contains(&destination.display().to_string().as_str()));
        assert!(!path.contains(&destination.join("support").display().to_string().as_str()));
    }
    assert_eq!(paths(layout), vec![destination.clone()]);

    fs::remove_file(fx.folder.join("hello.cmd")).unwrap();
    fs::write(fx.folder.join("new.cmd"), "@echo off\necho new\n").unwrap();
    update(&fx.engine, "tools", &quiet, None).unwrap();
    assert!(!destination.join("hello.cmd").exists());
    assert!(destination.join("new.cmd").exists());

    fx.config("");
    assert!(paths(layout).is_empty());
    assert!(destination.exists());
}

#[test]
fn invalid_metadata_preserves_previous_package() {
    let fx = source_fx();
    update(&fx.engine, "tools", &quiet, None).unwrap();
    let destination = fx.root().join("pocketools").join("tools");
    for value in [
        json!({}),
        json!({"info": 42}),
        json!({"info": " "}),
        json!([]),
    ] {
        write_json(&fx.folder.join("pocketool.json"), &value).unwrap();
        assert!(
            update(&fx.engine, "tools", &quiet, None).is_err(),
            "{value}"
        );
        assert_eq!(info(&destination).unwrap(), "Corporate tools");
    }
    fs::remove_file(fx.folder.join("pocketool.json")).unwrap();
    assert!(update(&fx.engine, "tools", &quiet, None).is_err());
    assert!(destination.join("hello.cmd").exists());
}

#[test]
fn source_names_and_junctions_are_rejected() {
    let fx = source_fx();
    for config in [
        "pocketool../escape=https://example.org/repo.git",
        "pocketool.x=relative/path",
        "pocketool.X=https://example.org/a\npocketool.x=https://example.org/b",
    ] {
        fx.config(config);
        assert!(sources(fx.engine.layout()).is_err(), "{config}");
    }
    fx.config(&format!("pocketool.tools={}\n", fx.folder.display()));
    let external = fx.base.join("external");
    fs::create_dir_all(&external).unwrap();
    let linked = fx.folder.join("linked");
    mito_win::links::create_junction(&external, &linked).unwrap();
    let result = update(&fx.engine, "tools", &quiet, None);
    mito_win::links::remove_junction(&linked).unwrap();
    assert!(error_text(result).contains("enlaces"));
    assert!(!fx.root().join("pocketools").join("tools").exists());
}

#[test]
fn git_snapshot_exports_without_checkout_and_uses_validated_zip() {
    require_git!();
    let fx = fx();
    let remote = Remote::start(&fx.base);
    let url = remote.with_files(
        "tools",
        &[
            ("pocketool.json", r#"{"info":"Git snapshot"}"#),
            ("tool.ps1", r#"throw "must not execute during sync""#),
        ],
    );
    fx.config("");
    let stage = fx.root().join("core/staging/fixture");
    fs::create_dir_all(&stage).unwrap();
    let payload = stage.join("payload");
    git_snapshot(&fx.engine, &url, &stage, &payload).unwrap();
    assert_eq!(info(&payload).unwrap(), "Git snapshot");
    assert!(payload.join("tool.ps1").is_file());
    assert!(!payload.join(".git").exists());
    // El clon superficial no hizo checkout: el repositorio temporal no tiene archivos.
    assert!(!stage.join("repository/pocketool.json").exists());
}

#[test]
fn update_from_a_url_publishes_the_snapshot_and_keeps_the_previous_one_on_failure() {
    require_git!();
    let fx = fx();
    let remote = Remote::start(&fx.base);
    let url = remote.with_files(
        "tools",
        &[
            ("pocketool.json", r#"{"info":"Remote tools"}"#),
            ("run.ps1", "Write-Host run"),
            ("support/data.txt", "data"),
        ],
    );
    fx.config(&format!("pocketool.tools={url}\n"));
    let messages = std::cell::RefCell::new(Vec::new());
    let log = |line: mito_engine::LogLine| {
        messages
            .borrow_mut()
            .push(line.message.template().to_owned());
    };
    assert_eq!(
        update(&fx.engine, "tools", &log, None).unwrap(),
        "Remote tools"
    );
    let destination = fx.root().join("pocketools").join("tools");
    assert_eq!(read(&destination.join("support/data.txt")), "data");
    assert!(
        destination.join("run.cmd").is_file(),
        "lanzador generado del .ps1"
    );
    assert_eq!(messages.borrow().len(), 2);
    assert!(!destination.join(".git").exists());
    assert_eq!(paths(fx.engine.layout()), vec![destination.clone()]);

    // Un origen que desaparece no toca la copia instalada.
    fx.config("pocketool.tools=http://127.0.0.1:1/missing.git\n");
    assert!(error_text(update(&fx.engine, "tools", &quiet, None)).starts_with("Git: "));
    assert_eq!(read(&destination.join("support/data.txt")), "data");
    // No queda staging de sincronización.
    let leftovers = fs::read_dir(fx.root().join("core/staging"))
        .unwrap()
        .count();
    assert_eq!(leftovers, 0);
}

#[test]
fn source_validation_matches_the_original_messages() {
    let fx = fx();
    let layout = fx.engine.layout();
    for valid in [
        "https://example.org/a.git",
        "http://example.org/a.git",
        "pocketools/tools",
        r"C:\work\tools",
    ] {
        validate_source(valid).unwrap();
    }
    assert_eq!(
        error_text(validate_source("HTTPS://example.org/a.git")),
        "Pocketool: usa una URL Git HTTP/HTTPS o una carpeta local absoluta"
    );
    assert_eq!(
        error_text(validate_source("https://user:pass@example.org/a.git")),
        "Configura una URL HTTP/HTTPS sin credenciales"
    );
    assert_eq!(
        error_text(validate_source("relative")),
        "Pocketool: usa una URL Git HTTP/HTTPS o una carpeta local absoluta"
    );
    assert_eq!(
        error_text(source_path(layout, "https://example.org/a.git")),
        "Este paquete necesita una carpeta de trabajo local para editarlo."
    );
    assert_eq!(
        source_path(layout, "pocketools/tools").unwrap(),
        fx.root().join("pocketools").join("tools")
    );
    assert!(is_live_source(layout, "tools", "pocketools/tools").unwrap());
    assert!(!is_live_source(layout, "tools", "https://example.org/a.git").unwrap());
    assert!(!is_live_source(layout, "tools", &fx.folder.display().to_string()).unwrap());

    fx.config("pocketool.X=https://example.org/a\npocketool.x=https://example.org/b\n");
    assert_eq!(error_text(sources(layout)), "Pocketool repetida: x");
    fx.config("pocketool.tools=pocketools/Tools\n");
    assert_eq!(
        error_text(sources(layout)),
        "La carpeta local debe coincidir con el nombre del paquete."
    );
    fx.config("pocketool.=https://example.org/a\n");
    assert_eq!(error_text(sources(layout)), "Nombre no válido: ''");
    fx.config("pocketools.x=whatever\npocketool..a=whatever\n");
    // `pocketool..a` es un nombre que empieza por punto.
    assert!(sources(layout).is_err());
    fx.config("pocketools.x=whatever\n");
    assert!(sources(layout).unwrap().is_empty());
}

#[test]
fn info_reports_each_invalid_marker() {
    let fx = fx();
    let folder = fx.base.join("pkg");
    fs::create_dir_all(&folder).unwrap();
    assert_eq!(
        error_text(info(&folder)),
        "Falta un pocketool.json válido en la raíz del paquete"
    );
    fs::write(folder.join("pocketool.json"), "{").unwrap();
    assert_eq!(
        error_text(info(&folder)),
        "pocketool.json no contiene JSON válido"
    );
    fs::write(folder.join("pocketool.json"), b"\xff\xfe").unwrap();
    assert_eq!(
        error_text(info(&folder)),
        "pocketool.json no contiene JSON válido"
    );
    fs::write(folder.join("pocketool.json"), r#"{"info": "  "}"#).unwrap();
    assert_eq!(
        error_text(info(&folder)),
        "pocketool.json requiere un campo info de texto no vacío"
    );
    fs::write(
        folder.join("pocketool.json"),
        b"\xEF\xBB\xBF{\"info\": \" Hola \"}",
    )
    .unwrap();
    assert_eq!(info(&folder).unwrap(), "Hola");
    fs::write(
        folder.join("pocketool.json"),
        format!("{{\"info\":\"{}\"}}", "x".repeat(70_000)),
    )
    .unwrap();
    assert_eq!(
        error_text(info(&folder)),
        "Falta un pocketool.json válido en la raíz del paquete"
    );
}

#[test]
fn paths_ignores_and_survives_invalid_keys() {
    // Corrección F1/F6: una clave mal escrita no rompe el entorno de los profiles.
    let fx = source_fx();
    update(&fx.engine, "tools", &quiet, None).unwrap();
    fx.config(&format!(
        "pocketool..bad=https://example.org/a\npocketool.relative=relative/path\npocketool.tools={}\npocketool.Tools=https://example.org/b\n",
        fx.folder.display()
    ));
    let destination = fx.root().join("pocketools").join("tools");
    assert_eq!(paths(fx.engine.layout()), vec![destination]);
    fx.engine.save_profile("one", &Profile::new("one")).unwrap();
    fx.engine.environment_from("one", base_env()).unwrap();
    // `sources` sigue siendo estricto.
    assert!(sources(fx.engine.layout()).is_err());
}

#[test]
fn update_guards_configuration_changes_and_local_repositories() {
    let fx = source_fx();
    assert_eq!(
        error_text(update(&fx.engine, "other", &quiet, None)),
        "Pocketool no configurada: other"
    );
    assert_eq!(
        error_text(update(
            &fx.engine,
            "tools",
            &quiet,
            Some("https://example.org/a.git")
        )),
        "La configuración cambió fuera del diálogo. Ciérralo y vuelve a abrirlo."
    );
    update(
        &fx.engine,
        "tools",
        &quiet,
        Some(&fx.folder.display().to_string()),
    )
    .unwrap();
    // Un repositorio local en la copia nunca se reemplaza.
    let destination = fx.root().join("pocketools").join("tools");
    fs::create_dir_all(destination.join(".git")).unwrap();
    assert_eq!(
        error_text(update(&fx.engine, "tools", &quiet, None)),
        "El paquete contiene un repositorio local. Actualízalo desde Git."
    );
    assert!(destination.join(".git").is_dir());
}

#[test]
fn local_tree_validation_rejects_invalid_names_and_staging_inside_the_source() {
    let fx = source_fx();
    fs::create_dir_all(fx.folder.join("sub")).unwrap();
    fs::write(fx.folder.join("sub/ok.txt"), "x").unwrap();
    // `.git` en cualquier nivel se ignora al validar y al copiar.
    fs::create_dir_all(fx.folder.join("sub/.git")).unwrap();
    fs::write(fx.folder.join("sub/.git/x"), "x").unwrap();
    validate_local_tree(&fx.folder).unwrap();
    update(&fx.engine, "tools", &quiet, None).unwrap();
    let destination = fx.root().join("pocketools").join("tools");
    assert!(destination.join("sub/ok.txt").is_file());
    assert!(!destination.join("sub/.git").exists());

    // Una fuente que contiene el staging de MITO.
    let inner = fx.root().join("source-with-staging");
    fs::create_dir_all(&inner).unwrap();
    write_json(&inner.join("pocketool.json"), &json!({"info": "x"})).unwrap();
    let payload = inner.join("payload");
    assert_eq!(
        error_text(mito_engine::pocketools::local_snapshot(&inner, &payload)),
        "La carpeta de origen no puede contener el staging de MITO"
    );
}

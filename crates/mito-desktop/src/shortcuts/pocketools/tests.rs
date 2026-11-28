//! Pruebas de los accesos de Pocketools
//! (`test_shortcut_resolves_updated_copy_and_carries_profile_and_data` y
//! `test_registered_terminal_shortcuts_migrate_once_and_keep_metadata`): `.lnk` reales en
//! una carpeta temporal, sin tocar el escritorio, el registro ni abrir ventanas.

use std::fs;

use mito_engine::pocketools::authoring::{Kind, Mode, register, save_script};
use mito_engine::pocketools::execution::{decoded_arguments, target};

use super::*;

struct Rig {
    _dir: tempfile::TempDir,
    engine: Engine,
    desktop: PathBuf,
}

/// Instancia con Windows Terminal de pega, el profile `one` y `tools/hello.cmd`.
fn rig() -> Rig {
    let dir = tempfile::tempdir().unwrap();
    let base = dunce::canonicalize(dir.path()).unwrap();
    fs::create_dir_all(base.join("mito")).unwrap();
    let engine = Engine::new(base.join("mito"));
    engine.initialize().unwrap();
    let folder = engine.layout().windows_terminal();
    fs::create_dir_all(&folder).unwrap();
    fs::write(folder.join("WindowsTerminal.exe"), b"terminal").unwrap();
    engine.create_profile("one", None).unwrap();
    register(
        &engine,
        "tools",
        &base.join("source"),
        "My tools",
        Mode::New,
        "",
        None,
    )
    .unwrap();
    save_script(
        &engine,
        "tools",
        "hello",
        Kind::Cmd,
        "echo test",
        None,
        None,
        None,
    )
    .unwrap();
    Rig {
        desktop: base.join("Desktop"),
        _dir: dir,
        engine,
    }
}

fn desktop(rig: &Rig) -> impl Fn() -> Result<PathBuf> + '_ {
    || Ok(rig.desktop.clone())
}

fn registries(rig: &Rig) -> PathBuf {
    rig.engine.layout().state().join("pocketool-shortcuts")
}

fn lnk_names(rig: &Rig) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(&rig.desktop)
        .map(|entries| {
            entries
                .flatten()
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .collect()
        })
        .unwrap_or_default();
    names.sort();
    names
}

fn link(rig: &Rig, arguments: &[String]) -> PathBuf {
    pocketool_link(
        &rig.engine,
        &desktop(rig),
        "one",
        "tools",
        "hello.cmd",
        Some("TEST"),
        Some("verde"),
        arguments,
    )
    .unwrap()
}

fn hostile() -> Vec<String> {
    ["with spaces", "&echo injected", "semi;colon", "%PATH%", ""]
        .map(str::to_owned)
        .into()
}

#[test]
fn el_acceso_resuelve_la_copia_y_lleva_profile_y_datos() {
    let rig = rig();
    let path = link(&rig, &hostile());
    assert_eq!(path, rig.desktop.join("one - tools-hello.lnk"));
    let shell = read_link(&path).unwrap();
    assert_eq!(shell.target, rig.engine.layout().mitow_exe());
    assert!(!shell.arguments.contains("--owned"), "{}", shell.arguments);
    assert!(shell.arguments.starts_with(
        "pocketool-run --profile one --package tools --entry hello.cmd --arguments64 "
    ));
    assert!(!shell.arguments.contains("injected"), "sin inyección");
    let encoded = shell.arguments.rsplit(' ').next().unwrap();
    assert_eq!(decoded_arguments(encoded).unwrap(), hostile());
    assert_eq!(shell.working_directory.as_deref(), Some(rig.engine.root()));
    let (icon, index) = shell.icon.unwrap();
    assert_eq!(index, 0);
    assert!(icon.is_file());
    assert!(icon.starts_with(rig.engine.layout().state().join("icons")));
    assert!(
        rig.engine
            .layout()
            .core()
            .join("assets/branding/pocketools.ico")
            .is_file()
    );
    let stored: Value = read_json(
        &registries(&rig)
            .read_dir()
            .unwrap()
            .next()
            .unwrap()
            .unwrap()
            .path(),
    )
    .unwrap();
    let keys: Vec<&str> = stored
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    assert_eq!(
        keys,
        [
            "path",
            "profile",
            "package",
            "command",
            "badge",
            "color",
            "arguments",
            "launcher"
        ]
    );
    assert_eq!(
        stored,
        json!({
            "path": path.display().to_string(),
            "profile": "one",
            "package": "tools",
            "command": "hello.cmd",
            "badge": "TEST",
            "color": "verde",
            "arguments": hostile(),
            "launcher": "mitow",
        })
    );
    // El nombre del registro es el SHA-256 truncado de `profile/package/filename`.
    let name = registries(&rig)
        .read_dir()
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .file_name();
    assert_eq!(
        name.to_string_lossy(),
        format!("{}.json", tag("one/tools/hello.cmd"))
    );
    // Quitar la configuración deja el comando sin resolver.
    fs::write(rig.engine.root().join("config.properties"), "").unwrap();
    assert!(target(&rig.engine, "tools", Some("hello.cmd")).is_err());
}

#[test]
fn los_errores_no_dejan_nada_en_el_escritorio() {
    let rig = rig();
    let run = |profile: &str, package: &str, entry: &str, badge: Option<&str>| {
        pocketool_link(
            &rig.engine,
            &desktop(&rig),
            profile,
            package,
            entry,
            badge,
            None,
            &[],
        )
    };
    assert!(run("one", "tools", "nada.cmd", None).is_err());
    assert!(run("one", "otra", "hello.cmd", None).is_err());
    assert!(run("dos", "tools", "hello.cmd", None).is_err());
    assert!(run("one", "tools", "hello.cmd", Some("DEMASIADO")).is_err());
    assert!(!rig.desktop.exists());
    assert!(!registries(&rig).exists());
}

#[test]
fn un_nombre_ocupado_se_numera_y_la_ruta_registrada_no_distingue_mayusculas() {
    let rig = rig();
    fs::create_dir_all(&rig.desktop).unwrap();
    fs::write(rig.desktop.join("one - tools-hello.lnk"), b"ajeno").unwrap();
    let path = link(&rig, &[]);
    assert_eq!(path, rig.desktop.join("one - tools-hello (2).lnk"));
    assert_eq!(
        fs::read(rig.desktop.join("one - tools-hello.lnk")).unwrap(),
        b"ajeno"
    );
    // Se reutiliza aunque el registro guarde la ruta con otra capitalización (F5).
    let registry = registries(&rig).join(format!("{}.json", tag("one/tools/hello.cmd")));
    let mut stored: Value = read_json(&registry).unwrap();
    stored["path"] = json!(path.display().to_string().to_uppercase());
    write_json(&registry, &stored).unwrap();
    assert_eq!(link(&rig, &[]), path);
    assert_eq!(
        lnk_names(&rig),
        ["one - tools-hello (2).lnk", "one - tools-hello.lnk"]
    );
}

#[test]
fn un_registro_corrupto_cuenta_como_vacio() {
    let rig = rig();
    let registry = registries(&rig).join(format!("{}.json", tag("one/tools/hello.cmd")));
    fs::create_dir_all(registry.parent().unwrap()).unwrap();
    fs::write(&registry, b"{no es json").unwrap();
    let path = link(&rig, &["x".to_owned()]);
    assert_eq!(path, rig.desktop.join("one - tools-hello.lnk"));
    let stored: Value = read_json(&registry).unwrap();
    assert_eq!(stored["arguments"], json!(["x"]));
    assert_eq!(stored["launcher"], "mitow");
}

/// Acceso antiguo que abría la terminal de MITO, con su registro (sin `launcher`).
fn legacy(rig: &Rig, name: &str, terminal: &Path, registry: &str) -> (PathBuf, Value, Link) {
    let arguments = vec!["a;b".to_owned(), "two words".to_owned()];
    let old = terminal_command(&rig.engine, "one", "tools", "hello.cmd", &arguments).unwrap();
    fs::create_dir_all(&rig.desktop).unwrap();
    let path = rig.desktop.join(name);
    let icon = rig.engine.root().join("custom.ico");
    fs::write(&icon, b"icono").unwrap();
    let before = Link {
        target: terminal.to_path_buf(),
        arguments: list2cmdline(&old[1..]),
        working_directory: Some(rig.engine.root().to_path_buf()),
        icon: Some((icon, 0)),
    };
    write_link(&path, &before).unwrap();
    let data = json!({
        "path": path.display().to_string(),
        "profile": "one",
        "package": "tools",
        "command": "hello.cmd",
        "badge": "TEST",
        "color": "verde",
        "arguments": arguments,
    });
    write_json(&registries(rig).join(registry), &data).unwrap();
    (path, data, before)
}

use mito_win::shell::write_link;

#[test]
fn los_accesos_antiguos_migran_una_vez_y_conservan_los_metadatos() {
    let rig = rig();
    let layout = rig.engine.layout();
    let (path, data, before) = legacy(
        &rig,
        "custom name.lnk",
        &layout.windows_terminal_exe(),
        "example.json",
    );
    assert_eq!(migrate_pocketool_links(&rig.engine), 1);
    let after = read_link(&path).unwrap();
    assert_eq!(after.target, layout.mitow_exe());
    assert!(after.arguments.starts_with(
        "pocketool-run --profile one --package tools --entry hello.cmd --arguments64 "
    ));
    assert!(!after.arguments.contains("--owned"));
    assert_eq!(after.icon, before.icon, "conserva el icono");
    assert_eq!(after.working_directory, before.working_directory);
    let mut expected = data.clone();
    expected["launcher"] = json!("mitow");
    assert_eq!(
        read_json::<Value>(&registries(&rig).join("example.json")).unwrap(),
        expected
    );
    // La segunda pasada no vuelve a tocarlo.
    fs::write(&path, b"cambiado a mano").unwrap();
    assert_eq!(migrate_pocketool_links(&rig.engine), 0);
    assert_eq!(fs::read(&path).unwrap(), b"cambiado a mano");
}

#[test]
fn la_migracion_acepta_la_terminal_con_icono_y_deja_intacto_lo_que_no_coincide() {
    let rig = rig();
    let layout = rig.engine.layout();
    fs::write(layout.branded_terminal_exe(), b"yito").unwrap();
    let (yito, ..) = legacy(&rig, "yito.lnk", &layout.branded_terminal_exe(), "a.json");
    // Destino distinto: no es un acceso de MITO.
    let (other, other_data, before) = legacy(
        &rig,
        "otro.lnk",
        &rig.engine.root().join("otro.exe"),
        "b.json",
    );
    let (edited, ..) = legacy(
        &rig,
        "editado.lnk",
        &layout.windows_terminal_exe(),
        "c.json",
    );
    let mut changed = read_link(&edited).unwrap();
    changed.arguments.push_str(" --extra");
    write_link(&edited, &changed).unwrap();
    let edited_bytes = fs::read(&edited).unwrap();
    let other_bytes = fs::read(&other).unwrap();
    assert_eq!(migrate_pocketool_links(&rig.engine), 1);
    assert_eq!(read_link(&yito).unwrap().target, layout.mitow_exe());
    assert_eq!(fs::read(&other).unwrap(), other_bytes);
    assert_eq!(read_link(&other).unwrap(), before);
    assert_eq!(fs::read(&edited).unwrap(), edited_bytes);
    assert_eq!(
        read_json::<Value>(&registries(&rig).join("b.json")).unwrap(),
        other_data
    );
    assert!(
        read_json::<Value>(&registries(&rig).join("c.json"))
            .unwrap()
            .get("launcher")
            .is_none()
    );
}

#[test]
fn un_registro_malo_no_impide_migrar_los_siguientes() {
    let rig = rig();
    let layout = rig.engine.layout();
    let folder = registries(&rig);
    fs::create_dir_all(&folder).unwrap();
    fs::write(folder.join("0-corrupto.json"), b"{").unwrap();
    fs::write(folder.join("1-lista.json"), b"[]").unwrap();
    write_json(&folder.join("2-sin-ruta.json"), &json!({"profile": "one"})).unwrap();
    write_json(
        &folder.join("3-profile-inexistente.json"),
        &json!({"path": rig.desktop.join("x.lnk").display().to_string(), "profile": "nada",
                "package": "tools", "command": "hello.cmd"}),
    )
    .unwrap();
    let (python, python_data, _) = legacy(
        &rig,
        "py.lnk",
        &layout.windows_terminal_exe(),
        "4-pythonw.json",
    );
    let mut marked = python_data.clone();
    marked["launcher"] = json!("pythonw");
    write_json(&folder.join("4-pythonw.json"), &marked).unwrap();
    let (bad_arguments, data, _) = legacy(
        &rig,
        "mal.lnk",
        &layout.windows_terminal_exe(),
        "5-argumentos.json",
    );
    let mut broken = data;
    broken["arguments"] = json!([1]);
    write_json(&folder.join("5-argumentos.json"), &broken).unwrap();
    let (good, ..) = legacy(
        &rig,
        "bien.lnk",
        &layout.windows_terminal_exe(),
        "6-bien.json",
    );
    let python_bytes = fs::read(&python).unwrap();
    let bad_bytes = fs::read(&bad_arguments).unwrap();
    assert_eq!(migrate_pocketool_links(&rig.engine), 1);
    assert_eq!(read_link(&good).unwrap().target, layout.mitow_exe());
    assert_eq!(
        fs::read(&python).unwrap(),
        python_bytes,
        "pythonw es de F11"
    );
    assert_eq!(fs::read(&bad_arguments).unwrap(), bad_bytes);
    assert_eq!(fs::read(folder.join("0-corrupto.json")).unwrap(), b"{");
    // Sin carpeta de registros no hay nada que hacer.
    fs::remove_dir_all(&folder).unwrap();
    assert_eq!(migrate_pocketool_links(&rig.engine), 0);
}

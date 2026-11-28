//! Autoría de paquetes (`AuthoringTests` de `test_pocketool_authoring.py`).

use std::fs;
use std::time::Duration;

use mito_core::MutationLock;
use mito_core::storage::{read_json, write_json};
use mito_engine::Engine;
use mito_engine::pocketools::authoring::{
    Kind, Mode, command_filename, commands, create_package, edit_local_copy, is_repository,
    open_source_with, read_script, register, save_script, source_folder,
};
use mito_engine::pocketools::execution::generated_launcher;
use mito_engine::pocketools::{sources, update};
use serde_json::{Value, json};

use crate::support::{Remote, copy_dir, error_text, fx, git, quiet, read};

#[test]
fn create_live_folder_preserves_git_and_support_files_without_copying() {
    let fx = fx();
    create_package(&fx.engine, "ceniza", "My commands", false, "").unwrap();
    let folder = fx.root().join("pocketools").join("ceniza");
    fs::create_dir_all(folder.join(".git")).unwrap();
    fs::write(folder.join(".git/keep"), "repository data").unwrap();
    fs::create_dir_all(folder.join("support")).unwrap();
    fs::write(folder.join("support/helper.py"), "print(\"test\")").unwrap();
    let saved = fx.save("ceniza", "hello", Kind::Cmd, "echo hello");
    assert_eq!(saved.publish_error, None);
    update(&fx.engine, "ceniza", &quiet, None).unwrap();
    assert_eq!(
        sources(fx.engine.layout()).unwrap().get("ceniza"),
        Some("pocketools/ceniza")
    );
    assert_eq!(source_folder(&fx.engine, "ceniza").unwrap(), folder);
    assert_eq!(read(&folder.join(".git/keep")), "repository data");
    assert!(folder.join("support/helper.py").is_file());
    // Una carpeta viva nunca se copia a sí misma: no hay copia aparte ni staging.
    assert_eq!(
        fs::read_dir(fx.root().join("core/staging"))
            .unwrap()
            .count(),
        0
    );
    assert!(create_package(&fx.engine, "ceniza", "Duplicate", false, "").is_err());
}

#[test]
fn live_source_remains_portable_after_moving_mito() {
    let fx = fx();
    create_package(&fx.engine, "ceniza", "Portable", false, "").unwrap();
    let moved = fx.base.join("moved-mito");
    copy_dir(fx.root(), &moved);
    let engine = Engine::new(&moved);
    assert_eq!(
        source_folder(&engine, "ceniza").unwrap(),
        moved.join("pocketools").join("ceniza")
    );
    for value in ["pocketools/other", "pocketools/../core", "relative-folder"] {
        fs::write(
            moved.join("config.properties"),
            format!("pocketool.ceniza={value}"),
        )
        .unwrap();
        assert!(sources(engine.layout()).is_err(), "{value}");
    }
}

#[test]
fn create_reuses_only_empty_unregistered_folders() {
    let fx = fx();
    let folder = fx.root().join("pocketools").join("ceniza");
    fs::create_dir_all(&folder).unwrap();
    create_package(&fx.engine, "ceniza", "Empty folder", false, "").unwrap();
    let other = fx.root().join("pocketools").join("other");
    fs::create_dir_all(&other).unwrap();
    fs::write(other.join("keep.txt"), "existing data").unwrap();
    assert_eq!(
        error_text(create_package(&fx.engine, "other", "Not empty", false, "")),
        "La carpeta ya contiene archivos. Usa Comandos si el paquete está registrado o elige otro nombre."
    );
    assert_eq!(read(&other.join("keep.txt")), "existing data");
}

#[test]
fn live_powershell_edit_rename_and_change_type_clean_only_generated_wrappers() {
    let fx = fx();
    create_package(&fx.engine, "tools", "Live scripts", false, "").unwrap();
    let folder = fx.root().join("pocketools").join("tools");
    let saved = fx.save("tools", "hello", Kind::Ps1, "Write-Host first");
    assert_eq!(commands(&folder), ["hello.ps1"]);
    assert!(generated_launcher(&folder.join("hello.cmd")));
    let saved = fx.resave(
        "tools",
        "hello",
        Kind::Ps1,
        "Write-Host second",
        "hello.ps1",
        &saved.revision,
    );
    let saved = fx.resave(
        "tools",
        "renamed",
        Kind::Ps1,
        "Write-Host renamed",
        "hello.ps1",
        &saved.revision,
    );
    assert!(!folder.join("hello.cmd").exists());
    assert!(generated_launcher(&folder.join("renamed.cmd")));
    fx.resave(
        "tools",
        "renamed",
        Kind::Cmd,
        "echo cmd",
        "renamed.ps1",
        &saved.revision,
    );
    assert!(!folder.join("renamed.ps1").exists());
    assert_eq!(read(&folder.join("renamed.cmd")), "echo cmd");
    let saved = fx.save("tools", "custom", Kind::Ps1, "Write-Host custom");
    let launcher = folder.join("custom.cmd");
    let mut content = fs::read(&launcher).unwrap();
    content.extend(b"rem User modification\r\n");
    fs::write(&launcher, &content).unwrap();
    fx.resave(
        "tools",
        "moved",
        Kind::Ps1,
        "Write-Host moved",
        "custom.ps1",
        &saved.revision,
    );
    assert_eq!(fs::read(&launcher).unwrap(), content);
    assert!(!folder.join("custom.ps1").exists());
    assert!(folder.join("moved.ps1").exists());
}

#[test]
fn edit_remote_copy_keeps_local_files_and_attaches_history() {
    require_git!();
    let fx = fx();
    let remote = Remote::start(&fx.base);
    let url = remote.with_files(
        "tools",
        &[
            ("pocketool.json", r#"{"info": "Remote tools"}"#),
            ("hello.cmd", "echo remote version"),
        ],
    );
    fx.config(&format!("pocketool.tools={url}\n"));
    let folder = fx.root().join("pocketools").join("tools");
    fs::create_dir_all(&folder).unwrap();
    write_json(
        &folder.join("pocketool.json"),
        &json!({"info": "My installed tools"}),
    )
    .unwrap();
    fs::write(folder.join("hello.cmd"), "echo local changes").unwrap();
    fs::write(folder.join("support.txt"), "keep").unwrap();

    assert_eq!(edit_local_copy(&fx.engine, "tools").unwrap(), folder);

    assert_eq!(read(&folder.join("hello.cmd")), "echo local changes");
    assert_eq!(read(&folder.join("support.txt")), "keep");
    assert!(is_repository(&folder));
    assert_eq!(
        git(&folder, &["rev-parse", "HEAD"]),
        git(&remote.bare("tools"), &["rev-parse", "main"])
    );
    assert_eq!(
        sources(fx.engine.layout()).unwrap().get("tools"),
        Some("pocketools/tools")
    );
    // Una configuración antigua o restaurada no puede sobrescribir este repositorio.
    fx.config(&format!("pocketool.tools={url}\n"));
    assert!(error_text(update(&fx.engine, "tools", &quiet, None)).contains("repositorio local"));
    assert_eq!(read(&folder.join("hello.cmd")), "echo local changes");
}

#[test]
fn edit_remote_copy_without_installed_copy_adopts_the_clone() {
    require_git!();
    let fx = fx();
    let remote = Remote::start(&fx.base);
    let url = remote.with_files(
        "tools",
        &[
            ("pocketool.json", r#"{"info": "Remote tools"}"#),
            ("hello.cmd", "echo remote"),
        ],
    );
    fx.config(&format!("pocketool.tools={url}\n"));
    let folder = edit_local_copy(&fx.engine, "tools").unwrap();
    assert_eq!(read(&folder.join("hello.cmd")), "echo remote");
    assert!(is_repository(&folder));
    // El paquete se edita ahora desde su carpeta viva.
    let saved = fx.save("tools", "new", Kind::Cmd, "echo new");
    assert_eq!(saved.publish_error, None);
    assert_eq!(commands(&folder), ["hello.cmd", "new.cmd"]);
    // Sin sobrantes de staging.
    assert_eq!(
        fs::read_dir(fx.root().join("core/staging"))
            .unwrap()
            .count(),
        0
    );
}

#[test]
fn create_edit_and_publish_preserve_support_files_and_never_execute() {
    let fx = fx();
    fx.create();
    fs::create_dir_all(fx.folder.join("support")).unwrap();
    fs::write(
        fx.folder.join("support/task.py"),
        "raise RuntimeError(\"do not execute\")",
    )
    .unwrap();
    // Si guardar ejecutara el script, crearía este archivo.
    let marker = fx.base.join("executed.txt");
    let text = format!("@echo off\r\necho first > \"{}\"\r\n", marker.display());
    let first = fx.save("tools", "hello", Kind::Cmd, &text);
    assert_eq!(first.publish_error, None);
    let (content, revision) = read_script(&fx.engine, "tools", "hello.cmd").unwrap();
    assert_eq!(content, text.replace("\r\n", "\n"));
    assert_eq!(revision, first.revision);
    fx.resave(
        "tools",
        "hello",
        Kind::Cmd,
        "@echo off\necho second\n",
        "hello.cmd",
        &revision,
    );
    let installed = fx.root().join("pocketools").join("tools");
    assert!(read(&installed.join("hello.cmd")).contains("second"));
    assert_eq!(
        fs::read(installed.join("support/task.py")).unwrap(),
        fs::read(fx.folder.join("support/task.py")).unwrap()
    );
    assert_eq!(
        sources(fx.engine.layout()).unwrap().get("tools"),
        Some(fx.folder.display().to_string().as_str())
    );
    assert!(!marker.exists());
}

#[test]
fn external_edit_conflict_and_no_silent_overwrite() {
    let fx = fx();
    fx.create();
    let saved = fx.save("tools", "hello", Kind::Cmd, "echo original");
    fs::write(fx.folder.join("hello.cmd"), "echo external").unwrap();
    let error = save_script(
        &fx.engine,
        "tools",
        "hello",
        Kind::Cmd,
        "echo lost",
        Some("hello.cmd"),
        Some(&saved.revision),
        None,
    );
    assert!(error_text(error).contains("fuera del editor"));
    assert_eq!(read(&fx.folder.join("hello.cmd")), "echo external");
    for (name, kind) in [("HELLO", Kind::Cmd), ("hello", Kind::Ps1)] {
        let error = save_script(
            &fx.engine,
            "tools",
            name,
            kind,
            "echo collision",
            None,
            None,
            None,
        );
        assert!(
            error_text(error).starts_with("Ya existe el comando"),
            "{name}"
        );
    }
    // Guardar un original sin revisión es también un conflicto (D4 del contrato).
    let error = save_script(
        &fx.engine,
        "tools",
        "hello",
        Kind::Cmd,
        "echo x",
        Some("hello.cmd"),
        None,
        None,
    );
    assert!(error_text(error).contains("fuera del editor"));
}

#[test]
fn rename_type_and_powershell_launcher_are_derived_only() {
    let fx = fx();
    fx.create();
    let saved = fx.save("tools", "hello", Kind::Cmd, "echo test");
    fx.resave(
        "tools",
        "renamed",
        Kind::Ps1,
        "Write-Host \"áéí\"\n",
        "hello.cmd",
        &saved.revision,
    );
    assert!(!fx.folder.join("hello.cmd").exists());
    assert!(!fx.folder.join("renamed.cmd").exists());
    assert!(
        fs::read(fx.folder.join("renamed.ps1"))
            .unwrap()
            .starts_with(b"\xef\xbb\xbf")
    );
    assert_eq!(
        fs::read(fx.folder.join("renamed.ps1")).unwrap()[3..],
        "Write-Host \"áéí\"\r\n".as_bytes()[..]
    );
    let installed = fx.root().join("pocketools").join("tools");
    assert!(!installed.join("hello.cmd").exists());
    let launcher = read(&installed.join("renamed.cmd"));
    assert!(launcher.contains("%~dp0renamed.ps1"));
    assert!(launcher.contains("%*"));
    fs::write(fx.folder.join("renamed.cmd"), "echo custom wrapper").unwrap();
    update(&fx.engine, "tools", &quiet, None).unwrap();
    assert_eq!(read(&installed.join("renamed.cmd")), "echo custom wrapper");
}

#[test]
fn failed_publication_keeps_saved_source_and_previous_install() {
    let fx = fx();
    fx.create();
    fx.save("tools", "hello", Kind::Cmd, "echo old");
    let (_, revision) = read_script(&fx.engine, "tools", "hello.cmd").unwrap();
    // Otra instancia modificando MITO hace fallar la publicación.
    let busy = MutationLock::mutation(fx.engine.layout(), Duration::ZERO).unwrap();
    let result = fx.resave(
        "tools",
        "hello",
        Kind::Cmd,
        "echo new",
        "hello.cmd",
        &revision,
    );
    drop(busy);
    assert_eq!(
        result.publish_error.as_deref(),
        Some("Otra instancia está modificando MITO. Espera a que termine.")
    );
    assert_eq!(read(&fx.folder.join("hello.cmd")), "echo new");
    assert_eq!(
        read(&fx.root().join("pocketools/tools/hello.cmd")),
        "echo old"
    );
}

#[test]
fn reconfigured_source_does_not_receive_a_stale_editor_save() {
    let fx = fx();
    fx.create();
    let alternative = fx.base.join("alternative");
    fs::create_dir_all(&alternative).unwrap();
    write_json(
        &alternative.join("pocketool.json"),
        &json!({"info": "Alternative"}),
    )
    .unwrap();
    fx.config(&format!("pocketool.tools={}\n", alternative.display()));
    let error = save_script(
        &fx.engine,
        "tools",
        "hello",
        Kind::Cmd,
        "echo wrong source",
        None,
        None,
        Some(&fx.folder),
    );
    assert!(error_text(error).contains("configuración cambió"));
    assert!(!alternative.join("hello.cmd").exists());
    let error = update(
        &fx.engine,
        "tools",
        &quiet,
        Some(&fx.folder.display().to_string()),
    );
    assert!(error_text(error).contains("configuración cambió"));
}

#[test]
fn names_reserved_paths_and_existing_metadata() {
    let fx = fx();
    for name in [
        "CON",
        "nul",
        "COM1",
        "../bad",
        "two words",
        "a.cmd",
        "a&b",
        "-option",
        "",
    ] {
        assert!(command_filename(name, Kind::Cmd).is_err(), "{name}");
    }
    for folder in [
        fx.root().to_path_buf(),
        fx.root().join("pocketools").join("unsafe"),
        fx.root().join("core").join("source"),
        fx.base.join(".git").join("source"),
    ] {
        let result = register(&fx.engine, "invalid", &folder, "Bad", Mode::New, "", None);
        assert!(result.is_err(), "{}", folder.display());
    }
    fs::create_dir_all(&fx.folder).unwrap();
    write_json(
        &fx.folder.join("pocketool.json"),
        &json!({"info": "Preserved", "extra": ["keep"]}),
    )
    .unwrap();
    register(
        &fx.engine,
        "tools",
        &fx.folder,
        "Replacement",
        Mode::Existing,
        "",
        None,
    )
    .unwrap();
    let marker: Value = read_json(&fx.folder.join("pocketool.json")).unwrap();
    assert_eq!(marker, json!({"info": "Preserved", "extra": ["keep"]}));
    let error = register(
        &fx.engine,
        "other",
        &fx.folder,
        "Duplicate",
        Mode::Existing,
        "",
        None,
    );
    assert_eq!(
        error_text(error),
        "Esta carpeta ya pertenece al paquete tools."
    );
    // Sin sensibilidad a mayúsculas, como Windows.
    let upper = std::path::PathBuf::from(fx.folder.display().to_string().to_uppercase());
    let error = register(
        &fx.engine,
        "third",
        &upper,
        "Duplicate",
        Mode::Existing,
        "",
        None,
    );
    assert_eq!(
        error_text(error),
        "Esta carpeta ya pertenece al paquete tools."
    );
}

#[test]
fn linked_sources_and_scripts_are_rejected() {
    let fx = fx();
    fx.create();
    let link = fx.base.join("linked");
    mito_win::links::create_junction(&fx.folder, &link).unwrap();
    let result = register(&fx.engine, "linked", &link, "Bad", Mode::Existing, "", None);
    mito_win::links::remove_junction(&link).unwrap();
    assert!(error_text(result).contains("enlaces"));
}

#[test]
fn registering_validates_description_mode_and_existing_folders() {
    let fx = fx();
    assert_eq!(
        error_text(register(
            &fx.engine,
            "tools",
            &fx.folder,
            "  ",
            Mode::New,
            "",
            None
        )),
        "Introduce una descripción para el paquete."
    );
    assert_eq!(
        error_text(register(
            &fx.engine,
            "tools",
            &fx.folder,
            "x",
            Mode::Existing,
            "",
            None
        )),
        "Selecciona una carpeta existente"
    );
    fs::create_dir_all(&fx.folder).unwrap();
    assert_eq!(
        error_text(register(
            &fx.engine,
            "tools",
            &fx.folder,
            "x",
            Mode::New,
            "",
            None
        )),
        "La carpeta ya existe. Elige usar una carpeta existente."
    );
    assert_eq!(
        error_text(register(
            &fx.engine,
            "tools",
            std::path::Path::new("relative"),
            "x",
            Mode::New,
            "",
            None
        )),
        "Selecciona una carpeta con ruta absoluta."
    );
    // Una carpeta dentro de pocketools con otro nombre.
    assert_eq!(
        error_text(register(
            &fx.engine,
            "tools",
            &fx.root().join("pocketools").join("other"),
            "x",
            Mode::New,
            "",
            None
        )),
        "La carpeta local debe coincidir con el nombre del paquete."
    );
    // `replace_source` que ya no coincide con la configuración.
    assert_eq!(
        error_text(register(
            &fx.engine,
            "tools",
            &fx.folder,
            "x",
            Mode::Existing,
            "",
            Some("https://example.org/a.git")
        )),
        "La configuración cambió fuera del diálogo. Ciérralo y vuelve a abrirlo."
    );
    assert!(Mode::parse("other").is_err());
}

#[test]
fn reading_scripts_reports_missing_large_and_non_utf8_files() {
    let fx = fx();
    fx.create();
    assert_eq!(
        error_text(read_script(&fx.engine, "tools", "missing.cmd")),
        "No existe missing.cmd"
    );
    fs::write(fx.folder.join("big.cmd"), vec![b'a'; 1024 * 1024 + 1]).unwrap();
    assert_eq!(
        error_text(read_script(&fx.engine, "tools", "big.cmd")),
        "El editor admite scripts de hasta 1 MiB."
    );
    fs::write(fx.folder.join("ansi.cmd"), b"echo \xe1").unwrap();
    assert!(
        error_text(read_script(&fx.engine, "tools", "ansi.cmd"))
            .starts_with("El editor requiere UTF-8")
    );
    fs::write(fx.folder.join("bom.ps1"), b"\xEF\xBB\xBFa\r\nb\rc").unwrap();
    let (text, revision) = read_script(&fx.engine, "tools", "bom.ps1").unwrap();
    assert_eq!(text, "a\nb\nc");
    assert_eq!(revision.len(), 64);
    assert!(read_script(&fx.engine, "tools", "../x.cmd").is_err());
    // El límite es de bytes tras codificar: 1 MiB exacto se acepta.
    let exact = "a".repeat(1024 * 1024);
    save_script(
        &fx.engine,
        "tools",
        "exact",
        Kind::Cmd,
        &exact,
        None,
        None,
        None,
    )
    .unwrap();
    let too_big = "a".repeat(1024 * 1024 + 1);
    assert_eq!(
        error_text(save_script(
            &fx.engine,
            "tools",
            "toobig",
            Kind::Cmd,
            &too_big,
            None,
            None,
            None
        )),
        "El editor admite scripts de hasta 1 MiB."
    );
    for text in ["", "  \n", "a\0b"] {
        assert_eq!(
            error_text(save_script(
                &fx.engine,
                "tools",
                "x",
                Kind::Cmd,
                text,
                None,
                None,
                None
            )),
            "Introduce el contenido del script, sin caracteres nulos."
        );
    }
}

#[test]
fn saved_scripts_use_crlf_and_leave_no_temporary_files() {
    let fx = fx();
    fx.create();
    fx.save("tools", "crlf", Kind::Cmd, "a\nb\r\nc\rd");
    assert_eq!(
        fs::read(fx.folder.join("crlf.cmd")).unwrap(),
        b"a\r\nb\r\nc\r\nd"
    );
    let leftovers: Vec<_> = fs::read_dir(&fx.folder)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|n| n.starts_with(".mito-"))
        .collect();
    assert!(leftovers.is_empty(), "{leftovers:?}");
}

#[test]
fn commands_hide_generated_launchers_and_support_files() {
    let fx = fx();
    create_package(&fx.engine, "tools", "Tools", false, "").unwrap();
    let folder = fx.root().join("pocketools").join("tools");
    fx.save("tools", "Beta", Kind::Ps1, "x");
    fx.save("tools", "alpha", Kind::Cmd, "x");
    fs::create_dir_all(folder.join("support")).unwrap();
    fs::write(folder.join("support/x.cmd"), "x").unwrap();
    fs::write(folder.join("notes.txt"), "x").unwrap();
    assert_eq!(commands(&folder), ["alpha.cmd", "Beta.ps1"]);
    assert!(commands(&folder.join("missing")).is_empty());
}

#[test]
fn open_source_hands_the_working_folder_to_the_opener() {
    let fx = fx();
    fx.create();
    let opened = std::cell::RefCell::new(None);
    open_source_with(&fx.engine, "tools", |folder| {
        *opened.borrow_mut() = Some(folder.to_path_buf());
        Ok(())
    })
    .unwrap();
    assert_eq!(opened.into_inner(), Some(fx.folder.clone()));
    let error = open_source_with(&fx.engine, "tools", |_| {
        Err(std::io::Error::other("sin explorador"))
    });
    assert!(error_text(error).contains("sin explorador"));
    assert!(open_source_with(&fx.engine, "nothing", |_| Ok(())).is_err());
}

#[test]
fn creating_a_git_package_initializes_the_repository_with_origin() {
    require_git!();
    let fx = fx();
    fx.config("");
    create_package(
        &fx.engine,
        "tools",
        "With git",
        true,
        "https://example.org/tools.git",
    )
    .unwrap();
    let folder = fx.root().join("pocketools").join("tools");
    assert!(is_repository(&folder));
    assert_eq!(
        git(&folder, &["remote", "get-url", "origin"]),
        "https://example.org/tools.git"
    );
    // Reutilizar una carpeta vacía con Git la inicializa (`init`).
    let empty = fx.root().join("pocketools").join("empty");
    fs::create_dir_all(&empty).unwrap();
    create_package(&fx.engine, "empty", "Empty", true, "").unwrap();
    assert!(is_repository(&empty));
    // Un origen distinto al configurado se rechaza.
    let other = fx.base.join("other");
    fs::create_dir_all(&other).unwrap();
    git(&other, &["init", "--initial-branch=main", "."]);
    git(
        &other,
        &["remote", "add", "origin", "https://example.org/one.git"],
    );
    let error = register(
        &fx.engine,
        "other",
        &other,
        "Other",
        Mode::Existing,
        "https://example.org/two.git",
        None,
    );
    assert_eq!(
        error_text(error),
        "La URL no coincide con origin. Cambia el remoto desde Git."
    );
}

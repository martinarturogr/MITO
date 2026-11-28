//! Ciclo completo contra un repositorio Git local servido por HTTP (criterio 2 de
//! `pocketools_api.md`, hasta donde llega el motor): crear con Git, guardar comandos,
//! revisar, commit y push, registrar en otra instancia con `clone`, sincronizar un
//! consumidor por URL y ejecutar un `.cmd` y un `.ps1` en el contexto de un profile.

use std::fs;
use std::path::Path;

use mito_engine::Extensions;
use mito_engine::pocketools::authoring::{Kind, Mode, create_package, register};
use mito_engine::pocketools::execution::{execute, generated_launcher};
use mito_engine::pocketools::git::{commit, repository, review};
use mito_engine::pocketools::{paths, update};

use crate::support::{Fx, Real, Remote, fx_with, git, quiet};

const CMD: &str = "@echo off\r\n> \"%MITO_WORKSPACE%\\cmd.txt\" echo %MITO_PROFILE%:%1\r\n";
const PS1: &str = "Set-Content -Path (Join-Path $env:MITO_WORKSPACE 'ps1.txt') -Value \"${env:MITO_PROFILE}:$($args[0])\"\r\n";

fn instance() -> Fx {
    let fx = fx_with(Extensions {
        jobs: Box::new(Real),
        ..Extensions::default()
    });
    fx.profile("one", &[]);
    fx
}

/// Ejecuta ambos comandos en el profile `one` y comprueba lo que escriben.
fn run_both(fx: &Fx, tag: &str) {
    let workspace = fx.root().join("workspaces").join("one");
    let argument = [tag.to_owned()];
    assert_eq!(
        execute(&fx.engine, "one", "tools", "hello.cmd", &argument).unwrap(),
        0
    );
    assert_eq!(
        execute(&fx.engine, "one", "tools", "run.ps1", &argument).unwrap(),
        0
    );
    let text = |name: &str| {
        fs::read_to_string(workspace.join(name))
            .unwrap()
            .trim()
            .to_owned()
    };
    assert_eq!(text("cmd.txt"), format!("one:{tag}"));
    assert_eq!(text("ps1.txt"), format!("one:{tag}"));
}

fn selected(paths: &[&str]) -> Vec<String> {
    paths.iter().map(|p| (*p).to_owned()).collect()
}

#[test]
fn full_cycle_create_commit_push_clone_update_and_execute() {
    require_git!();
    let author = instance();
    author.config("");
    let remote = Remote::start(&author.base);
    let url = remote.empty("tools");

    // 1. Crear el paquete con Git y su remoto, guardar un `.cmd` y un `.ps1`.
    create_package(&author.engine, "tools", "Cycle tools", true, &url).unwrap();
    let folder = author.root().join("pocketools").join("tools");
    let repo = repository(&author.engine, &folder).unwrap();
    repo.run(&["config", "user.name", "Pocketool test"], false)
        .unwrap();
    repo.run(
        &["config", "user.email", "pocketool@example.invalid"],
        false,
    )
    .unwrap();
    let first = author.save("tools", "hello", Kind::Cmd, CMD);
    assert_eq!(first.publish_error, None);
    assert_eq!(
        author.save("tools", "run", Kind::Ps1, PS1).publish_error,
        None
    );
    assert!(generated_launcher(&folder.join("run.cmd")));
    run_both(&author, "author");

    // 2. Revisar, commit y push. El lanzador generado no se versiona.
    let reviewed = review(&author.engine, &folder).unwrap();
    assert_eq!(reviewed.url, url);
    let names: Vec<&str> = reviewed.changes.iter().map(|c| c.path.as_str()).collect();
    assert_eq!(names, ["hello.cmd", "pocketool.json", "run.cmd", "run.ps1"]);
    let result = commit(
        &author.engine,
        &folder,
        &reviewed,
        &selected(&["hello.cmd", "pocketool.json", "run.ps1"]),
        "Primera versión",
        &url,
        true,
    )
    .unwrap();
    assert!(result.committed && result.pushed, "{result:?}");
    assert_eq!(
        git(&remote.bare("tools"), &["ls-tree", "--name-only", "main"])
            .lines()
            .collect::<Vec<_>>(),
        ["hello.cmd", "pocketool.json", "run.ps1"]
    );

    // 3. Otra instancia registra el paquete con `clone` (carpeta viva con historial).
    let cloned = instance();
    cloned.config("");
    let target: &Path = &cloned.root().join("pocketools").join("tools");
    register(&cloned.engine, "tools", target, "", Mode::Clone, &url, None).unwrap();
    assert!(target.join(".git").is_dir());
    assert_eq!(paths(cloned.engine.layout()), vec![target.to_path_buf()]);
    assert!(generated_launcher(&target.join("run.cmd")));
    run_both(&cloned, "clone");
    // Y está al día con el remoto.
    let state = review(&cloned.engine, target).unwrap();
    assert_eq!(
        state.head,
        git(&remote.bare("tools"), &["rev-parse", "main"])
    );
    assert_eq!(state.url, url);

    // 4. Un consumidor por URL sincroniza la copia validada y ejecuta.
    let consumer = instance();
    consumer.config(&format!("pocketool.tools={url}\n"));
    assert_eq!(
        update(&consumer.engine, "tools", &quiet, None).unwrap(),
        "Cycle tools"
    );
    let installed = consumer.root().join("pocketools").join("tools");
    assert!(!installed.join(".git").exists());
    assert!(generated_launcher(&installed.join("run.cmd")));
    run_both(&consumer, "consumer");

    // 5. Una nueva versión del autor llega al consumidor al volver a sincronizar.
    let saved = author.resave(
        "tools",
        "hello",
        Kind::Cmd,
        &format!("{CMD}rem v2\r\n"),
        "hello.cmd",
        &first.revision,
    );
    assert_eq!(saved.publish_error, None);
    let reviewed = review(&author.engine, &folder).unwrap();
    commit(
        &author.engine,
        &folder,
        &reviewed,
        &selected(&["hello.cmd"]),
        "Segunda versión",
        &url,
        true,
    )
    .unwrap();
    update(&consumer.engine, "tools", &quiet, None).unwrap();
    assert!(
        fs::read_to_string(installed.join("hello.cmd"))
            .unwrap()
            .contains("rem v2")
    );
}

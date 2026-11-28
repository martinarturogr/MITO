//! Git del autor (`GitAuthoringTests` y `CloneTests` de `test_pocketool_authoring.py`).

use std::fs;
use std::path::Path;

use mito_engine::pocketools::git::{
    CommitResult, Git, Review, clone, commit, file_stamp, initialize, repository, review,
};

use crate::support::{Fx, Remote, error_text, fx, git, read};

const PUSH_URL: &str = "http://127.0.0.1:9/tools.git";

/// `GitAuthoringTests.setUp`: repositorio `base/repo` con identidad de prueba.
struct Repo {
    fx: Fx,
    folder: std::path::PathBuf,
    git: Git,
}

fn repo() -> Repo {
    let fx = fx();
    fx.config("");
    let folder = fx.base.join("repo");
    fs::create_dir_all(&folder).unwrap();
    initialize(&fx.engine, &folder, "").unwrap();
    let git = repository(&fx.engine, &folder).unwrap();
    git.run(&["config", "user.name", "Pocketool test"], false)
        .unwrap();
    git.run(
        &["config", "user.email", "pocketool@example.invalid"],
        false,
    )
    .unwrap();
    Repo { fx, folder, git }
}

impl Repo {
    fn write(&self, relative: &str, content: &str) {
        let path = self.folder.join(relative);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, content).unwrap();
    }

    fn snapshot(&self) -> Review {
        review(&self.fx.engine, &self.folder).unwrap()
    }

    fn commit(&self, selected: &[&str], push: bool) -> mito_engine::Result<CommitResult> {
        let selected: Vec<String> = selected.iter().map(|s| (*s).to_owned()).collect();
        commit(
            &self.fx.engine,
            &self.folder,
            &self.snapshot(),
            &selected,
            "Test change",
            if push { PUSH_URL } else { "" },
            push,
        )
    }

    fn text(&self, arguments: &[&str]) -> String {
        self.git.text(arguments).unwrap()
    }

    fn head(&self) -> String {
        String::from_utf8(
            self.git
                .run(&["rev-parse", "--verify", "--quiet", "HEAD"], true)
                .unwrap(),
        )
        .unwrap()
        .trim()
        .to_owned()
    }
}

#[test]
fn only_selected_files_committed_other_staged_content_preserved() {
    require_git!();
    let repo = repo();
    repo.write("selected.cmd", "echo selected");
    repo.write("unrelated.txt", "staged unrelated");
    repo.git.run(&["add", "unrelated.txt"], false).unwrap();
    let result = repo.commit(&["selected.cmd"], false).unwrap();
    assert_eq!(
        result,
        CommitResult {
            committed: true,
            pushed: false,
            push_error: None
        }
    );
    assert_eq!(
        repo.text(&["ls-tree", "--name-only", "HEAD"]),
        "selected.cmd"
    );
    assert!(
        repo.text(&["diff", "--cached", "--name-only"])
            .contains("unrelated.txt")
    );
    repo.write("selected.cmd", "echo edited");
    repo.commit(&["selected.cmd"], false).unwrap();
    assert_eq!(repo.text(&["show", "HEAD:selected.cmd"]), "echo edited");
    assert!(
        repo.text(&["diff", "--cached", "--name-only"])
            .contains("unrelated.txt")
    );
}

#[test]
fn external_changes_invalidate_review() {
    require_git!();
    let repo = repo();
    repo.write("hello.cmd", "echo first");
    let reviewed = repo.snapshot();
    repo.write("hello.cmd", "echo changed");
    let error = commit(
        &repo.fx.engine,
        &repo.folder,
        &reviewed,
        &["hello.cmd".to_owned()],
        "Stale",
        "",
        false,
    );
    assert!(error_text(error).contains("cambió"));
    assert_eq!(repo.head(), "");
}

#[test]
fn push_failure_preserves_commit_and_retry_does_not_commit_again() {
    require_git!();
    let repo = repo();
    repo.write("hello.cmd", "echo first");
    let result = repo.commit(&["hello.cmd"], true).unwrap();
    assert!(result.committed);
    assert!(!result.pushed);
    assert!(result.push_error.is_some_and(|e| e.starts_with("Git: ")));
    let saved = repo.head();
    assert_eq!(saved.len(), 40);
    let retry = commit(
        &repo.fx.engine,
        &repo.folder,
        &repo.snapshot(),
        &[],
        "Retry",
        PUSH_URL,
        true,
    )
    .unwrap();
    assert!(!retry.committed);
    assert!(retry.push_error.is_some());
    assert_eq!(repo.head(), saved);
}

#[test]
fn hooks_and_filters_are_not_executed() {
    require_git!();
    let repo = repo();
    repo.git
        .run(
            &["config", "filter.bad.clean", "command-that-must-not-run"],
            false,
        )
        .unwrap();
    repo.git
        .run(&["config", "filter.bad.required", "true"], false)
        .unwrap();
    repo.write(".gitattributes", "*.cmd filter=bad\n");
    fs::create_dir_all(repo.folder.join(".git/hooks")).unwrap();
    fs::write(
        repo.folder.join(".git/hooks/pre-commit"),
        "#!/bin/sh\nexit 91\n",
    )
    .unwrap();
    repo.write("hello.cmd", "echo hello");
    repo.commit(&["hello.cmd", ".gitattributes"], false)
        .unwrap();
    assert_eq!(repo.text(&["show", "HEAD:hello.cmd"]), "echo hello");
}

#[test]
fn deletion_and_support_files_are_explicit() {
    require_git!();
    let repo = repo();
    repo.write("old.cmd", "echo old");
    repo.commit(&["old.cmd"], false).unwrap();
    fs::remove_file(repo.folder.join("old.cmd")).unwrap();
    repo.write("support/data.txt", "support");
    let reviewed = repo.snapshot();
    assert_eq!(reviewed.changes.len(), 2);
    assert_eq!(reviewed.changes[0].path, "old.cmd");
    assert_eq!(reviewed.changes[0].status, " D");
    assert_eq!(reviewed.changes[0].stamp, None);
    repo.commit(&["old.cmd", "support/data.txt"], false)
        .unwrap();
    assert_eq!(
        repo.text(&["ls-tree", "-r", "--name-only", "HEAD"]),
        "support/data.txt"
    );
}

#[test]
fn clone_materializes_blobs_without_checkout_and_retains_git() {
    require_git!();
    let fx = fx();
    fx.config("");
    let remote = Remote::start(&fx.base);
    let url = remote.with_files(
        "tools",
        &[("hello.cmd", "echo hello\n"), ("support/data.txt", "data")],
    );
    let destination = fx.base.join("work");
    clone(&fx.engine, &url, &destination).unwrap();
    assert!(destination.join(".git").is_dir());
    assert_eq!(
        fs::read(destination.join("hello.cmd")).unwrap(),
        b"echo hello\n"
    );
    assert_eq!(read(&destination.join("support/data.txt")), "data");
    // Historial completo, índice listo y árbol limpio.
    let git = repository(&fx.engine, &destination).unwrap();
    assert_eq!(git.text(&["log", "--format=%s"]).unwrap(), "Semilla");
    assert!(review(&fx.engine, &destination).unwrap().changes.is_empty());
    assert_eq!(review(&fx.engine, &destination).unwrap().url, url);
    // El clon no deja carpetas temporales.
    let names: Vec<_> = fs::read_dir(&fx.base)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert!(
        !names.iter().any(|n| n.starts_with(".mito-clone-")),
        "{names:?}"
    );
}

#[test]
fn clone_rejects_symlinks_without_publishing_destination() {
    require_git!();
    let fx = fx();
    fx.config("");
    let remote = Remote::start(&fx.base);
    let url = remote.empty("linked");
    let work = fx.base.join("linked-work");
    fs::create_dir_all(&work).unwrap();
    git(&work, &["init", "--initial-branch=main", "."]);
    fs::write(work.join("target.txt"), "target").unwrap();
    let oid = git(&work, &["hash-object", "-w", "target.txt"]);
    git(
        &work,
        &[
            "update-index",
            "--add",
            "--cacheinfo",
            &format!("120000,{oid},link"),
        ],
    );
    git(&work, &["commit", "-m", "Enlace"]);
    git(
        &work,
        &[
            "push",
            &remote.bare("linked").display().to_string(),
            "HEAD:refs/heads/main",
        ],
    );
    let destination = fx.base.join("work");
    let error = error_text(clone(&fx.engine, &url, &destination));
    assert_eq!(
        error,
        "La pocketool contiene enlaces o submódulos no admitidos."
    );
    assert!(!destination.exists());
}

#[test]
fn clone_of_an_empty_remote_is_a_valid_empty_repository() {
    require_git!();
    let fx = fx();
    fx.config("");
    let remote = Remote::start(&fx.base);
    let url = remote.empty("empty");
    let destination = fx.base.join("work");
    clone(&fx.engine, &url, &destination).unwrap();
    assert!(destination.join(".git").is_dir());
    let reviewed = review(&fx.engine, &destination).unwrap();
    assert_eq!(reviewed.head, "");
    assert!(reviewed.changes.is_empty());
}

#[test]
fn clone_validates_url_and_destination_before_running_git() {
    let fx = fx();
    fx.config("");
    assert_eq!(
        error_text(clone(
            &fx.engine,
            "https://user:pw@example.org/a.git",
            &fx.base.join("w")
        )),
        "Configura una URL HTTP/HTTPS sin credenciales"
    );
    assert_eq!(
        error_text(clone(&fx.engine, "https://example.org/a.git", &fx.base)),
        "Para clonar, elige una carpeta que todavía no exista."
    );
    assert_eq!(
        error_text(initialize(&fx.engine, &fx.base, "file:///x")),
        "Configura una URL HTTP/HTTPS sin credenciales"
    );
}

#[test]
fn push_to_the_reviewed_url_updates_the_remote_and_never_changes_origin() {
    require_git!();
    let repo = repo();
    let remote = Remote::start(&repo.fx.base);
    let url = remote.empty("tools");
    repo.write("hello.cmd", "echo hello");
    let result = commit(
        &repo.fx.engine,
        &repo.folder,
        &repo.snapshot(),
        &["hello.cmd".to_owned()],
        "Primer commit",
        &url,
        true,
    )
    .unwrap();
    assert_eq!(
        result,
        CommitResult {
            committed: true,
            pushed: true,
            push_error: None
        }
    );
    assert_eq!(
        git(&remote.bare("tools"), &["show", "main:hello.cmd"]),
        "echo hello"
    );
    assert_eq!(repo.snapshot().url, url);
    // Un `origin` existente no se cambia por otra URL.
    repo.write("other.cmd", "echo other");
    let error = commit(
        &repo.fx.engine,
        &repo.folder,
        &repo.snapshot(),
        &["other.cmd".to_owned()],
        "Otro",
        "https://example.org/other.git",
        false,
    );
    assert_eq!(
        error_text(error),
        "La URL no coincide con origin. Cambia el remoto desde Git."
    );
}

#[test]
fn commit_validates_message_and_selection_before_touching_git() {
    require_git!();
    let repo = repo();
    repo.write("hello.cmd", "echo hello");
    let reviewed = repo.snapshot();
    let run = |selected: &[&str], message: &str, url: &str, push: bool| {
        let selected: Vec<String> = selected.iter().map(|s| (*s).to_owned()).collect();
        error_text(commit(
            &repo.fx.engine,
            &repo.folder,
            &reviewed,
            &selected,
            message,
            url,
            push,
        ))
    };
    assert_eq!(
        run(&["hello.cmd"], "  ", "", false),
        "Introduce el mensaje del commit."
    );
    assert_eq!(
        run(&["hello.cmd"], "a\0b", "", false),
        "Introduce el mensaje del commit."
    );
    assert_eq!(
        run(&[], "Mensaje", "", false),
        "Selecciona los archivos que quieres incluir en el commit."
    );
    assert_eq!(
        run(&["other.cmd"], "Mensaje", "", false),
        "Selecciona los archivos que quieres incluir en el commit."
    );
    assert_eq!(
        run(&["hello.cmd"], "Mensaje", "", true),
        "Configura una URL HTTP/HTTPS sin credenciales"
    );
    assert_eq!(repo.head(), "");
}

#[test]
fn a_detached_head_asks_for_a_branch() {
    require_git!();
    let repo = repo();
    repo.write("hello.cmd", "echo hello");
    repo.commit(&["hello.cmd"], false).unwrap();
    repo.git.run(&["checkout", "--detach"], false).unwrap();
    assert_eq!(
        error_text(review(&repo.fx.engine, &repo.folder)),
        "Cambia a una rama de Git antes de revisar los cambios."
    );
}

#[test]
fn the_repository_must_be_the_selected_folder() {
    require_git!();
    let repo = repo();
    let inner = repo.folder.join("inner");
    fs::create_dir_all(&inner).unwrap();
    assert_eq!(
        error_text(repository(&repo.fx.engine, &inner)),
        "Selecciona la raíz del repositorio Git."
    );
    let plain = repo.fx.base.join("plain");
    fs::create_dir_all(&plain).unwrap();
    assert!(error_text(repository(&repo.fx.engine, &plain)).starts_with("Git: "));
}

#[test]
fn a_pending_merge_or_conflict_blocks_the_review() {
    require_git!();
    let repo = repo();
    repo.write("a.cmd", "base");
    repo.commit(&["a.cmd"], false).unwrap();
    repo.git.run(&["checkout", "-b", "other"], false).unwrap();
    repo.write("a.cmd", "other");
    repo.git.run(&["commit", "-am", "other"], false).unwrap();
    repo.git.run(&["checkout", "main"], false).unwrap();
    repo.write("a.cmd", "main");
    repo.git.run(&["commit", "-am", "main"], false).unwrap();
    // El merge falla con conflicto y deja MERGE_HEAD.
    let _ = repo.git.run(&["merge", "other"], false);
    assert_eq!(
        error_text(review(&repo.fx.engine, &repo.folder)),
        "Termina la operación pendiente de Git antes de guardar un commit."
    );
}

#[test]
fn file_stamp_hashes_files_and_rejects_git_metadata_directories_and_links() {
    let fx = fx();
    let folder = fx.base.join("pkg");
    fs::create_dir_all(folder.join("dir")).unwrap();
    fs::write(folder.join("a.txt"), "abc").unwrap();
    assert_eq!(
        file_stamp(&folder, "a.txt").unwrap().as_deref(),
        Some("ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad")
    );
    assert_eq!(file_stamp(&folder, "missing.txt").unwrap(), None);
    assert_eq!(
        error_text(file_stamp(&folder, ".git/config")),
        "No se puede incluir metadata de Git."
    );
    assert_eq!(
        error_text(file_stamp(&folder, "dir")),
        "Selecciona archivos normales del paquete."
    );
    assert_eq!(
        error_text(file_stamp(&folder, "../x")),
        "Ruta no portable: ../x"
    );
    // Un enlace dentro del paquete que apunta a otra carpeta del propio paquete.
    fs::create_dir_all(folder.join("real")).unwrap();
    fs::write(folder.join("real/f.txt"), "x").unwrap();
    mito_win::links::create_junction(&folder.join("real"), &folder.join("link")).unwrap();
    let result = file_stamp(&folder, "link/f.txt");
    mito_win::links::remove_junction(&folder.join("link")).unwrap();
    assert!(error_text(result).contains("enlaces"));
}

#[test]
fn initialize_creates_main_and_the_origin_remote() {
    require_git!();
    let fx = fx();
    fx.config("");
    let folder: &Path = &fx.base.join("fresh");
    fs::create_dir_all(folder).unwrap();
    initialize(&fx.engine, folder, "https://example.org/tools.git").unwrap();
    let git = repository(&fx.engine, folder).unwrap();
    assert_eq!(
        git.text(&["symbolic-ref", "--short", "HEAD"]).unwrap(),
        "main"
    );
    assert_eq!(
        git.text(&["remote", "get-url", "origin"]).unwrap(),
        "https://example.org/tools.git"
    );
    // `--template=` vacío: sin hooks de muestra.
    assert!(!folder.join(".git/hooks/pre-commit.sample").exists());
}

//! Sync against temporary bare repositories. Each test builds its own remote and clones.

use serenia::git::{self, SyncOutcome};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

fn git_ok(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git").current_dir(dir).args(args).output().unwrap();
    assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
    String::from_utf8_lossy(&out.stdout).into_owned()
}

fn identity(dir: &Path) {
    git_ok(dir, &["config", "user.name", "Tester"]);
    git_ok(dir, &["config", "user.email", "tester@example.test"]);
}

fn bare_remote(root: &Path) -> PathBuf {
    let remote = root.join("remote.git");
    git_ok(root, &["init", "--bare", "-b", "main", remote.to_str().unwrap()]);
    remote
}

fn clone_into(remote: &Path, dest: &Path) {
    git_ok(dest.parent().unwrap(), &["clone", remote.to_str().unwrap(), dest.to_str().unwrap()]);
    identity(dest);
}

fn write(path: &Path, text: &str) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

fn commit_and_push(dir: &Path, message: &str) {
    git_ok(dir, &["add", "-A"]);
    git_ok(dir, &["commit", "-m", message]);
    git_ok(dir, &["push"]);
}

/// A remote with one synced request (`get.toml`), and a local clone of it.
fn setup(root: &Path) -> (PathBuf, PathBuf) {
    let remote = bare_remote(root);
    let local = root.join("local");
    git::clone(remote.to_str().unwrap(), &local).unwrap();
    identity(&local);
    write(&local.join("get.toml"), "name = \"Get\"\n");
    let first = git::sync(&local).unwrap();
    assert_eq!(first, SyncOutcome::Synced { committed: true, pushed: true });
    (remote, local)
}

#[test]
fn commit_and_push_then_teammate_change_is_pulled() {
    let t = tempfile::tempdir().unwrap();
    let (remote, local) = setup(t.path());
    let log = git_ok(&remote, &["log", "--format=%s", "main"]);
    assert!(log.lines().any(|l| l.starts_with("Sync ")), "{log}");

    let mate = t.path().join("mate");
    clone_into(&remote, &mate);
    write(&mate.join("new.toml"), "name = \"New\"\n");
    commit_and_push(&mate, "teammate");

    let out = git::sync(&local).unwrap();
    assert_eq!(out, SyncOutcome::Synced { committed: false, pushed: true });
    assert!(local.join("new.toml").exists());
}

#[test]
fn conflict_keeps_local_commit_and_leaves_no_rebase() {
    let t = tempfile::tempdir().unwrap();
    let (remote, local) = setup(t.path());

    let mate = t.path().join("mate");
    clone_into(&remote, &mate);
    write(&mate.join("get.toml"), "name = \"Teammate\"\n");
    commit_and_push(&mate, "teammate edit");

    write(&local.join("get.toml"), "name = \"Mine\"\n");
    let out = git::sync(&local).unwrap();
    assert_eq!(out, SyncOutcome::Conflict { files: vec!["get.toml".into()] });
    assert!(!local.join(".git/rebase-merge").exists());
    assert!(!local.join(".git/rebase-apply").exists());
    let head = git_ok(&local, &["show", "HEAD:get.toml"]);
    assert!(head.contains("Mine"), "local commit kept: {head}");
}

#[test]
fn no_remote_only_commits() {
    let t = tempfile::tempdir().unwrap();
    let local = t.path().join("local");
    git::init(&local).unwrap();
    identity(&local);
    write(&local.join("get.toml"), "name = \"Get\"\n");
    assert_eq!(git::sync(&local).unwrap(), SyncOutcome::Synced { committed: true, pushed: false });
}

#[test]
fn first_push_sets_upstream_when_origin_is_added_later() {
    let t = tempfile::tempdir().unwrap();
    let remote = bare_remote(t.path());
    let local = t.path().join("local");
    git::init(&local).unwrap();
    identity(&local);
    git_ok(&local, &["remote", "add", "origin", remote.to_str().unwrap()]);
    write(&local.join("get.toml"), "name = \"Get\"\n");
    assert_eq!(git::sync(&local).unwrap(), SyncOutcome::Synced { committed: true, pushed: true });
    git_ok(&local, &["rev-parse", "--abbrev-ref", "@{u}"]);
}

#[test]
fn unreachable_remote_errors_quickly_and_keeps_commit() {
    let t = tempfile::tempdir().unwrap();
    let local = t.path().join("local");
    git::init(&local).unwrap();
    identity(&local);
    git_ok(&local, &["remote", "add", "origin", t.path().join("missing.git").to_str().unwrap()]);
    write(&local.join("get.toml"), "name = \"Get\"\n");

    let started = Instant::now();
    let err = git::sync(&local).unwrap_err().to_string();
    assert!(started.elapsed() < Duration::from_secs(10));
    assert!(!err.is_empty(), "git's own error is shown");
    assert_eq!(git_ok(&local, &["rev-list", "--count", "HEAD"]).trim(), "1");
}

#[test]
fn nested_untracked_files_are_listed_individually() {
    let t = tempfile::tempdir().unwrap();
    let local = t.path().join("local");
    git::init(&local).unwrap();
    write(&local.join("payments/charges/list.toml"), "name = \"List\"\n");
    let changed = git::changed_files(&local).unwrap();
    assert!(changed.contains(&"payments/charges/list.toml".to_string()), "{changed:?}");
}

#[test]
fn pull_and_push_work_alone() {
    let t = tempfile::tempdir().unwrap();
    let (remote, local) = setup(t.path());
    let mate = t.path().join("mate");
    clone_into(&remote, &mate);
    write(&mate.join("new.toml"), "name = \"New\"\n");
    commit_and_push(&mate, "teammate");

    write(&local.join("dirty.toml"), "x = 1\n");
    assert_eq!(git::pull(&local).unwrap(), SyncOutcome::Synced { committed: false, pushed: false });
    assert!(local.join("new.toml").exists());
    assert!(local.join("dirty.toml").exists(), "uncommitted edits survive a pull");

    git_ok(&local, &["add", "-A"]);
    git_ok(&local, &["commit", "-m", "mine"]);
    git::push(&local).unwrap();
    assert!(git_ok(&remote, &["log", "--format=%s", "main"]).contains("mine"));
}

#[test]
fn push_without_remote_errors() {
    let t = tempfile::tempdir().unwrap();
    let local = t.path().join("local");
    git::init(&local).unwrap();
    assert!(git::push(&local).unwrap_err().to_string().contains("no remote"));
    assert!(git::pull(&local).is_err());
}

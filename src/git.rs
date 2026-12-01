//! Git through the installed `git` CLI. Never prompts; git's own error text is shown as-is.

use crate::store;
use anyhow::{Context, Result, anyhow, bail};
use std::path::Path;
use std::process::Command;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SyncOutcome {
    Synced { committed: bool, pushed: bool },
    Conflict { files: Vec<String> },
}

/// Run git in `dir` and return stdout. Errors carry git's stderr verbatim.
fn run(dir: &Path, args: &[&str]) -> Result<String> {
    let output = Command::new("git")
        .current_dir(dir)
        .args(args)
        .env("GIT_TERMINAL_PROMPT", "0")
        .output()
        .map_err(|e| match e.kind() {
            std::io::ErrorKind::NotFound => anyhow!("git is not installed or not on PATH"),
            _ => anyhow!("could not run git: {e}"),
        })?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        let stdout = String::from_utf8_lossy(&output.stdout).trim().to_string();
        let message = if stderr.is_empty() { stdout } else { stderr };
        bail!("{message}");
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

/// A directory is a repository when it has its own `.git`.
pub fn is_repo(dir: &Path) -> bool {
    dir.join(".git").exists()
}

/// New repository for an empty or existing folder, with the project's ignore and attribute files.
pub fn init(dir: &Path) -> Result<()> {
    std::fs::create_dir_all(dir)?;
    run(dir, &["init"])?;
    store::init_project_files(dir)
}

pub fn clone(url: &str, dest: &Path) -> Result<()> {
    let parent = dest.parent().context("destination has no parent folder")?;
    std::fs::create_dir_all(parent)?;
    let name = dest.file_name().context("destination has no name")?.to_string_lossy().into_owned();
    run(parent, &["clone", url, &name])?;
    store::init_project_files(dest)
}

/// Paths in `git status --porcelain -z` output. Renames report the new path; the old one is skipped.
fn porcelain_paths(out: &str) -> Vec<String> {
    let mut files = vec![];
    let mut fields = out.split('\0');
    while let Some(entry) = fields.next() {
        if entry.len() < 4 {
            continue;
        }
        let (status, path) = (&entry[..2], &entry[3..]);
        files.push(path.to_string());
        if status.contains('R') || status.contains('C') {
            fields.next();
        }
    }
    files
}

/// Paths changed in the working tree (untracked files listed one by one). Renames report the new path.
pub fn changed_files(dir: &Path) -> Result<Vec<String>> {
    Ok(porcelain_paths(&run(dir, &["status", "--porcelain", "-z", "-uall"])?))
}

/// The checked-out branch, or None when there is none yet (no commits) or HEAD is detached.
pub fn current_branch(dir: &Path) -> Option<String> {
    let name = run(dir, &["rev-parse", "--abbrev-ref", "HEAD"]).ok()?.trim().to_string();
    (!name.is_empty() && name != "HEAD").then_some(name)
}

/// Changes not yet synced: working-tree entries (a new folder counts once, not per file) plus commits ahead of the upstream.
pub fn pending_count(dir: &Path) -> Result<usize> {
    let entries = porcelain_paths(&run(dir, &["status", "--porcelain", "-z"])?).len();
    let ahead = run(dir, &["rev-list", "--count", "@{u}..HEAD"]).ok().and_then(|n| n.trim().parse::<usize>().ok()).unwrap_or(0);
    Ok(entries + ahead)
}

fn has_upstream(dir: &Path) -> bool {
    run(dir, &["rev-parse", "--abbrev-ref", "--symbolic-full-name", "@{u}"]).is_ok()
}

fn has_origin(dir: &Path) -> bool {
    run(dir, &["remote"]).map(|r| r.lines().any(|l| l.trim() == "origin")).unwrap_or(false)
}

/// `Sync <hostname> <UTC RFC 3339>`
pub fn sync_message() -> String {
    let host = gethostname::gethostname().to_string_lossy().into_owned();
    format!("Sync {host} {}", humantime::format_rfc3339_seconds(std::time::SystemTime::now()))
}

/// Stage everything, commit if anything changed, pull with rebase, push.
/// A rebase conflict aborts the rebase and keeps the local commit.
pub fn sync(dir: &Path) -> Result<SyncOutcome> {
    run(dir, &["add", "-A"])?;
    let committed = run(dir, &["diff", "--cached", "--quiet"]).is_err();
    if committed {
        run(dir, &["commit", "-m", &sync_message()])?;
    }

    if has_upstream(dir)
        && let Some(files) = pull_rebase(dir)?
    {
        return Ok(SyncOutcome::Conflict { files });
    }

    let pushed = push_commits(dir)?;
    Ok(SyncOutcome::Synced { committed, pushed })
}

/// `pull --rebase`. On a conflict, aborts the rebase and returns the conflicting files.
fn pull_rebase(dir: &Path) -> Result<Option<Vec<String>>> {
    let Err(pull_err) = run(dir, &["pull", "--rebase", "--autostash"]) else { return Ok(None) };
    let conflicts = run(dir, &["diff", "--name-only", "--diff-filter=U"]).unwrap_or_default();
    let _ = run(dir, &["rebase", "--abort"]);
    let files: Vec<String> = conflicts.lines().map(str::to_string).filter(|f| !f.is_empty()).collect();
    if files.is_empty() { Err(pull_err) } else { Ok(Some(files)) }
}

/// Push local commits; the first push sets the upstream. False when there is no remote.
fn push_commits(dir: &Path) -> Result<bool> {
    if has_upstream(dir) {
        run(dir, &["push"])?;
    } else if has_origin(dir) {
        run(dir, &["push", "-u", "origin", "HEAD"])?;
    } else {
        return Ok(false);
    }
    Ok(true)
}

/// Pull only: fetch and rebase local commits onto the remote. Uncommitted edits are kept.
pub fn pull(dir: &Path) -> Result<SyncOutcome> {
    if !has_upstream(dir) {
        bail!("nothing to pull from yet: this project has no remote branch");
    }
    Ok(match pull_rebase(dir)? {
        Some(files) => SyncOutcome::Conflict { files },
        None => SyncOutcome::Synced { committed: false, pushed: false },
    })
}

/// Push only: sends existing commits, does not commit working-tree changes.
pub fn push(dir: &Path) -> Result<SyncOutcome> {
    if !push_commits(dir)? {
        bail!("no remote configured: add an origin first");
    }
    Ok(SyncOutcome::Synced { committed: false, pushed: true })
}

/// Row status for the project list: `changes`, `no remote`, `synced`, or `not a repository`. Local only, no network.
pub fn project_status(dir: &Path) -> &'static str {
    if !is_repo(dir) {
        return "not a repository";
    }
    let dirty = changed_files(dir).map(|f| !f.is_empty()).unwrap_or(false);
    let ahead = run(dir, &["rev-list", "--count", "@{u}..HEAD"])
        .ok()
        .and_then(|n| n.trim().parse::<u32>().ok())
        .is_some_and(|n| n > 0);
    if dirty || ahead {
        "changes"
    } else if run(dir, &["remote"]).map(|r| r.trim().is_empty()).unwrap_or(true) {
        "no remote"
    } else {
        "synced"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sync_message_format() {
        let msg = sync_message();
        assert!(msg.starts_with("Sync "), "{msg}");
        assert!(msg.ends_with('Z'), "UTC timestamp: {msg}");
    }

    #[test]
    fn rename_reports_new_path_and_skips_old() {
        let out = "R  new/name.toml\0old/name.toml\0 M other.toml\0?? folder/\0";
        assert_eq!(porcelain_paths(out), ["new/name.toml", "other.toml", "folder/"]);
    }

    #[test]
    fn pending_counts_a_new_folder_once() {
        let dir = tempfile::tempdir().unwrap();
        init(dir.path()).unwrap();
        std::fs::create_dir(dir.path().join("charges")).unwrap();
        std::fs::write(dir.path().join("charges/a.toml"), "x").unwrap();
        std::fs::write(dir.path().join("charges/b.toml"), "x").unwrap();
        // Two files in one new folder, plus the ignore and attribute files init wrote, which are untracked too.
        assert_eq!(pending_count(dir.path()).unwrap(), 3);
        assert_eq!(changed_files(dir.path()).unwrap().len(), 4, "the full listing still names every file");
        assert_eq!(current_branch(dir.path()), None, "no commits yet, so no branch name");
    }
}

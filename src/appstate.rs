//! App state in the OS config directory: project list, per-project environment, open tabs and last sync.
//! Never stored in a project repository.

use crate::model::Request;
use crate::store;
use anyhow::Result;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct ProjectEntry {
    pub path: PathBuf,
    /// Unix seconds of the last time the project was opened.
    #[serde(default)]
    pub last_opened: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_synced: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub environment: Option<String>,
    /// Open request files, relative to the project root, in tab order. An empty entry is an untitled tab,
    /// whose draft is the next one in `untitled`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tabs: Vec<String>,
    /// Drafts of the untitled tabs, in the order their empty entries appear in `tabs`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub untitled: Vec<Request>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active_tab: Option<usize>,
}

impl ProjectEntry {
    pub fn name(&self) -> String {
        self.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
    }
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct AppState {
    /// Height of the response pane below the request, shared by every project. Older files' `response_width` is ignored.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub response_height: Option<f32>,
    #[serde(default, rename = "project")]
    pub projects: Vec<ProjectEntry>,
}

/// `dirs::config_dir()/serenia/projects.toml`.
pub fn state_path() -> Option<PathBuf> {
    Some(dirs::config_dir()?.join("serenia").join("projects.toml"))
}

/// A missing file gives an empty list. A corrupt file is moved to `projects.toml.bak` and an empty list is used.
pub fn load(path: &Path) -> AppState {
    let Ok(text) = std::fs::read_to_string(path) else { return AppState::default() };
    match toml::from_str(&text) {
        Ok(state) => state,
        Err(_) => {
            let _ = std::fs::rename(path, path.with_file_name("projects.toml.bak"));
            AppState::default()
        }
    }
}

pub fn save(path: &Path, state: &AppState) -> Result<()> {
    store::write_atomic(path, &toml::to_string_pretty(state)?)
}

impl AppState {
    /// Add a project, or move it to the top if it is already listed. Paths are never duplicated.
    pub fn add(&mut self, path: &Path, now: i64) {
        self.touch(path, now);
    }

    /// Mark a project as opened now. Adds it if it is not listed yet.
    pub fn touch(&mut self, path: &Path, now: i64) {
        match self.projects.iter_mut().find(|p| p.path == path) {
            Some(entry) => entry.last_opened = now,
            None => self.projects.push(ProjectEntry { path: path.to_path_buf(), last_opened: now, ..Default::default() }),
        }
    }

    /// Remove from the list only. Files are not touched.
    pub fn remove(&mut self, path: &Path) {
        self.projects.retain(|p| p.path != path);
    }

    pub fn get_mut(&mut self, path: &Path) -> Option<&mut ProjectEntry> {
        self.projects.iter_mut().find(|p| p.path == path)
    }

    /// Projects whose name or path contains `query` (case-insensitive), most recently opened first.
    pub fn recent(&self, query: &str) -> Vec<&ProjectEntry> {
        let q = query.trim().to_lowercase();
        let mut list: Vec<&ProjectEntry> = self
            .projects
            .iter()
            .filter(|p| {
                q.is_empty()
                    || p.name().to_lowercase().contains(&q)
                    || p.path.to_string_lossy().to_lowercase().contains(&q)
            })
            .collect();
        list.sort_by_key(|p| std::cmp::Reverse(p.last_opened));
        list
    }
}

/// `just now`, `5 min ago`, `2 h ago`, `3 d ago`.
pub fn ago(seconds: i64) -> String {
    match seconds.max(0) {
        s if s < 60 => "just now".into(),
        s if s < 3600 => format!("{} min ago", s / 60),
        s if s < 86_400 => format!("{} h ago", s / 3600),
        s => format!("{} d ago", s / 86_400),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state_with(paths: &[(&str, i64)]) -> AppState {
        let mut s = AppState::default();
        for (p, t) in paths {
            s.touch(Path::new(p), *t);
        }
        s
    }

    #[test]
    fn sorts_most_recent_first_and_filters_by_name_or_path() {
        let s = state_with(&[("/work/payments-api", 10), ("/work/internal-tools", 20)]);
        let names: Vec<String> = s.recent("").iter().map(|p| p.name()).collect();
        assert_eq!(names, ["internal-tools", "payments-api"]);
        let pay: Vec<String> = s.recent("PAY").iter().map(|p| p.name()).collect();
        assert_eq!(pay, ["payments-api"]);
        assert!(s.recent("nomatch").is_empty());
    }

    #[test]
    fn duplicate_path_is_ignored() {
        let mut s = state_with(&[("/work/a", 1)]);
        s.add(Path::new("/work/a"), 5);
        assert_eq!(s.projects.len(), 1);
        assert_eq!(s.projects[0].last_opened, 5);
    }

    #[test]
    fn response_height_round_trips_and_old_width_is_ignored() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("projects.toml");
        let mut state = state_with(&[("/work/a", 1)]);
        state.response_height = Some(312.5);
        save(&path, &state).unwrap();
        assert_eq!(load(&path).response_height, Some(312.5));
        // A file written before the redesign has `response_width`; it still loads and the old key is dropped.
        std::fs::write(&path, "response_width = 512.5\n\n[[project]]\npath = \"/work/a\"\n").unwrap();
        let old = load(&path);
        assert_eq!(old.response_height, None);
        assert_eq!(old.projects.len(), 1);
    }

    #[test]
    fn corrupt_file_is_backed_up_and_defaults_used() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("projects.toml");
        std::fs::write(&path, "[[project]\nbroken").unwrap();
        assert_eq!(load(&path), AppState::default());
        assert!(dir.path().join("projects.toml.bak").exists());
    }

    #[test]
    fn save_and_load_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("projects.toml");
        let mut s = state_with(&[("/work/a", 1)]);
        s.get_mut(Path::new("/work/a")).unwrap().environment = Some("Staging".into());
        save(&path, &s).unwrap();
        assert_eq!(load(&path), s);
    }

    #[test]
    fn ago_formats() {
        assert_eq!(ago(0), "just now");
        assert_eq!(ago(5 * 60), "5 min ago");
        assert_eq!(ago(2 * 3600), "2 h ago");
        assert_eq!(ago(3 * 86_400), "3 d ago");
    }
}

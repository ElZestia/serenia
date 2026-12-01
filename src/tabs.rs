//! Open request tabs as plain data: dirty tracking, reconcile after a reload, and tree-change bookkeeping.

use crate::model::Request;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq)]
pub struct OpenTab {
    /// `None` for an untitled tab that has never been saved.
    pub path: Option<PathBuf>,
    /// The request as last read from or written to disk.
    pub saved: Request,
    /// What the editor shows.
    pub draft: Request,
    pub deleted_on_disk: bool,
}

impl OpenTab {
    pub fn new(path: PathBuf, request: Request) -> Self {
        Self { path: Some(path), saved: request.clone(), draft: request, deleted_on_disk: false }
    }

    pub fn untitled() -> Self {
        let request = Request::new("Untitled request");
        Self { path: None, saved: request.clone(), draft: request, deleted_on_disk: false }
    }

    /// An untitled tab is always unsaved: it has no file yet.
    pub fn is_dirty(&self) -> bool {
        self.path.is_none() || self.draft != self.saved
    }
}

/// Focus the tab for `path`, or open one. Returns its index.
pub fn open(tabs: &mut Vec<OpenTab>, path: &Path, request: Request) -> usize {
    match tabs.iter().position(|t| t.path.as_deref() == Some(path)) {
        Some(i) => i,
        None => {
            tabs.push(OpenTab::new(path.to_path_buf(), request));
            tabs.len() - 1
        }
    }
}

/// Bring one tab in line with its file after a reload. `disk` is the file's contents, or `None` if it is gone.
/// Clean tabs take the new contents. Unsaved tabs keep their edits and stay dirty against the new contents.
pub fn reconcile(tab: &mut OpenTab, disk: Option<Request>) {
    match disk {
        None => tab.deleted_on_disk = true,
        Some(request) => {
            tab.deleted_on_disk = false;
            if !tab.is_dirty() {
                tab.draft = request.clone();
            }
            tab.saved = request;
        }
    }
}

/// Point tabs at a renamed or moved item. Tabs under `from` (folder contents too) follow it to `to`.
pub fn retarget(tabs: &mut [OpenTab], from: &Path, to: &Path) {
    for tab in tabs {
        if let Some(path) = &tab.path
            && let Ok(rest) = path.strip_prefix(from)
        {
            tab.path = Some(if rest.as_os_str().is_empty() { to.to_path_buf() } else { to.join(rest) });
        }
    }
}

/// Close the tabs of a deleted request or folder.
pub fn close_deleted(tabs: &mut Vec<OpenTab>, deleted: &Path) {
    tabs.retain(|t| !t.path.as_ref().is_some_and(|p| p.starts_with(deleted)));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn req(name: &str) -> Request {
        Request::new(name)
    }

    #[test]
    fn opening_twice_gives_one_tab() {
        let mut tabs = vec![];
        let p = Path::new("/p/ping.toml");
        let a = open(&mut tabs, p, req("Ping"));
        let b = open(&mut tabs, p, req("Ping"));
        assert_eq!((a, b, tabs.len()), (0, 0, 1));
    }

    #[test]
    fn edit_marks_dirty_and_clean_tab_refreshes() {
        let mut tab = OpenTab::new(PathBuf::from("/p/a.toml"), req("A"));
        assert!(!tab.is_dirty());
        tab.draft.url = "https://x".into();
        assert!(tab.is_dirty());

        let mut clean = OpenTab::new(PathBuf::from("/p/b.toml"), req("B"));
        reconcile(&mut clean, Some(req("B2")));
        assert_eq!(clean.draft.name, "B2");
        assert!(!clean.is_dirty());
    }

    #[test]
    fn unsaved_tab_keeps_edits_after_reload() {
        let mut tab = OpenTab::new(PathBuf::from("/p/a.toml"), req("A"));
        tab.draft.url = "mine".into();
        let mut theirs = req("A");
        theirs.url = "theirs".into();
        reconcile(&mut tab, Some(theirs.clone()));
        assert_eq!(tab.draft.url, "mine");
        assert_eq!(tab.saved, theirs);
        assert!(tab.is_dirty());
    }

    #[test]
    fn missing_file_is_marked_deleted_and_recovers() {
        let mut tab = OpenTab::new(PathBuf::from("/p/a.toml"), req("A"));
        reconcile(&mut tab, None);
        assert!(tab.deleted_on_disk);
        reconcile(&mut tab, Some(req("A")));
        assert!(!tab.deleted_on_disk);
    }

    #[test]
    fn retarget_moves_tabs_under_renamed_folder() {
        let mut tabs = vec![
            OpenTab::new(PathBuf::from("/p/old/a.toml"), req("A")),
            OpenTab::new(PathBuf::from("/p/other.toml"), req("O")),
        ];
        retarget(&mut tabs, Path::new("/p/old"), Path::new("/p/new"));
        assert_eq!(tabs[0].path.as_deref(), Some(Path::new("/p/new/a.toml")));
        assert_eq!(tabs[1].path.as_deref(), Some(Path::new("/p/other.toml")));
    }

    #[test]
    fn closing_tabs_under_deleted_folder() {
        let mut tabs = vec![
            OpenTab::new(PathBuf::from("/p/charges/a.toml"), req("A")),
            OpenTab::new(PathBuf::from("/p/charges/sub/b.toml"), req("B")),
            OpenTab::new(PathBuf::from("/p/keep.toml"), req("K")),
            OpenTab::untitled(),
        ];
        close_deleted(&mut tabs, Path::new("/p/charges"));
        assert_eq!(tabs.len(), 2);
        assert_eq!(tabs[0].path.as_deref(), Some(Path::new("/p/keep.toml")));
    }
}

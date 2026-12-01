//! Workspace state and actions: the open tabs, the project tree, creating, renaming, deleting, saving, sending and syncing.
//! It is drawn by `chrome` (top bar, tab strip, status bar, toasts, dialogs), `sidebar` (rail and tree),
//! `request` (request and response) and `settings` (environment and settings tabs).

use super::request::{self, RESPONSE_HEIGHT, RESPONSE_MAX, RESPONSE_MIN, UiTab};
use super::settings::{self, EnvEdit, ScopeEdit};
use super::{App, chrome, now, sidebar};
use crate::git::{self, SyncOutcome};
use crate::http::{self, prepare};
use crate::import::{self, Imported};
use crate::model::{Auth, Environment, Request};
use crate::secrets::{self, Hit};
use crate::store::{self, Node, Project};
use crate::tabs::{self, OpenTab};
use crate::vars;
use rune::{El, Latest, TextEdit, Waker, col};
use rune_kit::shell::{PaneState, SplitView};
use rune_kit::{Divider, FileNode, TreeModel};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// Name given to the collection made on the fly when the user creates a request in an empty project.
pub const FIRST_COLLECTION: &str = "My Collection";

/// How long a toast stays up. Errors stay longer, so they can be read.
const TOAST_FOR: Duration = Duration::from_secs(4);
const ERROR_TOAST_FOR: Duration = Duration::from_secs(8);

/// One open tab. Request, settings and environment tabs share one strip.
// Request tabs are the common case and hold the editor state, so boxing them would only add indirection.
#[allow(clippy::large_enum_variant)]
pub enum Pane {
    Request(UiTab),
    Scope(ScopeEdit),
    Env(EnvEdit),
}

impl Pane {
    pub fn is_dirty(&self) -> bool {
        match self {
            Pane::Request(t) => t.tab.is_dirty(),
            Pane::Scope(e) => e.is_dirty(),
            Pane::Env(e) => e.is_dirty(),
        }
    }
}

/// A short message at the bottom right of the window.
pub struct Toast {
    pub id: u64,
    pub text: String,
    pub error: bool,
    shown: Instant,
}

/// Git facts for the status bar. `pending` is None when git could not say.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GitStatus {
    pub branch: Option<String>,
    pub pending: Option<usize>,
}

/// The tree menu that is open: the node it belongs to, and the point a right-click opened it at (None for the ⋯ button).
pub struct NodeMenu {
    pub path: PathBuf,
    pub at: Option<(f32, f32)>,
}

/// A tree row or tab being renamed in place.
pub struct Rename {
    pub path: PathBuf,
    pub name: TextEdit,
    /// Started from a tab's name rather than the sidebar, so only the tab shows the input.
    pub in_tab: bool,
}

/// What the "New …" actions create.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum CreateKind {
    Request,
    Folder,
    Collection,
}

impl CreateKind {
    /// The name the new item gets before it is renamed in the tree.
    fn default_name(self) -> &'static str {
        match self {
            CreateKind::Request => "New request",
            CreateKind::Folder => "New folder",
            CreateKind::Collection => "New collection",
        }
    }
}

/// The save-as dialog for an untitled request tab: the name it is saved under. `then_close` closes the tab once saved.
pub struct SaveAs {
    pub tab: usize,
    pub name: TextEdit,
    pub then_close: bool,
    pub error: Option<String>,
}

/// The Import dialog: pasted text or a picked file, and what the import made once it has run.
pub struct ImportState {
    pub text: TextEdit,
    pub file: Option<PathBuf>,
    pub error: Option<String>,
    pub summary: Option<Vec<String>>,
}

impl ImportState {
    pub fn new() -> Self {
        Self { text: TextEdit::new(""), file: None, error: None, summary: None }
    }
}

impl Default for ImportState {
    fn default() -> Self {
        Self::new()
    }
}

pub struct Workspace {
    pub root: PathBuf,
    pub project: Project,
    pub env: Option<String>,
    pub env_open: bool,
    pub method_open: bool,
    pub sidebar: PaneState,
    /// Height of the response pane below the request, and the height a divider drag started from.
    pub response_height: f32,
    pub response_drag: Option<f32>,
    /// Which response view is shown: 0 is the body, 1 the headers.
    pub response_section: usize,
    pub tree: TreeModel<FileNode<String>>,
    /// Tree id (display path) → request file on disk.
    pub paths: HashMap<String, PathBuf>,
    /// Tree id → collection or folder directory.
    pub dirs: HashMap<String, PathBuf>,
    /// The folder last selected or opened: where Import puts a request.
    pub target_dir: Option<PathBuf>,
    pub node_menu: Option<NodeMenu>,
    pub rename: Option<Rename>,
    /// The item waiting for the delete dialog's answer.
    pub confirm_delete: Option<PathBuf>,
    pub tabs: Vec<Pane>,
    pub active: usize,
    /// The request's sub-tab: 0 Params, 1 Auth, 2 Headers, 3 Body.
    pub section: usize,
    pub close_prompt: Option<usize>,
    pub save_as: Option<SaveAs>,
    pub sync_hits: Option<Vec<Hit>>,
    pub conflicts: Option<Vec<String>>,
    pub import: Option<ImportState>,
    pub syncing: bool,
    /// Toast after the running git action finishes: "Synced", "Pulled" or "Pushed".
    pub sync_done: &'static str,
    pub toasts: Vec<Toast>,
    next_toast: u64,
    pub git: GitStatus,
    pub last_synced: Option<i64>,
    pub sync_work: Latest<Result<SyncOutcome, String>>,
    pub git_work: Latest<GitStatus>,
    pub waker: Waker,
}

/// Tree ids are display paths; `paths` maps request ids to files, `dirs` maps collection/folder ids to directories.
type Built = (TreeModel<FileNode<String>>, HashMap<String, PathBuf>, HashMap<String, PathBuf>);

fn build_tree(project: &Project) -> Built {
    let mut tree = TreeModel::new().key("files");
    let mut paths = HashMap::new();
    let mut dirs = HashMap::new();
    fn unique(id: String, taken: impl Fn(&str) -> bool) -> String {
        let mut id = id;
        while taken(&id) {
            id.push('\u{200b}'); // keeps duplicate display names apart without showing
        }
        id
    }
    fn walk(tree: &mut TreeModel<FileNode<String>>, parent: &str, nodes: &[Node], paths: &mut HashMap<String, PathBuf>, dirs: &mut HashMap<String, PathBuf>) {
        for node in nodes {
            let name = node.name();
            let id = unique(format!("{parent}/{name}"), |i| paths.contains_key(i) || dirs.contains_key(i));
            let file = |dir: bool, data: Option<String>| FileNode { name: name.clone(), path: id.clone(), dir, data };
            match node {
                Node::Folder(f) => {
                    tree.insert_branch(Some(parent), id.clone(), file(true, None));
                    dirs.insert(id.clone(), f.path.clone());
                    walk(tree, &id, &f.children, paths, dirs);
                }
                Node::Request(r) => {
                    tree.insert(Some(parent), id.clone(), file(false, Some(r.request.method.clone())));
                    paths.insert(id, r.path.clone());
                }
                Node::Broken { path, .. } => {
                    tree.insert(Some(parent), id.clone(), file(false, Some("!".into())));
                    paths.insert(id, path.clone());
                }
            }
        }
    }
    for col in &project.collections {
        let id = unique(col.name.clone(), |i| dirs.contains_key(i));
        tree.insert_branch(None, id.clone(), FileNode { name: col.name.clone(), path: id.clone(), dir: true, data: None });
        dirs.insert(id.clone(), col.path.clone());
        walk(&mut tree, &id, &col.children, &mut paths, &mut dirs);
    }
    (tree, paths, dirs)
}

/// Requests inside a folder or collection, counted from disk for the delete dialog.
pub fn count_requests(path: &Path) -> usize {
    if !path.is_dir() {
        return 1;
    }
    let Ok(entries) = std::fs::read_dir(path) else { return 0 };
    entries
        .flatten()
        .map(|e| {
            let p = e.path();
            let name = e.file_name().to_string_lossy().into_owned();
            if p.is_dir() {
                count_requests(&p)
            } else {
                usize::from(name.ends_with(".toml") && !name.starts_with('_'))
            }
        })
        .sum()
}

impl Workspace {
    pub fn load(root: &Path, state: &crate::appstate::AppState, waker: Waker) -> anyhow::Result<Self> {
        let project = store::load_project(root)?;
        let (mut tree, paths, dirs) = build_tree(&project);
        for col in tree.children(None).map(str::to_owned).collect::<Vec<_>>() {
            tree.set_expanded(&col, true);
        }
        let entry = state.projects.iter().find(|p| p.path == root);
        let env = entry.and_then(|e| e.environment.clone()).filter(|n| project.environments.contains(n));
        let mut ws = Self {
            root: root.to_path_buf(),
            project,
            env,
            env_open: false,
            method_open: false,
            sidebar: PaneState::new(340.0).range(280.0, 500.0),
            response_height: state.response_height.unwrap_or(RESPONSE_HEIGHT).clamp(RESPONSE_MIN, RESPONSE_MAX),
            response_drag: None,
            response_section: 0,
            tree,
            paths,
            dirs,
            target_dir: None,
            node_menu: None,
            rename: None,
            confirm_delete: None,
            tabs: vec![],
            active: 0,
            section: 0,
            close_prompt: None,
            save_as: None,
            sync_hits: None,
            conflicts: None,
            import: None,
            syncing: false,
            sync_done: "Synced",
            toasts: vec![],
            next_toast: 0,
            git: GitStatus::default(),
            last_synced: entry.and_then(|e| e.last_synced),
            sync_work: Latest::new(waker.clone()),
            git_work: Latest::new(waker.clone()),
            waker,
        };
        if let Some(entry) = entry {
            let mut drafts = entry.untitled.iter();
            for rel in &entry.tabs {
                let tab = if rel.is_empty() {
                    let Some(draft) = drafts.next() else { continue };
                    let mut tab = OpenTab::untitled();
                    tab.draft = draft.clone();
                    tab
                } else {
                    let path = root.join(rel);
                    let Ok(req) = store::read_request(&path) else { continue };
                    OpenTab::new(path, req)
                };
                let tab = ws.new_tab(tab);
                ws.tabs.push(Pane::Request(tab));
            }
            ws.active = entry.active_tab.unwrap_or(0).min(ws.tabs.len().saturating_sub(1));
        }
        ws.refresh_git();
        Ok(ws)
    }

    fn new_tab(&self, tab: OpenTab) -> UiTab {
        UiTab::from_tab(tab, Latest::new(self.waker.clone()))
    }

    /// Open (or focus) the tab for a request file.
    pub fn open_file(&mut self, path: &Path) {
        if let Some(i) = self.tabs.iter().position(|p| matches!(p, Pane::Request(t) if t.tab.path.as_deref() == Some(path))) {
            self.active = i;
        } else {
            match store::read_request(path) {
                Ok(req) => {
                    let tab = self.new_tab(OpenTab::new(path.to_path_buf(), req));
                    self.tabs.push(Pane::Request(tab));
                    self.active = self.tabs.len() - 1;
                }
                Err(e) => return self.toast_error(format!("{e:#}")),
            }
        }
        self.target_dir = path.parent().map(Path::to_path_buf);
    }

    /// Show the environments tab on the active environment, or the first one when none is active.
    pub fn show_environments(&mut self) {
        let name = self.env.clone().or_else(|| self.project.environments.first().cloned());
        self.open_env_tab(name.as_deref());
    }

    /// Save request tab `i`. Writes the draft to its file and marks the tab clean.
    fn save_request(&mut self, i: usize) -> Result<(), String> {
        let Some(Pane::Request(t)) = self.tabs.get_mut(i) else { return Ok(()) };
        t.commit_widgets();
        let Some(path) = t.tab.path.clone() else {
            return Err("Untitled requests can't be saved yet".into());
        };
        store::save_request(&path, &t.tab.draft).map_err(|e| format!("{e:#}"))?;
        t.tab.saved = t.tab.draft.clone();
        self.refresh_git();
        Ok(())
    }

    /// Save tab `i`, whatever it holds. The outcome is shown as a toast.
    pub fn save_tab(&mut self, i: usize) -> Result<(), String> {
        if self.is_untitled(i) {
            self.open_save_as(i, false);
            return Ok(());
        }
        let result = match self.tabs.get(i) {
            Some(Pane::Request(_)) => self.save_request(i),
            Some(Pane::Scope(_)) => self.save_scope(i),
            Some(Pane::Env(_)) => self.save_env(i),
            None => Ok(()),
        };
        match &result {
            Ok(()) => self.toast("Saved"),
            Err(e) => self.toast_error(e.clone()),
        }
        result
    }

    /// Close a tab now, or ask first when it has unsaved changes.
    pub fn request_close(&mut self, i: usize) {
        if self.tabs.get(i).is_some_and(Pane::is_dirty) {
            self.close_prompt = Some(i);
        } else {
            self.close_tab(i);
        }
    }

    pub fn close_tab(&mut self, i: usize) {
        if i >= self.tabs.len() {
            return;
        }
        self.tabs.remove(i);
        // Keep the same tab active when a tab before it goes.
        if i < self.active {
            self.active -= 1;
        }
        self.active = self.active.min(self.tabs.len().saturating_sub(1));
    }

    /// The collection a request file belongs to.
    fn collection_for(&self, path: &Path) -> Option<&store::Collection> {
        self.project.collections.iter().filter(|c| path.starts_with(&c.path)).max_by_key(|c| c.path.as_os_str().len())
    }

    /// Copy every request tab's editor widgets into its draft, so the draft is current before it is saved.
    pub fn commit_request_widgets(&mut self) {
        for pane in &mut self.tabs {
            if let Pane::Request(t) = pane {
                t.commit_widgets();
            }
        }
    }

    /// Persist the request tabs, the active one, the environment choice and the last sync for this project.
    /// Untitled tabs are kept as drafts. Settings and environment tabs are not restored after a restart.
    pub fn persist(&self, state: &mut crate::appstate::AppState) {
        let Some(entry) = state.get_mut(&self.root) else { return };
        entry.environment = self.env.clone();
        entry.last_synced = self.last_synced;
        let mut tabs = vec![];
        let mut untitled = vec![];
        let mut active = None;
        for (i, pane) in self.tabs.iter().enumerate() {
            let Pane::Request(t) = pane else { continue };
            let rel = match &t.tab.path {
                Some(path) => match path.strip_prefix(&self.root) {
                    Ok(rel) => rel.to_string_lossy().replace('\\', "/"),
                    Err(_) => continue,
                },
                None => {
                    untitled.push(t.tab.draft.clone());
                    String::new()
                }
            };
            if i <= self.active {
                active = Some(tabs.len());
            }
            tabs.push(rel);
        }
        entry.tabs = tabs;
        entry.untitled = untitled;
        entry.active_tab = Some(active.unwrap_or(0));
    }

    /// Re-read the project and rebuild the tree, keeping open folders open.
    pub fn reload_tree(&mut self) -> bool {
        self.project = match store::load_project(&self.root) {
            Ok(p) => p,
            Err(e) => {
                self.toast_error(format!("{e:#}"));
                return false;
            }
        };
        let (mut tree, paths, dirs) = build_tree(&self.project);
        for (id, dir) in &dirs {
            let was_open = self.dirs.iter().any(|(old, d)| d == dir && self.tree.is_expanded(old));
            if was_open || tree.parent(id).is_none() {
                tree.set_expanded(id, true);
            }
        }
        self.tree = tree;
        self.paths = paths;
        self.dirs = dirs;
        self.refresh_git();
        true
    }

    /// Ask git for the branch and pending count in the background. The status bar shows the answer when it lands.
    pub fn refresh_git(&mut self) {
        self.git_work.request(self.root.clone(), |root| GitStatus { branch: git::current_branch(&root), pending: git::pending_count(&root).ok() });
    }

    /// The tree id of a node's path, if it is in the tree.
    fn id_of(&self, path: &Path) -> Option<String> {
        self.paths.iter().chain(self.dirs.iter()).find(|(_, p)| p.as_path() == path).map(|(id, _)| id.clone())
    }

    /// A node's name as the tree shows it.
    pub fn display_name(&self, path: &Path) -> String {
        match self.id_of(path) {
            Some(id) => id.rsplit('/').next().unwrap_or_default().replace('\u{200b}', ""),
            None => store::slug_of(path),
        }
    }

    /// Select a tree row and expand its parents, so it is in view.
    fn focus_path(&mut self, path: &Path) {
        if let Some(id) = self.id_of(path) {
            if let Some(parent) = self.tree.parent(&id).map(str::to_owned) {
                self.tree.set_expanded(&parent, true);
            }
            self.tree.select(&id);
        }
    }

    /// Clicking a tree row. A folder or collection opens or closes; a request opens in a tab.
    pub fn click_node(&mut self, id: &str) {
        if let Some(dir) = self.dirs.get(id).cloned() {
            self.tree.toggle(id);
            self.tree.select(id);
            self.target_dir = Some(dir.clone());
            self.open_scope_tab(dir);
        } else if let Some(path) = self.paths.get(id).cloned() {
            self.tree.select(id);
            self.open_file(&path);
        }
    }

    /// Move the tree selection to a row without opening it (arrow keys).
    pub fn select_row(&mut self, id: &str) {
        self.tree.select(id);
        if let Some(dir) = self.dirs.get(id).cloned() {
            self.target_dir = Some(dir);
        }
    }

    /// The directory a new request or folder goes into when none is named: the last folder used, or the first collection.
    pub fn create_target(&self) -> Option<PathBuf> {
        self.target_dir.clone().filter(|d| d.is_dir()).or_else(|| self.project.collections.first().map(|c| c.path.clone()))
    }

    /// Create a request, folder or collection with its default name, then put its row into inline rename.
    /// `parent` is the folder it goes into; None means the first collection, which is made if there is none.
    pub fn start_create(&mut self, kind: CreateKind, parent: Option<PathBuf>) {
        let result = (|| -> anyhow::Result<PathBuf> {
            let name = kind.default_name();
            if kind == CreateKind::Collection {
                return store::create_collection(&self.root, name);
            }
            let dir = match parent.or_else(|| self.project.collections.first().map(|c| c.path.clone())) {
                Some(dir) => dir,
                None => store::create_collection(&self.root, FIRST_COLLECTION)?,
            };
            match kind {
                CreateKind::Folder => store::create_folder(&dir, name),
                _ => store::create_request(&dir, name),
            }
        })();
        match result {
            Ok(path) => {
                self.reload_tree();
                if kind == CreateKind::Request {
                    self.open_file(&path);
                }
                self.start_rename(path);
            }
            Err(e) => self.toast_error(format!("{e:#}")),
        }
    }

    /// "+" in the tab strip and ⌘T: a request in the active request's folder, or in the first collection.
    /// Open a new untitled request tab. It gets a file only when it is saved with a name.
    pub fn new_request_here(&mut self) {
        let tab = self.new_tab(OpenTab::untitled());
        self.tabs.push(Pane::Request(tab));
        self.active = self.tabs.len() - 1;
    }

    fn is_untitled(&self, i: usize) -> bool {
        matches!(self.tabs.get(i), Some(Pane::Request(t)) if t.tab.path.is_none())
    }

    /// Open the save-as dialog for untitled tab `i`. With `then_close`, the tab closes after it is saved.
    pub fn open_save_as(&mut self, i: usize, then_close: bool) {
        let Some(Pane::Request(t)) = self.tabs.get(i) else { return };
        let name = t.tab.draft.name.clone();
        self.save_as = Some(SaveAs { tab: i, name: TextEdit::new(&name), then_close, error: None });
    }

    /// Save the untitled tab named in the save-as dialog. The dialog stays open with the reason when it fails.
    pub fn commit_save_as(&mut self) {
        let Some(mut dialog) = self.save_as.take() else { return };
        let name = dialog.name.text.trim().to_string();
        let result = if name.is_empty() { Err("Give it a name first".to_string()) } else { self.write_untitled(dialog.tab, &name) };
        match result {
            Ok(()) => {
                self.toast("Saved");
                if dialog.then_close {
                    self.close_tab(dialog.tab);
                }
            }
            Err(e) => {
                dialog.error = Some(e);
                self.save_as = Some(dialog);
            }
        }
    }

    /// Write untitled tab `i` as a new request called `name`, in the folder the tree last used (or the first collection).
    fn write_untitled(&mut self, i: usize, name: &str) -> Result<(), String> {
        let dir = match self.create_target() {
            Some(dir) => dir,
            None => store::create_collection(&self.root, FIRST_COLLECTION).map_err(|e| format!("{e:#}"))?,
        };
        let path = store::create_request(&dir, name).map_err(|e| format!("{e:#}"))?;
        let Some(Pane::Request(t)) = self.tabs.get_mut(i) else { return Err("That tab is gone".into()) };
        t.commit_widgets();
        let mut request = t.tab.draft.clone();
        request.name = name.into();
        store::save_request(&path, &request).map_err(|e| format!("{e:#}"))?;
        t.tab.path = Some(path.clone());
        t.tab.saved = request.clone();
        t.tab.draft = request;
        self.target_dir = Some(dir);
        self.refresh_git();
        self.reload_tree();
        self.focus_path(&path);
        Ok(())
    }

    /// Put a tree row into inline rename, with its current name ready to edit.
    pub fn start_rename(&mut self, path: PathBuf) {
        let name = self.display_name(&path);
        self.focus_path(&path);
        self.node_menu = None;
        self.rename = Some(Rename { path, name: TextEdit::new(&name), in_tab: false });
    }

    /// Put tab `i`'s name into inline rename. Only request and folder/collection tabs have a name on disk.
    pub fn start_tab_rename(&mut self, i: usize) {
        let path = match self.tabs.get(i) {
            Some(Pane::Request(t)) => t.tab.path.clone(),
            Some(Pane::Scope(e)) => Some(e.dir.clone()),
            _ => None,
        };
        if let Some(path) = path {
            self.active = i;
            self.start_rename(path);
            if let Some(r) = &mut self.rename {
                r.in_tab = true;
            }
        }
    }

    /// Finish an inline rename. An empty name keeps the row in rename; an unchanged name does nothing.
    pub fn commit_rename(&mut self) {
        let Some(rename) = self.rename.take() else { return };
        let name = rename.name.text.trim().to_string();
        if name.is_empty() {
            self.toast_error("Give it a name first");
            self.rename = Some(rename);
            return;
        }
        if name == self.display_name(&rename.path) {
            return;
        }
        match store::rename_node(&rename.path, &name) {
            Ok(new_path) => {
                self.retarget_panes(&rename.path, &new_path);
                self.reload_tree();
                self.reconcile_tabs();
                // The file has the new name now; an unsaved draft or a settings tab would still show the old one.
                for pane in &mut self.tabs {
                    match pane {
                        Pane::Request(t) if t.tab.path.as_deref() == Some(new_path.as_path()) => t.tab.draft.name = name.clone(),
                        Pane::Scope(e) if e.dir == new_path => e.title = name.clone(),
                        _ => {}
                    }
                }
                self.focus_path(&new_path);
            }
            Err(e) => {
                self.toast_error(format!("{e:#}"));
                self.rename = Some(rename);
            }
        }
    }

    /// Point open tabs at a renamed or moved item. Tabs under `from` (folder contents too) follow it to `to`.
    fn retarget_panes(&mut self, from: &Path, to: &Path) {
        for pane in &mut self.tabs {
            match pane {
                Pane::Request(t) => tabs::retarget(std::slice::from_mut(&mut t.tab), from, to),
                Pane::Scope(e) => {
                    if let Ok(rest) = e.dir.strip_prefix(from) {
                        e.dir = if rest.as_os_str().is_empty() { to.to_path_buf() } else { to.join(rest) };
                    }
                }
                Pane::Env(_) => {}
            }
        }
    }

    /// Delete a request, folder or collection from disk, and close the tabs that were showing it.
    pub fn delete_node(&mut self, path: &Path) {
        let name = self.display_name(path);
        match store::delete_node(path) {
            Ok(()) => {
                self.drop_panes_under(path);
                if self.target_dir.as_deref().is_some_and(|d| d.starts_with(path)) {
                    self.target_dir = None;
                }
                self.reload_tree();
                self.toast(format!("Deleted {name}"));
            }
            Err(e) => self.toast_error(format!("{e:#}")),
        }
    }

    /// Close the tabs whose file or folder is at or under `path`, keeping the active tab where it was.
    fn drop_panes_under(&mut self, path: &Path) {
        let keep = |p: &Pane| match p {
            Pane::Request(t) => !t.tab.path.as_ref().is_some_and(|tp| tp.starts_with(path)),
            Pane::Scope(e) => !e.dir.starts_with(path),
            Pane::Env(_) => true,
        };
        let closed_before_active = self.tabs.iter().take(self.active).filter(|p| !keep(p)).count();
        self.tabs.retain(keep);
        self.active = (self.active - closed_before_active).min(self.tabs.len().saturating_sub(1));
    }

    /// Copy a request as "<name> copy" next to it.
    pub fn duplicate_request(&mut self, path: &Path) {
        match store::duplicate_request(path) {
            Ok(copy) => {
                self.reload_tree();
                self.focus_path(&copy);
                let name = self.display_name(&copy);
                self.toast(format!("Duplicated as {name}"));
            }
            Err(e) => self.toast_error(format!("{e:#}")),
        }
    }

    /// Bring open request tabs in line with their files: clean tabs take the disk contents, unsaved tabs keep their edits.
    fn reconcile_tabs(&mut self) {
        for pane in &mut self.tabs {
            let Pane::Request(t) = pane else { continue };
            if t.tab.path.is_none() {
                continue;
            }
            let disk = t.tab.path.as_ref().and_then(|p| store::read_request(p).ok());
            tabs::reconcile(&mut t.tab, disk);
            if !t.tab.is_dirty() {
                t.load_widgets();
            }
        }
    }

    /// After a sync: clean settings and environment tabs reload from disk too.
    fn reload_panes_after_sync(&mut self) {
        let root = self.root.clone();
        for pane in &mut self.tabs {
            match pane {
                Pane::Scope(e) if !e.is_dirty() => {
                    if let Ok(meta) = store::read_container(&e.dir) {
                        let dir = e.dir.clone();
                        *e = ScopeEdit::from_container(dir, meta);
                    }
                }
                Pane::Env(e) if !e.is_dirty() => {
                    if let Some(name) = e.original.clone()
                        && let Ok(fresh) = settings::env_edit_for(&root, Some(&name)) {
                            *e = fresh;
                        }
                }
                _ => {}
            }
        }
    }

    pub fn vars_for(&self, path: &Path) -> (vars::Vars, Vec<(String, Auth)>) {
        let env = self.env.as_ref().and_then(|n| store::load_environment(&self.root, n).ok());
        match self.collection_for(path) {
            Some(col) => (vars::build_vars(&col.variables, env.as_ref(), &store::ancestors_vars(col, path)), store::ancestors_auth(col, path)),
            None => (vars::build_vars(&[], env.as_ref(), &[]), vec![]),
        }
    }

    /// Stop waiting for tab `i`'s answer. The request was already sent; the client has no abort, so the
    /// answer is dropped when it arrives rather than the socket being closed.
    /// shortcut: the socket stays open until the server replies, add a real abort if the client gains one.
    pub fn cancel_send(&mut self, i: usize) {
        if let Some(Pane::Request(t)) = self.tabs.get_mut(i) {
            t.send.cancel();
            t.pending = false;
        }
    }

    /// Send request tab `i`. The answer lands in `poll`.
    pub fn send(&mut self, i: usize) {
        let (draft, path) = {
            let Some(Pane::Request(t)) = self.tabs.get_mut(i) else { return };
            t.commit_widgets();
            // A query typed into the URL bar moves to the Params tab when the request is sent.
            if t.tab.draft.url.contains('?') {
                crate::http::move_query_to_params(&mut t.tab.draft);
                t.load_widgets();
            }
            (t.tab.draft.clone(), t.tab.path.clone())
        };
        let path = path.unwrap_or_else(|| self.root.join("untitled.toml"));
        let (vars, chain) = self.vars_for(&path);
        let result = prepare(&draft, &vars, &chain, &self.root);
        let Some(Pane::Request(t)) = self.tabs.get_mut(i) else { return };
        match result {
            Ok(prepared) => {
                t.pending = true;
                t.error = None;
                t.send.request(prepared, |p| http::send(&p).map_err(|e| format!("{e:#}")));
            }
            Err(e) => {
                t.error = Some(format!("{e:#}"));
                t.response = None;
            }
        }
    }

    /// The curl command for request tab `i`, as it would be sent now.
    pub fn curl_for(&mut self, i: usize) -> anyhow::Result<String> {
        let Some(Pane::Request(t)) = self.tabs.get_mut(i) else { anyhow::bail!("Not a request tab") };
        t.commit_widgets();
        let (mut draft, path) = (t.tab.draft.clone(), t.tab.path.clone());
        crate::http::move_query_to_params(&mut draft);
        let path = path.unwrap_or_else(|| self.root.join("untitled.toml"));
        let (vars, chain) = self.vars_for(&path);
        Ok(crate::http::to_curl(&prepare(&draft, &vars, &chain, &self.root)?))
    }

    /// Run `apply` on the selected environment, or on a new "default" one. Saves it only when `apply` changed it.
    fn with_env<T>(&mut self, apply: impl FnOnce(&mut Environment) -> T) -> anyhow::Result<T> {
        let name = self.env.clone().unwrap_or_else(|| "default".into());
        let exists = self.project.environments.contains(&name);
        let mut env = if exists {
            store::load_environment(&self.root, &name)?
        } else {
            Environment { name: name.clone(), variables: vec![] }
        };
        let before = env.clone();
        let out = apply(&mut env);
        if env != before {
            store::save_environment(&self.root, &env)?;
            if self.env.is_none() {
                self.env = Some(name);
            }
            self.reload_tree();
        }
        Ok(out)
    }

    /// A pasted curl command replaces request tab `i`'s request. Its literal secrets move into the environment.
    pub fn paste_curl(&mut self, i: usize, text: &str) -> anyhow::Result<Vec<String>> {
        let mut req = import::curl::parse(text)?;
        let moved = self.with_env(|env| secrets::extract_from_request(&mut req, env))?;
        self.replace_request(i, req);
        Ok(import::moved_lines(&moved))
    }

    /// Replace request tab `i`'s request. The tab keeps its name, its file and any send in flight.
    fn replace_request(&mut self, i: usize, mut req: Request) {
        let waker = self.waker.clone();
        let Some(Pane::Request(old)) = self.tabs.get_mut(i) else { return };
        req.name = old.tab.draft.name.clone();
        let tab = OpenTab { draft: req, ..old.tab.clone() };
        let mut fresh = UiTab::from_tab(tab, Latest::new(waker));
        std::mem::swap(&mut fresh.send, &mut old.send);
        fresh.pending = old.pending;
        fresh.response = old.response.take();
        fresh.error = old.error.take();
        *old = fresh;
    }

    /// The Import dialog's Import button: the pasted text, or the chosen file, goes through the matching importer.
    pub fn run_import(&mut self) {
        let Some(state) = &self.import else { return };
        let source = match &state.file {
            Some(path) => std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display())),
            None => Ok(state.text.text.clone()),
        };
        let result = source.map_err(anyhow::Error::msg).and_then(|text| self.import_into_project(&text));
        match result {
            Ok(summary) => {
                self.reload_tree();
                if let Some(state) = self.import.as_mut() {
                    state.summary = Some(summary);
                    state.error = None;
                }
            }
            Err(e) => {
                if let Some(state) = self.import.as_mut() {
                    state.error = Some(format!("{e:#}"));
                }
            }
        }
    }

    /// Write what `text` imports as: a collection, an environment, or a request in the target folder.
    fn import_into_project(&mut self, text: &str) -> anyhow::Result<Vec<String>> {
        match import::import_text(text)? {
            Imported::Collection(mut result) => {
                self.with_env(|env| import::finish(&mut result, env))?;
                import::write_collection(&self.root, &result.collection)?;
                let mut lines = vec![format!("Imported collection {}", result.collection.name)];
                lines.extend(result.summary);
                Ok(lines)
            }
            Imported::Environment(env) => {
                if env.name.trim().is_empty() {
                    anyhow::bail!("The environment has no name");
                }
                if self.project.environments.contains(&env.name) {
                    anyhow::bail!("An environment named {} already exists", env.name);
                }
                store::save_environment(&self.root, &env)?;
                Ok(vec![format!("Imported environment {}", env.name)])
            }
            Imported::Request(mut req) => {
                let moved = self.with_env(|env| secrets::extract_from_request(&mut req, env))?;
                let dir = match self.create_target() {
                    Some(dir) => dir,
                    None => store::create_collection(&self.root, FIRST_COLLECTION)?,
                };
                let path = store::create_request(&dir, &req.name)?;
                store::save_request(&path, &req)?;
                self.reload_tree();
                self.open_file(&path);
                let mut lines = vec![format!("Imported request {}", req.name)];
                lines.extend(import::moved_lines(&moved));
                Ok(lines)
            }
        }
    }

    pub fn start_sync(&mut self) {
        self.sync_hits = None;
        self.syncing = true;
        self.sync_done = "Synced";
        let root = self.root.clone();
        self.sync_work.request(root, |root| git::sync(&root).map_err(|e| format!("{e:#}")));
    }

    /// Pull or push alone, on the same background channel as Sync.
    pub fn start_git(&mut self, pull: bool) {
        self.syncing = true;
        self.sync_done = if pull { "Pulled" } else { "Pushed" };
        self.sync_work.request(self.root.clone(), move |root| {
            (if pull { git::pull(&root) } else { git::push(&root) }).map_err(|e| format!("{e:#}"))
        });
    }

    pub fn request_sync(&mut self) {
        let unsaved = self.tabs.iter().filter(|p| p.is_dirty()).count();
        if unsaved > 0 {
            self.toast(format!("{unsaved} unsaved tab(s) won't be included in this sync"));
        }
        let changed = match git::changed_files(&self.root) {
            Ok(files) => files,
            Err(e) => {
                self.toast_error(format!("{e:#}"));
                return;
            }
        };
        let hits = secrets::scan_files(&self.root, &changed);
        if hits.is_empty() {
            self.start_sync();
        } else {
            self.sync_hits = Some(hits);
        }
    }

    /// Show a message for a few seconds at the bottom right.
    pub fn toast(&mut self, text: impl Into<String>) {
        self.push_toast(text.into(), false);
    }

    pub fn toast_error(&mut self, text: impl Into<String>) {
        self.push_toast(text.into(), true);
    }

    fn push_toast(&mut self, text: String, error: bool) {
        self.next_toast += 1;
        self.toasts.push(Toast { id: self.next_toast, text, error, shown: Instant::now() });
        if self.toasts.len() > 4 {
            self.toasts.remove(0);
        }
    }

    /// Drop toasts whose time is up. Returns true when any went.
    fn expire_toasts(&mut self) -> bool {
        let before = self.toasts.len();
        self.toasts.retain(|t| t.shown.elapsed() < if t.error { ERROR_TOAST_FOR } else { TOAST_FOR });
        before != self.toasts.len()
    }

    /// Number of open tabs with unsaved changes.
    pub fn unsaved(&self) -> usize {
        self.tabs.iter().filter(|p| p.is_dirty()).count()
    }
}

/// Per-frame work: pull widget edits into drafts, collect background answers.
pub fn poll(ws: &mut Workspace) -> bool {
    let mut changed = false;
    settings::keep_blank_rows(ws);
    for pane in &mut ws.tabs {
        let Pane::Request(t) = pane else { continue };
        let before = t.tab.draft.clone();
        t.commit_widgets();
        t.ensure_empty_rows();
        changed |= before != t.tab.draft;
        if let Some(result) = t.send.take() {
            t.pending = false;
            changed = true;
            match result {
                Ok(resp) => {
                    t.response = Some(resp);
                    t.error = None;
                }
                Err(e) => t.error = Some(e),
            }
        }
    }
    if let Some(result) = ws.sync_work.take() {
        ws.syncing = false;
        changed = true;
        match result {
            Ok(SyncOutcome::Synced { .. }) => {
                ws.toast(ws.sync_done);
                if ws.sync_done != "Pushed" {
                    ws.last_synced = Some(now());
                }
                ws.reload_tree();
                ws.reconcile_tabs();
                ws.reload_panes_after_sync();
            }
            Ok(SyncOutcome::Conflict { files }) => ws.conflicts = Some(files),
            Err(e) => ws.toast_error(e),
        }
    }
    if let Some(status) = ws.git_work.take() {
        ws.git = status;
        changed = true;
    }
    changed |= ws.expire_toasts();
    changed
}

pub fn view(s: &App, ws: &Workspace, k: &'static rune_kit::Kit, titlebar_inset: f32, layer: &mut Vec<El>) -> El {
    let toolbar = chrome::toolbar(ws, k, layer);
    let sidebar_content = row_full(sidebar::rail(k)).child(sidebar::panel(ws, k, layer));
    let body = match ws.tabs.get(ws.active) {
        Some(Pane::Request(t)) => request::editor(ws, ws.active, t, k, layer),
        Some(Pane::Scope(_)) => settings::settings_page(ws, ws.active, k, layer),
        Some(Pane::Env(_)) => settings::env_page(ws, ws.active, k),
        None if ws.project.collections.is_empty() => chrome::onboarding(k),
        None => chrome::no_tab(k),
    };
    let main = col()
        .w_full()
        .h_full()
        .child(chrome::tab_strip(ws, k))
        .child(Divider::horizontal().build(k))
        .child(col().w_full().grow(1.0).min_h(0.0).child(body))
        .child(chrome::status_bar(ws, k));
    let shell = SplitView::new(main)
        .sidebar(&s.ws.as_ref().expect("workspace open").sidebar, |s: &mut App| &mut ws_mut(s).sidebar, sidebar_content)
        .toolbar(toolbar)
        .titlebar_inset(titlebar_inset)
        .flat_main(true)
        .build(k);
    chrome::dialogs(ws, k, layer);
    chrome::toasts(ws, k, layer);
    shell
}

/// A row that fills its parent, with `child` as its only child.
fn row_full(child: El) -> El {
    rune::row().w_full().h_full().child(child)
}

pub fn ws_mut(s: &mut App) -> &mut Workspace {
    s.ws.as_mut().expect("workspace open")
}

pub fn on_key(ws: &mut Workspace, key: &rune::KeyEvent) -> bool {
    if key.is_command('t') {
        ws.new_request_here();
        return true;
    }
    // Ctrl+Tab steps through the tabs, Ctrl+Shift+Tab steps back. Ctrl is set on every platform.
    if key.key == rune::Key::Tab && key.mods.ctrl && !ws.tabs.is_empty() {
        let n = ws.tabs.len();
        ws.active = if key.mods.shift { (ws.active + n - 1) % n } else { (ws.active + 1) % n };
        ws.rename = None;
        return true;
    }
    if key.is_command('w') && !ws.tabs.is_empty() {
        ws.request_close(ws.active);
        return true;
    }
    // `cmd` is ⌘ on macOS and Ctrl on Windows and Linux.
    if key.key == rune::Key::Enter && key.mods.cmd && matches!(ws.tabs.get(ws.active), Some(Pane::Request(_))) {
        ws.send(ws.active);
        return true;
    }
    if key.is_command('s') && !ws.tabs.is_empty() {
        let _ = ws.save_tab(ws.active);
        return true;
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::EnvVar;

    fn open(root: &Path) -> Workspace {
        let waker: Waker = std::sync::Arc::new(|| {});
        Workspace::load(root, &crate::appstate::AppState::default(), waker).unwrap()
    }

    /// The request tab at `i`.
    fn request(ws: &Workspace, i: usize) -> &UiTab {
        match &ws.tabs[i] {
            Pane::Request(t) => t,
            _ => panic!("tab {i} is not a request"),
        }
    }

    fn request_mut(ws: &mut Workspace, i: usize) -> &mut UiTab {
        match &mut ws.tabs[i] {
            Pane::Request(t) => t,
            _ => panic!("tab {i} is not a request"),
        }
    }

    /// A project with one request to `url`, opened in tab 0.
    fn project_with_request(url: &str) -> (tempfile::TempDir, Workspace) {
        let dir = tempfile::tempdir().unwrap();
        let col = store::create_collection(dir.path(), "API").unwrap();
        let ping = store::create_request(&col, "Ping").unwrap();
        let mut req = store::read_request(&ping).unwrap();
        req.url = url.into();
        store::save_request(&ping, &req).unwrap();
        let mut ws = open(dir.path());
        ws.open_file(&ping);
        (dir, ws)
    }

    /// A local server that answers `body` after `delay`, and counts the requests it gets.
    fn server(body: &'static str, delay: std::time::Duration) -> (String, std::sync::Arc<std::sync::atomic::AtomicUsize>) {
        let server = tiny_http::Server::http("127.0.0.1:0").unwrap();
        let url = format!("http://{}/", server.server_addr().to_ip().unwrap());
        let hits = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let counted = hits.clone();
        std::thread::spawn(move || {
            for req in server.incoming_requests() {
                counted.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                std::thread::sleep(delay);
                let _ = req.respond(tiny_http::Response::from_string(body));
            }
        });
        (url, hits)
    }

    /// Poll until tab 0's answer lands, or give up after `secs`.
    fn wait_for_answer(ws: &mut Workspace, secs: u64) {
        let until = std::time::Instant::now() + std::time::Duration::from_secs(secs);
        while request(ws, 0).pending && std::time::Instant::now() < until {
            poll(ws);
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        poll(ws);
    }

    #[test]
    fn a_200_answer_is_shown_with_its_body() {
        let (url, _hits) = server("hello", std::time::Duration::ZERO);
        let (_dir, mut ws) = project_with_request(&url);
        ws.send(0);
        wait_for_answer(&mut ws, 5);
        let answer = request(&ws, 0).response.as_ref().expect("the answer is shown");
        assert_eq!(answer.status, 200);
        assert_eq!(answer.body, b"hello");
    }

    #[test]
    fn a_missing_file_is_reported_and_nothing_is_sent() {
        let (url, hits) = server("unused", std::time::Duration::ZERO);
        let (_dir, mut ws) = project_with_request(&url);
        if let Pane::Request(t) = &mut ws.tabs[0] {
            t.body_kind = 4;
            t.binary = TextEdit::new("nope.png");
        }
        ws.send(0);
        wait_for_answer(&mut ws, 1);
        let t = request(&ws, 0);
        assert_eq!(t.error.as_deref(), Some("File not found: nope.png"));
        assert!(!t.pending && t.response.is_none());
        assert_eq!(hits.load(std::sync::atomic::Ordering::SeqCst), 0, "no request left the app");
    }

    #[test]
    fn a_query_typed_into_the_url_moves_to_params_when_sent() {
        let (url, _hits) = server("ok", std::time::Duration::ZERO);
        let (_dir, mut ws) = project_with_request(&url);
        request_mut(&mut ws, 0).url = TextEdit::new(&format!("{url}?a=1&b=two%20words"));
        ws.send(0);
        let t = request(&ws, 0);
        assert_eq!(t.tab.draft.url, url);
        assert_eq!(t.tab.draft.params, [crate::model::KeyValue::new("a", "1"), crate::model::KeyValue::new("b", "two words")]);
        assert_eq!(t.url.text, url);
        assert_eq!(t.params[0].key.text, "a");
        wait_for_answer(&mut ws, 1);
        assert!(request(&ws, 0).response.is_some(), "the request still goes out with its query");
    }

    #[test]
    fn a_cancelled_request_never_shows_its_answer() {
        let (url, _hits) = server("late", std::time::Duration::from_millis(300));
        let (_dir, mut ws) = project_with_request(&url);
        ws.send(0);
        ws.cancel_send(0);
        assert!(!request(&ws, 0).pending);
        std::thread::sleep(std::time::Duration::from_millis(800));
        poll(&mut ws);
        assert!(request(&ws, 0).response.is_none(), "the late answer is dropped");
    }

    #[test]
    fn ctrl_tab_steps_through_the_tabs_and_wraps() {
        let dir = tempfile::tempdir().unwrap();
        let col = store::create_collection(dir.path(), "API").unwrap();
        let ping = store::create_request(&col, "Ping").unwrap();
        let pong = store::create_request(&col, "Pong").unwrap();
        let mut ws = open(dir.path());
        ws.open_file(&ping);
        ws.open_file(&pong);
        ws.active = 0;
        let ctrl = |shift: bool| rune::KeyEvent { key: rune::Key::Tab, mods: rune::Mods { ctrl: true, shift, ..Default::default() } };
        assert!(on_key(&mut ws, &ctrl(false)));
        assert_eq!(ws.active, 1);
        assert!(on_key(&mut ws, &ctrl(false)));
        assert_eq!(ws.active, 0, "the last tab wraps to the first");
        assert!(on_key(&mut ws, &ctrl(true)));
        assert_eq!(ws.active, 1, "Ctrl+Shift+Tab steps back");
    }

    #[test]
    fn new_request_in_empty_project_makes_first_collection_and_opens_tab() {
        let dir = tempfile::tempdir().unwrap();
        let mut ws = open(dir.path());
        assert!(ws.project.collections.is_empty());
        ws.start_create(CreateKind::Request, None);
        assert!(dir.path().join("my-collection/new-request.toml").is_file());
        assert_eq!(ws.tabs.len(), 1);
        assert_eq!(request(&ws, 0).tab.draft.name, "New request");
        assert!(ws.tree.contains("My Collection/New request"));
        assert_eq!(ws.rename.as_ref().map(|r| r.name.text.as_str()), Some("New request"), "the new row is in inline rename");
    }

    #[test]
    fn plus_opens_an_untitled_tab_with_no_file() {
        let dir = tempfile::tempdir().unwrap();
        let mut ws = open(dir.path());
        ws.new_request_here();
        assert_eq!(ws.tabs.len(), 1);
        assert!(request(&ws, 0).tab.path.is_none());
        assert!(request(&ws, 0).tab.is_dirty(), "an untitled tab is unsaved");
        assert!(ws.project.collections.is_empty(), "nothing is written until the tab is saved");
        assert_eq!(ws.active, 0);
    }

    #[test]
    fn saving_an_untitled_tab_asks_for_a_name_and_creates_the_file() {
        let dir = tempfile::tempdir().unwrap();
        let mut ws = open(dir.path());
        ws.new_request_here();
        request_mut(&mut ws, 0).url = TextEdit::new("https://example.test/ping");
        ws.save_tab(0).unwrap();
        assert!(ws.save_as.is_some(), "saving opens the save-as dialog");
        assert!(ws.project.collections.is_empty(), "no file before a name is given");
        ws.save_as.as_mut().unwrap().name = TextEdit::new("   ");
        ws.commit_save_as();
        assert!(ws.save_as.as_ref().is_some_and(|d| d.error.is_some()), "a blank name keeps the dialog open");
        ws.save_as.as_mut().unwrap().name = TextEdit::new("Ping");
        ws.commit_save_as();
        let ping = dir.path().join("my-collection/ping.toml");
        assert!(ping.is_file());
        assert_eq!(store::read_request(&ping).unwrap().url, "https://example.test/ping", "the draft is what gets written");
        assert_eq!(request(&ws, 0).tab.path.as_deref(), Some(ping.as_path()));
        assert!(!request(&ws, 0).tab.is_dirty());
        assert!(ws.save_as.is_none());
        assert!(ws.tree.contains("My Collection/Ping"));
    }

    #[test]
    fn closing_an_untitled_tab_by_saving_closes_it_only_after_the_name_is_given() {
        let dir = tempfile::tempdir().unwrap();
        let mut ws = open(dir.path());
        ws.new_request_here();
        ws.open_save_as(0, true);
        ws.save_as = None;
        assert_eq!(ws.tabs.len(), 1, "cancelling the save keeps the tab and its edits");
        ws.open_save_as(0, true);
        ws.save_as.as_mut().unwrap().name = TextEdit::new("Ping");
        ws.commit_save_as();
        assert!(ws.tabs.is_empty(), "a saved tab that was closing is closed");
    }

    #[test]
    fn reloading_the_tree_does_not_mark_an_untitled_tab_deleted() {
        let dir = tempfile::tempdir().unwrap();
        let mut ws = open(dir.path());
        ws.new_request_here();
        ws.reconcile_tabs();
        assert!(!request(&ws, 0).tab.deleted_on_disk);
    }

    #[test]
    fn new_request_goes_into_the_given_folder() {
        let dir = tempfile::tempdir().unwrap();
        let col = store::create_collection(dir.path(), "Payments API").unwrap();
        let folder = store::create_folder(&col, "Charges").unwrap();
        let mut ws = open(dir.path());
        ws.start_create(CreateKind::Request, Some(folder.clone()));
        assert!(folder.join("new-request.toml").is_file());
        assert!(ws.tree.contains("Payments API/Charges/New request"));
    }

    #[test]
    fn new_collection_and_folder_are_listed_and_renamable() {
        let dir = tempfile::tempdir().unwrap();
        let mut ws = open(dir.path());
        ws.start_create(CreateKind::Collection, None);
        assert!(ws.tree.contains("New collection"), "an empty collection is still listed");
        ws.rename.as_mut().unwrap().name = TextEdit::new("Admin API");
        ws.commit_rename();
        assert!(ws.rename.is_none());
        assert!(ws.tree.contains("Admin API"));

        ws.start_create(CreateKind::Folder, ws.dirs.get("Admin API").cloned());
        ws.rename.as_mut().unwrap().name = TextEdit::new("Users");
        ws.commit_rename();
        assert!(ws.tree.contains("Admin API/Users"), "new folder lands in the collection just made");
    }

    #[test]
    fn rename_to_blank_keeps_the_row_in_rename() {
        let dir = tempfile::tempdir().unwrap();
        let mut ws = open(dir.path());
        ws.start_create(CreateKind::Request, None);
        ws.rename.as_mut().unwrap().name = TextEdit::new("   ");
        ws.commit_rename();
        assert!(ws.rename.is_some(), "rename stays open");
        assert_eq!(ws.tabs.len(), 1, "nothing else changed");
    }

    #[test]
    fn rename_moves_the_file_and_follows_the_open_tab() {
        let dir = tempfile::tempdir().unwrap();
        let col = store::create_collection(dir.path(), "API").unwrap();
        let ping = store::create_request(&col, "Ping").unwrap();
        let mut ws = open(dir.path());
        ws.open_file(&ping);
        ws.start_rename(ping.clone());
        ws.rename.as_mut().unwrap().name = TextEdit::new("Pong");
        ws.commit_rename();
        let pong = col.join("pong.toml");
        assert!(pong.is_file() && !ping.exists());
        assert_eq!(request(&ws, 0).tab.path.as_deref(), Some(pong.as_path()), "the open tab follows the file");
        assert_eq!(request(&ws, 0).tab.draft.name, "Pong");
        assert!(ws.tree.contains("API/Pong"));
    }

    #[test]
    fn duplicate_creates_a_copy_next_to_the_request() {
        let dir = tempfile::tempdir().unwrap();
        let col = store::create_collection(dir.path(), "API").unwrap();
        let ping = store::create_request(&col, "Ping").unwrap();
        let mut ws = open(dir.path());
        ws.duplicate_request(&ping);
        assert!(col.join("ping-copy.toml").is_file());
        assert!(ws.tree.contains("API/Ping copy"));
    }

    #[test]
    fn delete_closes_tabs_under_the_deleted_folder_and_keeps_others() {
        let dir = tempfile::tempdir().unwrap();
        let col = store::create_collection(dir.path(), "API").unwrap();
        let charges = store::create_folder(&col, "Charges").unwrap();
        let inside = store::create_request(&charges, "List").unwrap();
        let keep = store::create_request(&col, "Keep").unwrap();
        let mut ws = open(dir.path());
        ws.open_file(&inside);
        ws.open_file(&keep);
        ws.active = 1;
        ws.delete_node(&charges);
        assert!(!charges.exists());
        assert_eq!(ws.tabs.len(), 1, "the tab inside the deleted folder closes");
        assert_eq!(request(&ws, ws.active).tab.draft.name, "Keep");
    }

    #[test]
    fn closing_a_tab_before_the_active_one_keeps_the_same_tab_active() {
        let dir = tempfile::tempdir().unwrap();
        let col = store::create_collection(dir.path(), "API").unwrap();
        let a = store::create_request(&col, "A").unwrap();
        let b = store::create_request(&col, "B").unwrap();
        let mut ws = open(dir.path());
        ws.open_file(&a);
        ws.open_file(&b);
        assert_eq!(ws.active, 1);
        ws.request_close(0);
        assert_eq!(ws.tabs.len(), 1);
        assert_eq!(request(&ws, ws.active).tab.draft.name, "B");
    }

    #[test]
    fn closing_a_tab_with_unsaved_changes_asks_first() {
        let dir = tempfile::tempdir().unwrap();
        let col = store::create_collection(dir.path(), "API").unwrap();
        let a = store::create_request(&col, "A").unwrap();
        let mut ws = open(dir.path());
        ws.open_file(&a);
        request_mut(&mut ws, 0).tab.draft.name.push('x');
        ws.request_close(0);
        assert_eq!(ws.tabs.len(), 1, "the tab stays open");
        assert_eq!(ws.close_prompt, Some(0));
    }

    #[test]
    fn save_tab_writes_the_draft_and_marks_it_clean() {
        let dir = tempfile::tempdir().unwrap();
        let col = store::create_collection(dir.path(), "API").unwrap();
        let a = store::create_request(&col, "A").unwrap();
        let mut ws = open(dir.path());
        ws.open_file(&a);
        // The URL field is the source of truth; `poll` copies it into the draft every frame, so do that here.
        request_mut(&mut ws, 0).url = TextEdit::new("https://x/saved");
        request_mut(&mut ws, 0).commit_widgets();
        assert_eq!(ws.unsaved(), 1);
        ws.save_tab(0).unwrap();
        assert_eq!(ws.unsaved(), 0);
        assert_eq!(store::read_request(&a).unwrap().url, "https://x/saved");
    }

    #[test]
    fn persist_keeps_request_tabs_and_maps_the_active_one() {
        let dir = tempfile::tempdir().unwrap();
        let col = store::create_collection(dir.path(), "API").unwrap();
        let a = store::create_request(&col, "A").unwrap();
        let b = store::create_request(&col, "B").unwrap();
        let mut ws = open(dir.path());
        ws.open_file(&a);
        ws.open_scope_tab(col.clone());
        ws.open_file(&b);
        // Tabs: request A, settings, request B (active). Only the two requests are kept, and B is the second.
        let mut state = crate::appstate::AppState::default();
        state.touch(dir.path(), 1);
        ws.persist(&mut state);
        let entry = &state.projects[0];
        let folder = store::slug_of(&col);
        assert_eq!(entry.tabs, vec![format!("{folder}/a.toml"), format!("{folder}/b.toml")]);
        assert_eq!(entry.active_tab, Some(1));
    }

    #[test]
    fn untitled_tabs_come_back_with_their_draft_in_their_place() {
        let dir = tempfile::tempdir().unwrap();
        let col = store::create_collection(dir.path(), "API").unwrap();
        let ping = store::create_request(&col, "Ping").unwrap();
        let mut ws = open(dir.path());
        ws.open_file(&ping);
        ws.new_request_here();
        request_mut(&mut ws, 1).url = TextEdit::new("https://kept.test/x");
        ws.commit_request_widgets();
        let mut state = crate::appstate::AppState::default();
        state.touch(dir.path(), 1);
        ws.persist(&mut state);
        let waker: Waker = std::sync::Arc::new(|| {});
        let back = Workspace::load(dir.path(), &state, waker).unwrap();
        assert_eq!(back.tabs.len(), 2);
        assert_eq!(request(&back, 0).tab.path.as_deref(), Some(ping.as_path()));
        assert!(request(&back, 1).tab.path.is_none(), "the second tab is still untitled");
        assert_eq!(request(&back, 1).tab.draft.url, "https://kept.test/x");
        assert_eq!(back.active, 1);
    }

    #[test]
    fn pasting_curl_replaces_the_request_and_moves_the_token_to_an_env() {
        let dir = tempfile::tempdir().unwrap();
        let col = store::create_collection(dir.path(), "API").unwrap();
        let ping = store::create_request(&col, "Ping").unwrap();
        let mut ws = open(dir.path());
        ws.open_file(&ping);
        ws.paste_curl(0, "curl -H 'Authorization: Bearer abc' https://x/items").unwrap();
        let tab = request(&ws, 0);
        assert_eq!(tab.tab.draft.url, "https://x/items");
        assert_eq!(tab.tab.draft.auth, Auth::Bearer { token: "{{token}}".into() });
        assert_eq!(tab.tab.draft.name, "Ping", "the tab keeps its name");
        assert_eq!(tab.url.text, "https://x/items", "the URL field shows the pasted URL");
        assert!(tab.tab.is_dirty(), "the paste is not saved until Ctrl+S");
        assert_eq!(ws.env.as_deref(), Some("default"));
        let env = store::load_environment(dir.path(), "default").unwrap();
        assert!(env.variables.contains(&EnvVar { name: "token".into(), value: "abc".into(), secret: true }));
    }

    #[test]
    fn import_dialog_adds_the_postman_collection_and_lists_the_moves() {
        const POSTMAN: &str = include_str!("../../tests/fixtures/postman_v21.json");
        let dir = tempfile::tempdir().unwrap();
        let mut ws = open(dir.path());
        ws.import = Some(ImportState { text: TextEdit::new(POSTMAN), file: None, error: None, summary: None });
        ws.run_import();
        let state = ws.import.as_ref().unwrap();
        assert_eq!(state.error, None);
        let summary = state.summary.as_ref().unwrap();
        assert_eq!(summary[0], "Imported collection Payments");
        assert!(summary.iter().any(|l| l.starts_with("Moved")), "{summary:?}");
        assert!(ws.tree.contains("Payments"));
    }

    #[test]
    fn import_dialog_turns_a_curl_command_into_a_request_in_the_target_folder() {
        let dir = tempfile::tempdir().unwrap();
        let col = store::create_collection(dir.path(), "API").unwrap();
        let mut ws = open(dir.path());
        ws.target_dir = Some(col.clone());
        ws.import = Some(ImportState { text: TextEdit::new("curl https://x/items"), file: None, error: None, summary: None });
        ws.run_import();
        assert!(col.join("imported-request.toml").is_file());
        assert!(ws.tree.contains("API/Imported request"));
        assert_eq!(ws.tabs.len(), 1, "the new request opens in a tab");
    }

    #[test]
    fn import_dialog_reports_text_it_cannot_read() {
        let dir = tempfile::tempdir().unwrap();
        let mut ws = open(dir.path());
        ws.import = Some(ImportState { text: TextEdit::new("hello"), file: None, error: None, summary: None });
        ws.run_import();
        let state = ws.import.as_ref().unwrap();
        assert!(state.error.as_deref().is_some_and(|e| e.starts_with("Not a curl command")), "{:?}", state.error);
        assert!(state.summary.is_none());
    }

    #[test]
    fn toasts_show_then_expire_by_kind() {
        let dir = tempfile::tempdir().unwrap();
        let mut ws = open(dir.path());
        ws.toast("Saved");
        ws.toast_error("Boom");
        assert!(!ws.expire_toasts(), "fresh toasts stay");
        ws.toasts[0].shown -= Duration::from_secs(5);
        ws.toasts[1].shown -= Duration::from_secs(5);
        assert!(ws.expire_toasts());
        assert_eq!(ws.toasts.iter().map(|t| t.text.as_str()).collect::<Vec<_>>(), ["Boom"], "errors stay longer");
    }
}

#[cfg(test)]
mod folder_variable_send_tests {
    use super::*;
    use crate::model::KeyValue;
    use crate::vars;

    #[test]
    fn request_in_folder_sends_with_the_folder_value() {
        let dir = tempfile::tempdir().unwrap();
        let col = store::create_collection(dir.path(), "Payments API").unwrap();
        let folder = store::create_folder(&col, "Charges").unwrap();
        let ping = store::create_request(&folder, "Ping").unwrap();
        store::save_container(&col, Auth::None, vec![KeyValue::new("baseUrl", "https://api.dev")]).unwrap();
        store::save_container(&folder, Auth::Inherit, vec![KeyValue::new("id", "7")]).unwrap();
        let waker: Waker = std::sync::Arc::new(|| {});
        let ws = Workspace::load(dir.path(), &crate::appstate::AppState::default(), waker).unwrap();
        let (v, _) = ws.vars_for(&ping);
        assert_eq!(vars::substitute("{{baseUrl}}/items/{{id}}", &v), "https://api.dev/items/7");
    }
}

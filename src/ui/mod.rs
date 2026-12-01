//! Rune screens. Everything here is a thin layer over the plain modules; no logic lives only in the UI.

pub mod chrome;
pub mod projects;
pub mod request;
pub mod settings;
pub mod sidebar;
pub mod workspace;

use crate::appstate::{self, AppState};
use crate::git;
use crate::model::{Auth, KeyValue};
use crate::store;
use rune::{AppSpec, Cx, El, FileDialogOptions, TextEdit, Tx, Waker, col, row};
use rune_kit::{Button, ButtonVariant, Dialog, Kit, TextInput};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Clone, Copy, PartialEq)]
pub enum Screen {
    Projects,
    Workspace,
}

pub fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

pub struct App {
    pub screen: Screen,
    pub app_state: AppState,
    pub state_path: PathBuf,
    pub search: TextEdit,
    pub clone_url: TextEdit,
    pub clone_dest: Option<PathBuf>,
    pub clone_open: bool,
    pub clone_busy: bool,
    pub notice: Option<String>,
    pub statuses: HashMap<PathBuf, String>,
    pub waker: Option<Waker>,
    pub clone_work: Option<rune::Latest<Result<PathBuf, String>>>,
    pub status_work: Option<rune::Latest<Vec<(PathBuf, String)>>>,
    pub ws: Option<workspace::Workspace>,
}

fn init() -> App {
    let state_path = appstate::state_path().unwrap_or_else(|| PathBuf::from("projects.toml"));
    App {
        screen: Screen::Projects,
        app_state: appstate::load(&state_path),
        state_path,
        search: TextEdit::new(""),
        clone_url: TextEdit::new(""),
        clone_dest: None,
        clone_open: false,
        clone_busy: false,
        notice: None,
        statuses: HashMap::new(),
        waker: None,
        clone_work: None,
        status_work: None,
        ws: None,
    }
}

fn setup(s: &mut App, waker: Waker) {
    s.clone_work = Some(rune::Latest::new(waker.clone()));
    s.status_work = Some(rune::Latest::new(waker.clone()));
    s.waker = Some(waker);
    s.refresh_statuses();
}

impl App {
    pub fn save(&self) {
        if let Err(e) = appstate::save(&self.state_path, &self.app_state) {
            eprintln!("could not save app state: {e:#}");
        }
    }

    /// Save the open workspace's tabs and environment choice to app state.
    pub fn persist_workspace(&mut self) {
        let mut state = std::mem::take(&mut self.app_state);
        if let Some(ws) = self.ws.as_mut() {
            ws.commit_request_widgets();
            ws.persist(&mut state);
        }
        self.app_state = state;
        self.save();
    }

    /// Ask for every project's status in the background; rows show "…" until it lands.
    pub fn refresh_statuses(&mut self) {
        let paths: Vec<PathBuf> = self.app_state.projects.iter().map(|p| p.path.clone()).collect();
        if let Some(work) = &self.status_work {
            work.request(paths, |paths| paths.into_iter().map(|p| {
                let status = git::project_status(&p).to_string();
                (p, status)
            }).collect());
        }
    }

    /// Add a project to the list and open it.
    pub fn open_project(&mut self, path: &Path) {
        if !path.is_dir() {
            self.notice = Some(format!("Folder not found: {}", path.display()));
            return;
        }
        self.app_state.touch(path, now());
        self.save();
        let Some(waker) = self.waker.clone() else { return };
        match workspace::Workspace::load(path, &self.app_state, waker) {
            Ok(ws) => {
                self.ws = Some(ws);
                self.screen = Screen::Workspace;
                self.notice = None;
            }
            Err(e) => self.notice = Some(format!("{e:#}")),
        }
        self.refresh_statuses();
    }

    pub fn open_existing(&mut self, path: PathBuf) {
        if !git::is_repo(&path) {
            self.notice = Some("Not a git repository".into());
            return;
        }
        self.open_project(&path);
    }

    pub fn create_new(&mut self, path: PathBuf) {
        match git::init(&path) {
            Ok(()) => self.open_project(&path),
            Err(e) => self.notice = Some(format!("{e:#}")),
        }
    }

    pub fn remove_project(&mut self, path: &Path) {
        self.app_state.remove(path);
        self.save();
        self.refresh_statuses();
    }
}

/// Sky-blue (or its darker light-mode form) on text, icons, focus rings and contrast buttons, with `ink` on top of it.
fn accent_tokens(k: &mut Kit, accent: rune::Color, ink: rune::Color) {
    k.c.text_accent = accent;
    k.c.icon_accent = accent;
    k.c.bg_accent = accent;
    k.c.border_focus = accent;
    k.c.bg_contrast = accent;
    k.c.text_contrast = ink;
}

/// The fill of open popups (menus and dropdowns): navy on dark, white on light. Without it the theme's
/// popup backdrop shows through as black.
/// rune-kit pads only a dialog's header, so its body gets the same 16pt inset here.
pub fn dialog_body(children: impl IntoIterator<Item = El>) -> El {
    col().w_full().gap(12.0).px(16.0).pb(16.0).children(children)
}

pub fn popup_fill(k: &Kit) -> rune::Color {
    let hex = |h: &str| rune::color::hex(h).expect("valid colour");
    if k.dark { hex("#1A2740") } else { hex("#FFFFFF") }
}

fn kit(dark: bool) -> &'static Kit {
    static D: std::sync::OnceLock<Kit> = std::sync::OnceLock::new();
    static L: std::sync::OnceLock<Kit> = std::sync::OnceLock::new();
    if dark { D.get_or_init(|| design(Kit::neutral(true))) } else { L.get_or_init(|| design(Kit::neutral(false))) }
}

/// The app's look on the kit's neutral theme: dark navy surfaces with a sky-blue accent, fields that read as controls,
/// and a light theme with the same accent darkened enough for contrast on white.
fn design(mut k: Kit) -> Kit {
    let edge = if k.dark { rune::oklcha(1.0, 0.0, 0.0, 0.16) } else { rune::oklcha(0.0, 0.0, 0.0, 0.16) };
    let hex = |h: &str| rune::color::hex(h).expect("valid colour");
    if k.dark {
        let accent = hex("#5EC8F2");
        k.c.page = hex("#0B1220");
        // The shell (title bar, sidebar) fills with bg_deep; left unset it is the neutral theme's black.
        k.c.bg_deep = hex("#0B1220");
        k.c.bg_base = hex("#111A2B");
        k.c.layer_01 = hex("#0E1626");
        k.c.surface_base = hex("#0E1626");
        k.c.surface_raised_base = hex("#17233A");
        accent_tokens(&mut k, accent, hex("#06121E"));
    } else {
        let accent = hex("#0A6E9E");
        k.c.page = hex("#EEF3F9");
        k.c.bg_deep = hex("#EEF3F9");
        k.c.bg_base = hex("#FFFFFF");
        k.c.layer_01 = hex("#FFFFFF");
        k.c.surface_base = hex("#F7FAFD");
        k.c.surface_raised_base = hex("#FFFFFF");
        accent_tokens(&mut k, accent, hex("#FFFFFF"));
    }
    k.c.border_strong = edge;
    // Text fields get a visible ring (the kit's own `with_input` hook), not the faint default.
    k.elevation = k.elevation.with_input(vec![rune::Shadow { spread: 0.5, color: edge, ..Default::default() }]);
    k
}

fn view(s: &App, cx: &mut Cx<App>) -> El {
    let k = kit(cx.system_dark());
    let mut layer = Vec::new();
    let body = match (s.screen, &s.ws) {
        (Screen::Workspace, Some(ws)) => workspace::view(s, ws, k, cx.titlebar_inset(), &mut layer),
        _ => projects::view(s, k, &mut layer),
    };
    rune_kit::root(col().w_full().h_full().fill(k.c.page).child(body), layer)
}

/// Background answers land here, on the UI thread.
fn poll(s: &mut App, _t: f64, _tx: &mut Tx) -> bool {
    let mut changed = false;
    if let Some(work) = &s.status_work
        && let Some(list) = work.take()
    {
        s.statuses = list.into_iter().collect();
        changed = true;
    }
    if let Some(work) = &s.clone_work
        && let Some(result) = work.take()
    {
        s.clone_busy = false;
        changed = true;
        match result {
            Ok(path) => {
                s.clone_open = false;
                s.clone_url = TextEdit::new("");
                s.clone_dest = None;
                s.open_project(&path);
            }
            Err(message) => s.notice = Some(message),
        }
    }
    if let Some(ws) = s.ws.as_mut() {
        changed |= workspace::poll(ws);
    }
    changed
}

fn on_key(s: &mut App, key: &rune::KeyEvent, _tx: &mut Tx) -> bool {
    match &mut s.ws {
        Some(ws) => workspace::on_key(ws, key),
        None => false,
    }
}

/// Clone dialog: URL, destination folder (picked by the user), and the Clone button.
pub fn clone_dialog(s: &App, k: &Kit, layer: &mut Vec<El>) {
    if !s.clone_open {
        return;
    }
    let dest = s.clone_dest.as_ref().map(|p| p.display().to_string()).unwrap_or_else(|| "No folder chosen".into());
    let ready = !s.clone_busy && !s.clone_url.text.trim().is_empty() && s.clone_dest.is_some();
    let mut clone_button = Button::new(if s.clone_busy { "Cloning…" } else { "Clone" }).variant(ButtonVariant::Contrast).build(k);
    if ready {
        clone_button = clone_button.on_press_tx(|s: &mut App, _tx: &mut Tx| {
            let url = s.clone_url.text.trim().to_string();
            let Some(dest) = s.clone_dest.clone() else { return };
            s.clone_busy = true;
            s.notice = None;
            if let Some(work) = &s.clone_work {
                work.request(url, move |url| {
                    git::clone(&url, &dest).map(|_| dest.clone()).map_err(|e| format!("{e:#}"))
                });
            }
        });
    }
    let body = col()
        .gap(10.0)
        .child(TextInput::new(&s.clone_url).placeholder("Repository URL").width(None).on_edit(|s: &mut App| &mut s.clone_url).build(k))
        .child(
            row()
                .gap(8.0)
                .center_y()
                .child(Button::new("Choose folder…").variant(ButtonVariant::Outline).build(k).on_press_tx(|_s: &mut App, tx: &mut Tx| {
                    tx.open_folder(FileDialogOptions { title: "Choose an empty folder".into(), ..Default::default() }, |s: &mut App, result, _tx| {
                        match result {
                            Ok(Some(path)) => s.clone_dest = Some(path),
                            Ok(None) => {}
                            Err(e) => s.notice = Some(e.to_string()),
                        }
                    });
                }))
                .child(rune::text(dest).font(k.ty.mono).color(k.c.text_weak).truncate()),
        )
        .child(match &s.notice {
            Some(n) => rune::text(n.clone()).color(k.c.danger.icon).wrap(),
            None => rune::text("").font(k.ty.text_small),
        })
        .child(
            row()
                .gap(8.0)
                .justify_end()
                .w_full()
                .child(Button::new("Cancel").variant(ButtonVariant::Ghost).on_press(|s: &mut App| s.clone_open = false).build(k))
                .child(clone_button),
        );
    Dialog::new("clone", "Clone project")
        .open(true)
        .width(460.0)
        .fit()
        .description("Clones a git repository into an empty folder and adds it to the list.")
        .child(dialog_body([body]))
        .on_close(|s: &mut App| s.clone_open = false)
        .build(k, layer);
}

/// Traffic lights centred in the 48-point title band `SplitView` draws (its docs give this position).
const CHROME: rune::Chrome = rune::Chrome { full_size_content: true, traffic_lights: Some((16.0, 17.0)), drag_regions: false };

/// Headless scenes: an empty throwaway project under the temp dir (never the user's real project list).
fn open_scratch_project(s: &mut App, name: &str) {
    let dir = std::env::temp_dir().join(format!("serenia-scene-{name}"));
    let _ = std::fs::remove_dir_all(&dir);
    if std::fs::create_dir_all(&dir).is_err() {
        return;
    }
    s.state_path = dir.join("state.toml");
    s.app_state = AppState::default();
    if s.waker.is_none() {
        s.waker = Some(std::sync::Arc::new(|| {}));
    }
    s.open_project(&dir);
}

/// Headless settings scene: a collection, or a folder inside one, each with two variables, settings open on `section`.
fn open_settings_scene(s: &mut App, name: &str, folder: bool, section: usize) {
    open_scratch_project(s, name);
    let Some(root) = s.ws.as_ref().map(|ws| ws.root.clone()) else { return };
    let Ok(col) = store::create_collection(&root, "Payments API") else { return };
    let target = if folder { store::create_folder(&col, "Charges").unwrap_or_else(|_| col.clone()) } else { col.clone() };
    let vars = vec![KeyValue::new("baseUrl", "https://api.dev"), KeyValue { key: "limit".into(), value: "20".into(), enabled: false }];
    let _ = store::save_container(&target, if folder { Auth::Inherit } else { Auth::None }, vars);
    s.open_project(&root);
    if let Some(ws) = s.ws.as_mut() {
        ws.open_scope_tab(target);
        if let Some(workspace::Pane::Scope(edit)) = ws.tabs.last_mut() {
            edit.section = section;
        }
    }
}

/// A project with one collection holding one request, its request tab open.
fn open_request_scene(s: &mut App, name: &str) -> Option<PathBuf> {
    open_scratch_project(s, name);
    let root = s.ws.as_ref().map(|ws| ws.root.clone())?;
    let col = store::create_collection(&root, "Payments API").ok()?;
    let ping = store::create_request(&col, "Ping").ok()?;
    s.open_project(&root);
    if let Some(ws) = s.ws.as_mut() {
        ws.open_file(&ping);
    }
    Some(ping)
}

pub fn run() {
    rune::App::new(AppSpec::<App> {
        scenes: &[
            ("folder-settings", |s| open_settings_scene(s, "folder-settings", true, 1)),
            ("collection-settings", |s| open_settings_scene(s, "collection-settings", false, 1)),
            ("request-tab", |s| {
                open_request_scene(s, "request-tab");
            }),
            ("tree-menu", |s| {
                if let Some(col) = open_request_scene(s, "tree-menu").and_then(|_| s.ws.as_ref().map(|ws| ws.project.collections[0].path.clone()))
                    && let Some(ws) = s.ws.as_mut() {
                        ws.node_menu = Some(workspace::NodeMenu { path: col, at: Some((140.0, 170.0)) });
                    }
            }),
            ("rename", |s| {
                if let Some(ping) = open_request_scene(s, "rename")
                    && let Some(ws) = s.ws.as_mut() {
                        ws.start_rename(ping);
                    }
            }),
            ("delete-confirm", |s| {
                if open_request_scene(s, "delete-confirm").is_some()
                    && let Some(ws) = s.ws.as_mut() {
                        ws.confirm_delete = Some(ws.project.collections[0].path.clone());
                    }
            }),
            ("environments", |s| {
                open_scratch_project(s, "environments");
                if let Some(ws) = s.ws.as_mut() {
                    ws.open_env_tab(None);
                    if let Some(workspace::Pane::Env(edit)) = ws.tabs.last_mut() {
                        edit.name = TextEdit::new("Staging");
                        edit.vars.insert(0, settings::VarRow { name: TextEdit::new("baseUrl"), value: TextEdit::new("https://staging.api"), secret: false });
                        edit.vars.insert(1, settings::VarRow { name: TextEdit::new("token"), value: TextEdit::new("sk_1"), secret: true });
                    }
                }
            }),
            ("projects", |_| {}),
            ("projects-search", |s| s.search = TextEdit::new("pay")),
            ("clone", |s| s.clone_open = true),
            ("onboarding", |s| open_scratch_project(s, "onboarding")),
            ("create-request", |s| {
                open_scratch_project(s, "create-request");
                if let Some(ws) = s.ws.as_mut() {
                    ws.start_create(workspace::CreateKind::Request, None);
                }
            }),
        ],
        setup: Some(setup),
        poll: Some(poll),
        on_key: Some(on_key),
        ..AppSpec::new("Serenia", (1280.0, 800.0), init, view)
    })
    .chrome(CHROME)
    // Untitled drafts exist only in app state, so write them out before the window goes.
    .on_close(|s: &mut App, _: &mut Tx| s.persist_workspace())
    .run();
}

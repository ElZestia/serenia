//! The request tab: breadcrumb, method and URL, sub-tabs for params, auth, headers and body, and the response pane below.
//! The rules (what a tab holds, dirty state, how a URL resolves) live in `tabs`, `vars` and `auth`; this file only draws them.

use super::App;
use super::workspace::{Workspace, ws_mut};
use crate::auth;
use crate::http::{self, Response};
use crate::import;
use crate::model::{ApiKeyIn, Auth, Body, FormField, FormKind, KeyValue};
use crate::tabs::OpenTab;
use crate::vars;
use rune::{Cursor, Drag, El, FileDialogOptions, Latest, Phase, ScrollSpec, Span, TextEdit, Tx, col, el, row, text};
use std::path::Path;
use rune_kit::{Button, ButtonVariant, Kit, SegmentedControl, Select, TextArea, TextInput};

pub const AUTH_KINDS: &[&str] = &["Inherit", "No auth", "Bearer token", "Basic", "API key"];
pub const BODY_KINDS: &[&str] = &["None", "Raw", "Urlencoded", "Form data", "Binary"];

/// Which key/value grid a row belongs to: params and headers, or the urlencoded and form-data bodies.
#[derive(Clone, Copy, PartialEq)]
pub enum Grid {
    Params,
    Headers,
    Encoded,
    Form,
}
pub const METHODS: &[&str] = &["GET", "POST", "PUT", "PATCH", "DELETE", "HEAD", "OPTIONS"];

/// The response pane's starting height, and the range the divider drags it through.
pub const RESPONSE_HEIGHT: f32 = 300.0;
pub const RESPONSE_MIN: f32 = 120.0;
pub const RESPONSE_MAX: f32 = 900.0;

/// One key/value row in the Params or Headers grid.
pub struct KvRow {
    pub key: TextEdit,
    pub value: TextEdit,
    pub enabled: bool,
    /// Form-data rows only: the value is a file path rather than text.
    pub file: bool,
}

impl KvRow {
    pub fn from(kv: &KeyValue) -> Self {
        Self { key: TextEdit::new(&kv.key), value: TextEdit::new(&kv.value), enabled: kv.enabled, file: false }
    }
    pub fn from_field(f: &FormField) -> Self {
        Self { key: TextEdit::new(&f.key), value: TextEdit::new(&f.value), enabled: f.enabled, file: f.kind == FormKind::File }
    }
    pub fn empty() -> Self {
        Self::from(&KeyValue { key: String::new(), value: String::new(), enabled: true })
    }
}

/// A request tab plus its editor widgets and per-tab send state.
pub struct UiTab {
    pub tab: OpenTab,
    pub url: TextEdit,
    pub params: Vec<KvRow>,
    pub headers: Vec<KvRow>,
    pub auth_kind: usize,
    pub auth_a: TextEdit,
    pub auth_b: TextEdit,
    pub auth_open: bool,
    pub body_kind: usize,
    pub body: TextEdit,
    /// The urlencoded body's fields.
    pub encoded: Vec<KvRow>,
    /// The form-data body's fields.
    pub form: Vec<KvRow>,
    /// The binary body's file path.
    pub binary: TextEdit,
    pub response: Option<Response>,
    pub error: Option<String>,
    pub pending: bool,
    pub send: Latest<Result<Response, String>>,
}

/// The auth editor's state: the type's index in `AUTH_KINDS` and up to two text fields.
pub fn auth_fields(auth: &Auth) -> (usize, String, String) {
    let index = match auth {
        Auth::Inherit => 0,
        Auth::None => 1,
        Auth::Bearer { .. } => 2,
        Auth::Basic { .. } => 3,
        Auth::ApiKey { .. } => 4,
    };
    let (a, b) = match auth {
        Auth::Bearer { token } => (token.clone(), String::new()),
        Auth::Basic { username, password } => (username.clone(), password.clone()),
        Auth::ApiKey { key, value, .. } => (key.clone(), value.clone()),
        _ => (String::new(), String::new()),
    };
    (index, a, b)
}

/// Auth from the editor's state. `prev` keeps an API key's location, which the editor does not offer.
pub fn auth_from_fields(prev: &Auth, kind: usize, a: &str, b: &str) -> Auth {
    let (a, b) = (a.to_string(), b.to_string());
    match kind {
        0 => Auth::Inherit,
        1 => Auth::None,
        2 => Auth::Bearer { token: a },
        3 => Auth::Basic { username: a, password: b },
        _ => {
            let location = match prev {
                Auth::ApiKey { location, .. } => *location,
                _ => ApiKeyIn::Header,
            };
            Auth::ApiKey { key: a, value: b, location }
        }
    }
}

impl UiTab {
    /// Widgets from a tab's draft.
    pub fn from_tab(tab: OpenTab, send: Latest<Result<Response, String>>) -> Self {
        let mut ui = Self {
            tab,
            url: TextEdit::new(""),
            params: vec![],
            headers: vec![],
            auth_kind: 0,
            auth_a: TextEdit::new(""),
            auth_b: TextEdit::new(""),
            auth_open: false,
            body_kind: 0,
            body: TextEdit::new(""),
            encoded: vec![],
            form: vec![],
            binary: TextEdit::new(""),
            response: None,
            error: None,
            pending: false,
            send,
        };
        ui.load_widgets();
        ui
    }

    /// Reset the editor widgets from the draft, e.g. after the file changed on disk under a clean tab.
    pub fn load_widgets(&mut self) {
        // Requests saved with a query in the URL show it in Params. Both copies change, so the tab is not left dirty.
        if self.tab.draft.url.contains('?') {
            http::move_query_to_params(&mut self.tab.draft);
            http::move_query_to_params(&mut self.tab.saved);
        }
        let d = self.tab.draft.clone();
        let (auth_kind, auth_a, auth_b) = auth_fields(&d.auth);
        self.url = TextEdit::new(&d.url);
        self.params = d.params.iter().map(KvRow::from).chain(std::iter::once(KvRow::empty())).collect();
        self.headers = d.headers.iter().map(KvRow::from).chain(std::iter::once(KvRow::empty())).collect();
        self.auth_kind = auth_kind;
        self.auth_a = TextEdit::new(&auth_a);
        self.auth_b = TextEdit::new(&auth_b);
        self.body_kind = match d.body {
            Body::None => 0,
            Body::Raw { .. } => 1,
            Body::Urlencoded { .. } => 2,
            Body::FormData { .. } => 3,
            Body::Binary { .. } => 4,
        };
        self.body = TextEdit::new(match &d.body {
            Body::Raw { text, .. } => text,
            _ => "",
        });
        self.encoded = match &d.body {
            Body::Urlencoded { fields } => fields.iter().map(KvRow::from).collect(),
            _ => vec![],
        };
        self.form = match &d.body {
            Body::FormData { fields } => fields.iter().map(KvRow::from_field).collect(),
            _ => vec![],
        };
        self.binary = TextEdit::new(match &d.body {
            Body::Binary { path } => path,
            _ => "",
        });
    }

    /// Copy the widgets into the draft (called every frame, so dirty state is always current).
    pub fn commit_widgets(&mut self) {
        let d = &mut self.tab.draft;
        d.url = self.url.text.clone();
        d.params = kv_rows(&self.params);
        d.headers = kv_rows(&self.headers);
        d.auth = auth_from_fields(&d.auth, self.auth_kind, &self.auth_a.text, &self.auth_b.text);
        d.body = match self.body_kind {
            1 => {
                let content_type = match &d.body {
                    Body::Raw { content_type, .. } => content_type.clone(),
                    _ => "application/json".into(),
                };
                Body::Raw { content_type, text: self.body.text.clone() }
            }
            2 => Body::Urlencoded { fields: kv_rows(&self.encoded) },
            3 => {
                // The UI has no content-type field, so keep the one each field already had.
                let old: &[FormField] = match &d.body {
                    Body::FormData { fields } => fields,
                    _ => &[],
                };
                let fields = self
                    .form
                    .iter()
                    .filter(|r| !(r.key.text.is_empty() && r.value.text.is_empty()))
                    .map(|r| {
                        let kind = if r.file { FormKind::File } else { FormKind::Text };
                        let content_type = old.iter().find(|f| f.key == r.key.text && f.kind == kind).and_then(|f| f.content_type.clone());
                        FormField { key: r.key.text.clone(), value: r.value.text.clone(), kind, content_type, enabled: r.enabled }
                    })
                    .collect();
                Body::FormData { fields }
            }
            4 => Body::Binary { path: self.binary.text.clone() },
            _ => Body::None,
        };
    }

    pub fn ensure_empty_rows(&mut self) {
        for rows in [&mut self.params, &mut self.headers, &mut self.encoded, &mut self.form] {
            if rows.last().is_none_or(|r| !(r.key.text.is_empty() && r.value.text.is_empty())) {
                rows.push(KvRow::empty());
            }
        }
    }

    fn grid_rows(&mut self, grid: Grid) -> &mut Vec<KvRow> {
        match grid {
            Grid::Params => &mut self.params,
            Grid::Headers => &mut self.headers,
            Grid::Encoded => &mut self.encoded,
            Grid::Form => &mut self.form,
        }
    }
}

/// The rows with a key or value, as the request stores them. Blank rows are the editor's spare row.
fn kv_rows(rows: &[KvRow]) -> Vec<KeyValue> {
    rows.iter()
        .filter(|r| !(r.key.text.is_empty() && r.value.text.is_empty()))
        .map(|r| KeyValue { key: r.key.text.clone(), value: r.value.text.clone(), enabled: r.enabled })
        .collect()
}

/// A file path as a request stores it: relative to the project when the file is inside it, so the project still works when moved.
fn stored_path(root: &Path, path: &Path) -> String {
    path.strip_prefix(root).unwrap_or(path).to_string_lossy().into_owned()
}

/// A warning under a file path that the project cannot find, or nothing.
fn missing_file(k: &Kit, root: &Path, stored: &str) -> Option<El> {
    if stored.is_empty() || http::resolve_file_path(root, stored).is_file() {
        return None;
    }
    Some(text(format!("File not found: {stored}")).font(k.ty.text_small).color(k.c.warning.icon))
}

/// "Choose file…": opens the system picker and hands the chosen path to `apply` for tab `idx`.
fn choose_file(k: &Kit, idx: usize, apply: impl Fn(&mut UiTab, String) + Clone + 'static) -> El {
    Button::new("Choose file…").variant(ButtonVariant::Outline).build(k).on_press_tx(move |_s: &mut App, tx: &mut Tx| {
        let apply = apply.clone();
        tx.open_file(FileDialogOptions { title: "Choose a file".into(), ..Default::default() }, move |s: &mut App, result, _tx| {
            let root = ws_mut(s).root.clone();
            match result {
                Ok(Some(path)) => apply(request_mut(s, idx), stored_path(&root, &path)),
                Ok(None) => {}
                Err(e) => ws_mut(s).toast_error(e.to_string()),
            }
        });
    })
}

/// Rows with a key or value, not counting the blank row at the end.
fn filled(rows: &[KvRow]) -> usize {
    rows.iter().filter(|r| !(r.key.text.is_empty() && r.value.text.is_empty())).count()
}

pub fn method_color(k: &Kit, m: &str) -> rune::Color {
    match m {
        "GET" => rune::color::hex("#3fb950").unwrap(),
        "POST" => rune::color::hex("#d29922").unwrap(),
        "PUT" => rune::color::hex("#58a6ff").unwrap(),
        "PATCH" => rune::color::hex("#a371f7").unwrap(),
        "DELETE" => rune::color::hex("#f85149").unwrap(),
        "!" => k.c.danger.icon,
        _ => rune::color::hex("#8b949e").unwrap(),
    }
}

pub fn method_tag(k: &Kit, m: &str) -> El {
    text(if m == "!" { "⚠".to_string() } else { m.to_string() }).font(k.ty.text_xsmall_medium).color(method_color(k, m))
}

/// The breadcrumb for a request file: its collection, folders and name, e.g. "Payments API / Charges / Ping".
pub fn breadcrumb(ws: &Workspace, path: &std::path::Path) -> String {
    match ws.paths.iter().find(|(_, p)| p.as_path() == path) {
        Some((id, _)) => id.replace('\u{200b}', "").split('/').collect::<Vec<_>>().join(" / "),
        None => path.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
    }
}

/// The request tab at `idx`: breadcrumb, URL bar, the sends-to line, warnings, sub-tabs and the response below.
pub fn editor(ws: &Workspace, idx: usize, t: &UiTab, k: &Kit, layer: &mut Vec<El>) -> El {
    let c = &k.c;
    let path = t.tab.path.clone().unwrap_or_else(|| ws.root.clone());
    let (vars_now, chain) = ws.vars_for(&path);

    let method = t.tab.draft.method.clone();
    let select = || Select::new("method", METHODS).label("Method").current(Some(method.as_str())).open(ws.method_open).width(104.0);
    // Select has no value-color option, so the trigger gets a kit whose base text is the method
    // color; the listbox below uses the plain kit so its options keep the normal text color.
    let mut tinted = k.clone();
    tinted.c.text_base = method_color(k, &method);
    let method_select = select()
        .on_toggle(|s: &mut App| ws_mut(s).method_open = !ws_mut(s).method_open)
        .trigger(&tinted)
        .has_popup(rune::HasPopup::Listbox)
        .controls("method-content");
    // Built only for the listbox it pushes onto `layer`; its own trigger is the one above.
    let _ = select()
        .surface_fill(super::popup_fill(k))
        .on_close(|s: &mut App| ws_mut(s).method_open = false)
        .on_choose(move |s: &mut App, v: &str, _| {
            let ws = ws_mut(s);
            ws.method_open = false;
            if let Some(super::workspace::Pane::Request(t)) = ws.tabs.get_mut(idx) {
                t.tab.draft.method = v.to_string();
            }
        })
        .build(k, layer);
    let url_spans = var_spans(k, &t.url.text, &vars_now);
    let url_input = TextInput::new(&t.url)
        .placeholder("Enter URL")
        .width(None)
        .text_style(k.ty.mono)
        .spans(url_spans)
        .on_edit(move |s: &mut App| match &mut ws_mut(s).tabs[idx] {
            super::workspace::Pane::Request(t) => &mut t.url,
            _ => unreachable!("tab {idx} is a request"),
        })
        .on_submit(move |s: &mut App, _| ws_mut(s).send(idx))
        .on_input_paste(move |s: &mut App, content, _| {
            let text = content.text();
            if import::detect(text) != import::Kind::Curl {
                return false;
            }
            let ws = ws_mut(s);
            let message = match ws.paste_curl(idx, text) {
                Ok(lines) if lines.is_empty() => "Pasted the curl command".to_string(),
                Ok(lines) => lines.join(" · "),
                Err(e) => format!("{e:#}"),
            };
            ws.toast(message);
            s.persist_workspace();
            true
        })
        .build(k)
        .key("url-input");
    let send_label = if t.pending { "Cancel" } else { "Send" };
    let send_button = Button::new(send_label).variant(ButtonVariant::Contrast).on_press(move |s: &mut App| {
        let ws = ws_mut(s);
        if ws.tabs.get(idx).is_some_and(|p| matches!(p, super::workspace::Pane::Request(t) if t.pending)) {
            ws.cancel_send(idx);
        } else {
            ws.send(idx);
        }
    });
    let mut url_bar = row().w_full().gap(8.0).center_y().child(method_select).child(col().grow(1.0).min_w(0.0).child(url_input));
    if t.tab.is_dirty() {
        url_bar = url_bar.child(Button::new("Save").variant(ButtonVariant::Outline).on_press(move |s: &mut App| {
            let _ = ws_mut(s).save_tab(idx);
        }).build(k).key("save-request"));
    }
    url_bar = url_bar.child(Button::new("Copy cURL").variant(ButtonVariant::Ghost).build(k).on_press_tx(move |s: &mut App, tx: &mut rune::Tx| {
        let ws = ws_mut(s);
        match ws.curl_for(idx) {
            Ok(cmd) => {
                tx.copy(cmd);
                ws.toast("Copied as cURL");
            }
            Err(e) => ws.toast_error(format!("{e:#}")),
        }
    }));
    url_bar = url_bar.child(send_button.build(k));

    let mut draft = t.tab.draft.clone();
    draft.url = t.url.text.clone();
    let unresolved = vars::unresolved_in_request(&draft, &vars_now);
    let mut top = col()
        .w_full()
        .padding(14.0)
        .gap(10.0)
        .child(text(breadcrumb(ws, &path)).font(k.ty.text_small).color(c.text_faint).truncate())
        .child(url_bar);
    let sends = if t.url.text.trim().is_empty() {
        text("Type a URL to send a request.").font(k.ty.text_small).color(c.text_faint)
    } else {
        row()
            .w_full()
            .gap(8.0)
            .center_y()
            .child(text("SENDS TO").font(k.ty.text_xsmall_medium).color(c.text_faint))
            .child(text(vars::substitute(&http::display_url(&t.url.text, &kv_rows(&t.params)), &vars_now)).font(k.ty.mono).color(c.text_weak).truncate().grow(1.0).min_w(0.0))
    };
    top = top.child(sends);
    if !unresolved.is_empty() {
        let env = ws.env.clone().map_or("no environment selected".to_string(), |e| format!("the {e} environment"));
        top = top.child(
            row()
                .w_full()
                .gap(8.0)
                .center_y()
                .px(12.0)
                .py(8.0)
                .radius(7.0)
                .fill(rune::color::hex("#2E2519").expect("valid colour"))
                .border(1.0, rune::color::hex("#5A4325").expect("valid colour"))
                .child(text(format!("Not set in {env}: {}", unresolved.join(", "))).font(k.ty.text_small).color(rune::color::hex("#F0C98A").expect("valid colour")).grow(1.0).min_w(0.0).wrap())
                .child(Button::new("Open Environments").variant(ButtonVariant::Ghost).on_press(|s: &mut App| ws_mut(s).show_environments()).build(k)),
        );
    }
    if let Some(err) = &t.error {
        top = top.child(text(err.clone()).font(k.ty.text_small).color(c.danger.icon).wrap());
    }

    let counts = [Some(filled(&t.params)), None, Some(filled(&t.headers)), None];
    let mut request = col().w_full().grow(1.0).min_h(120.0).padding(14.0).gap(12.0).child(subtabs(ws, &counts, k));
    request = request.child(match ws.section {
        0 => kv_grid(k, &t.params, Grid::Params, idx, &ws.root, &vars_now),
        1 => auth_panel(t, &chain, k, layer, idx),
        2 => kv_grid(k, &t.headers, Grid::Headers, idx, &ws.root, &vars_now),
        _ => body_panel(t, k, idx, &ws.root, &vars_now),
    });

    col()
        .w_full()
        .h_full()
        .child(top)
        .child(rune_kit::Divider::horizontal().build(k))
        .child(request)
        .child(response_grip(ws, k))
        .child(response_panel(ws, t, k))
}

/// The request's sub-tabs as an underline row, as in the design: the open one has an accent underline, and
/// Params and Headers show how many rows they hold.
fn subtabs(ws: &Workspace, counts: &[Option<usize>; 4], k: &Kit) -> El {
    let c = &k.c;
    let names = ["Params", "Auth", "Headers", "Body"];
    let mut bar = row().w_full().gap(18.0);
    for (i, name) in names.iter().enumerate() {
        let on = ws.section == i;
        let ink = if on { c.text_strong } else { c.text_weak };
        let mut label = row().gap(6.0).center_y().h(34.0).child(text(*name).font(k.ty.ui_medium).color(ink));
        if let Some(n) = counts[i].filter(|n| *n > 0) {
            label = label.child(
                row()
                    .px(6.0)
                    .h(18.0)
                    .radius(9.0)
                    .center_y()
                    .fill(c.surface_raised_base)
                    .child(text(n.to_string()).font(k.ty.text_xsmall_medium).color(c.text_strong)),
            );
        }
        let edge = if on { c.text_accent } else { rune::Color::TRANSPARENT };
        bar = bar.child(col().key(format!("subtab-{i}")).child(label).child(el().w_full().h(2.0).fill(edge)).on_press(move |s: &mut App| ws_mut(s).section = i));
    }
    col().w_full().child(bar).child(el().w_full().h(1.0).fill(c.border_weak))
}

/// `{{name}}` spans in `text`: green when a variable defines it, red when none does.
fn var_spans(k: &Kit, text: &str, vars: &vars::Vars) -> Vec<Span> {
    let c = &k.c;
    vars::placeholders(text, vars).into_iter().map(|(r, defined)| Span::new(r.start, r.end).color(if defined { c.success.icon } else { c.danger.icon })).collect()
}

/// JSON colors for a raw body, plus `{{name}}` coloring. Tokens inside a placeholder are dropped so spans never overlap.
fn json_spans(k: &Kit, text: &str, vars: &vars::Vars) -> Vec<Span> {
    let c = &k.c;
    let holders = vars::placeholders(text, vars);
    let mut spans: Vec<Span> = crate::jsonhl::tokens(text)
        .into_iter()
        .filter(|(r, _)| !holders.iter().any(|(h, _)| r.start < h.end && h.start < r.end))
        .map(|(r, tok)| {
            let color = match tok {
                crate::jsonhl::Tok::Key => c.info.icon,
                crate::jsonhl::Tok::Str => c.success.icon,
                crate::jsonhl::Tok::Num | crate::jsonhl::Tok::Lit => c.warning.icon,
            };
            Span::new(r.start, r.end).color(color)
        })
        .collect();
    spans.extend(var_spans(k, text, vars));
    spans.sort_by_key(|s| s.start);
    spans
}

/// One key/value grid. Form-data rows also toggle between text and a file, and a file row gets a picker.
fn kv_grid(k: &Kit, rows: &[KvRow], grid: Grid, idx: usize, root: &Path, vars: &vars::Vars) -> El {
    let mut list = col().w_full().gap(6.0);
    for (i, r) in rows.iter().enumerate() {
        let enabled = r.enabled;
        let mut row_el = row()
            .w_full()
            .gap(8.0)
            .center_y()
            .child(
                Button::new(if enabled { "☑" } else { "☐" })
                    .variant(ButtonVariant::Ghost)
                    .on_press(move |s: &mut App| {
                        let row = &mut request_mut(s, idx).grid_rows(grid)[i];
                        row.enabled = !row.enabled;
                    })
                    .build(k),
            )
            .child(col().w(220.0).child(
                TextInput::new(&r.key)
                    .placeholder(match grid {
                        Grid::Params => "Param",
                        Grid::Headers => "Header",
                        Grid::Encoded | Grid::Form => "Field",
                    })
                    .width(None)
                    .text_style(k.ty.mono)
                    .on_edit(move |s: &mut App| &mut request_mut(s, idx).grid_rows(grid)[i].key)
                    .build(k),
            ))
            .child(col().grow(1.0).child(
                TextInput::new(&r.value)
                    .placeholder(if r.file { "File path" } else { "Value" })
                    .width(None)
                    .text_style(k.ty.mono)
                    .spans(var_spans(k, &r.value.text, vars))
                    .on_edit(move |s: &mut App| &mut request_mut(s, idx).grid_rows(grid)[i].value)
                    .build(k),
            ));
        if grid == Grid::Form {
            row_el = row_el.child(
                Button::new(if r.file { "File" } else { "Text" })
                    .variant(ButtonVariant::Ghost)
                    .on_press(move |s: &mut App| {
                        let row = &mut request_mut(s, idx).form[i];
                        row.file = !row.file;
                    })
                    .build(k),
            );
            if r.file {
                row_el = row_el.child(choose_file(k, idx, move |t, path| t.form[i].value = TextEdit::new(&path)));
            }
        }
        let mut item = col().w_full().gap(4.0).child(row_el.opacity(if enabled { 1.0 } else { 0.5 }));
        if grid == Grid::Form && r.file {
            item = item.children(missing_file(k, root, &r.value.text));
        }
        list = list.child(item);
    }
    list
}

/// The request tab at `idx`, for widget callbacks.
fn request_mut(s: &mut App, idx: usize) -> &mut UiTab {
    match &mut ws_mut(s).tabs[idx] {
        super::workspace::Pane::Request(t) => t,
        _ => unreachable!("tab {idx} is a request"),
    }
}

/// Auth type dropdown and the fields that type needs, laid out beside it. Shared by requests and the settings tab.
/// `kinds` lists the types the dropdown offers; `kind` indexes `AUTH_KINDS`.
// The dropdown's open state and its four callbacks are passed separately so each caller can wire its own tab or dialog.
#[allow(clippy::too_many_arguments)]
pub fn auth_inputs(
    k: &Kit,
    layer: &mut Vec<El>,
    kinds: &'static [&'static str],
    kind: usize,
    open: bool,
    a: &TextEdit,
    b: &TextEdit,
    on_toggle: impl Fn(&mut App) + 'static,
    on_close: impl Fn(&mut App) + 'static,
    on_choose: impl Fn(&mut App, usize) + Clone + 'static,
    on_a: impl Fn(&mut App) -> &mut TextEdit + 'static,
    on_b: impl Fn(&mut App) -> &mut TextEdit + 'static,
) -> El {
    let c = &k.c;
    let picker = Select::new("auth", kinds)
        .label("Auth type")
        .current(Some(AUTH_KINDS[kind]))
        .open(open)
        .width(180.0)
        .surface_fill(super::popup_fill(k))
        .on_toggle(on_toggle)
        .on_close(on_close)
        .on_choose(move |s: &mut App, v: &str, _| {
            if let Some(i) = AUTH_KINDS.iter().position(|label| *label == v) {
                on_choose(s, i);
            }
        })
        .build(k, layer);
    let (label_a, label_b) = match kind {
        2 => ("Token", ""),
        3 => ("Username", "Password"),
        4 => ("Key", "Value"),
        _ => ("", ""),
    };
    let mut line = row().w_full().gap(12.0).child(picker);
    if kind >= 2 {
        line = line.child(
            col()
                .grow(1.0)
                .gap(4.0)
                .child(text(label_a).font(k.ty.text_small_medium).color(c.text_weak))
                .child(TextInput::new(a).width(None).text_style(k.ty.mono).on_edit(on_a).build(k)),
        );
    }
    if kind == 3 || kind == 4 {
        line = line.child(
            col()
                .grow(1.0)
                .gap(4.0)
                .child(text(label_b).font(k.ty.text_small_medium).color(c.text_weak))
                .child(TextInput::new(b).width(None).text_style(k.ty.mono).on_edit(on_b).build(k)),
        );
    }
    line
}

/// Auth sub-tab. With Inherit it names the folder or collection the auth comes from.
fn auth_panel(t: &UiTab, chain: &[(String, Auth)], k: &Kit, layer: &mut Vec<El>, idx: usize) -> El {
    let c = &k.c;
    let note = if t.auth_kind == 0 {
        match auth::auth_source(chain) {
            Some(name) => format!("Inherited from {name}."),
            None => "Nothing above this request sets auth, so it sends without any.".to_string(),
        }
    } else {
        "Overrides the folder and collection auth for this request.".to_string()
    };
    let panel = auth_inputs(
        k,
        layer,
        AUTH_KINDS,
        t.auth_kind,
        t.auth_open,
        &t.auth_a,
        &t.auth_b,
        move |s: &mut App| {
            let t = request_mut(s, idx);
            t.auth_open = !t.auth_open;
        },
        move |s: &mut App| request_mut(s, idx).auth_open = false,
        move |s: &mut App, i: usize| {
            let t = request_mut(s, idx);
            t.auth_kind = i;
            t.auth_open = false;
        },
        move |s: &mut App| &mut request_mut(s, idx).auth_a,
        move |s: &mut App| &mut request_mut(s, idx).auth_b,
    );
    panel.child(text(note).font(k.ty.text_small).color(c.text_weak).wrap())
}

fn body_panel(t: &UiTab, k: &Kit, idx: usize, root: &Path, vars: &vars::Vars) -> El {
    let c = &k.c;
    let mut panel = col().w_full().gap(10.0).child(
        Button::new(BODY_KINDS[t.body_kind])
            .variant(ButtonVariant::Ghost)
            .on_press(move |s: &mut App| {
                let t = request_mut(s, idx);
                t.body_kind = (t.body_kind + 1) % BODY_KINDS.len();
            })
            .build(k),
    );
    panel = panel.child(match t.body_kind {
        1 => TextArea::new(&t.body).rows(12).width(None).spans(json_spans(k, &t.body.text, vars)).on_edit(move |s: &mut App| &mut request_mut(s, idx).body).build(k),
        2 => kv_grid(k, &t.encoded, Grid::Encoded, idx, root, vars),
        3 => kv_grid(k, &t.form, Grid::Form, idx, root, vars),
        4 => {
            let picker = row()
                .w_full()
                .gap(8.0)
                .center_y()
                .child(TextInput::new(&t.binary).placeholder("File path").width(None).text_style(k.ty.mono).on_edit(move |s: &mut App| &mut request_mut(s, idx).binary).build(k).grow(1.0))
                .child(choose_file(k, idx, |t, path| t.binary = TextEdit::new(&path)));
            col().w_full().gap(4.0).child(picker).children(missing_file(k, root, &t.binary.text))
        }
        _ => text("No body").font(k.ty.text_small).color(c.text_weak),
    });
    panel
}

/// The divider between the request and the response. Dragging it resizes the response; a double-click restores the default height.
fn response_grip(ws: &Workspace, k: &Kit) -> El {
    col()
        .key("response-grip")
        .role("separator")
        .label("Resize response")
        .range_value(f64::from(ws.response_height), f64::from(RESPONSE_MIN), f64::from(RESPONSE_MAX))
        .w_full()
        .h(9.0)
        .justify_center()
        .cursor(Cursor::ResizeRow)
        .on_drag(|s: &mut App, d: &mut Drag, tx: &mut Tx| {
            let ws = ws_mut(s);
            match d.phase {
                Phase::Down => ws.response_drag = Some(ws.response_height),
                Phase::Move => {
                    if let Some(start) = ws.response_drag {
                        // Dragging up grows the response, so the travel is subtracted.
                        ws.response_height = (start - d.dy).clamp(RESPONSE_MIN, RESPONSE_MAX);
                        tx.instant();
                    }
                }
                Phase::Up => {
                    ws.response_drag = None;
                    let height = ws.response_height;
                    s.app_state.response_height = Some(height);
                    s.save();
                }
            }
        })
        .on_double_press(|s: &mut App| {
            ws_mut(s).response_height = RESPONSE_HEIGHT;
            s.app_state.response_height = Some(RESPONSE_HEIGHT);
            s.save();
        })
        .child(el().w_full().h(1.0).fill(k.c.border_weak))
}

/// The response below the request: status, time and size, then the body or headers. Empty until a send finishes.
fn response_panel(ws: &Workspace, t: &UiTab, k: &Kit) -> El {
    let c = &k.c;
    let frame = |child: El| col().w_full().h(ws.response_height).padding(14.0).gap(10.0).child(child);
    let Some(resp) = &t.response else {
        let (title, hint) = if t.pending { ("Sending…", "") } else { ("No response yet", "Press Enter in the URL field, or click Send.") };
        return frame(
            col().w_full().grow(1.0).center().gap(6.0).child(text(title).font(k.ty.body_medium).color(c.text_strong)).child(text(hint).font(k.ty.text_small).color(c.text_weak)),
        );
    };
    let color = match resp.status {
        200..=299 => rune::color::hex("#3fb950").unwrap(),
        300..=499 => c.warning.icon,
        _ => c.danger.icon,
    };
    let status = row()
        .w_full()
        .gap(12.0)
        .center_y()
        .child(
            row()
                .px(8.0)
                .py(2.0)
                .radius(6.0)
                .fill(k.alpha(color, 0.16))
                .child(text(format!("{} {}", resp.status, resp.reason)).font(k.ty.small_medium).color(color)),
        )
        .child(text(format!("{} ms", resp.elapsed.as_millis())).font(k.ty.text_small).color(c.text_weak))
        .child(text(http::human_size(resp.body.len())).font(k.ty.text_small).color(c.text_weak))
        .child(col().grow(1.0))
        .child(
            SegmentedControl::new(&["Body", "Headers"], Some(ws.response_section))
                .as_tabs()
                .fit()
                .on_pick(|s: &mut App, i, _| ws_mut(s).response_section = i)
                .build(k),
        );
    let content = if ws.response_section == 0 {
        text(http::display_body(&resp.body)).font(k.ty.mono).color(c.text_base)
    } else {
        let mut list = col().w_full().gap(4.0);
        for (name, value) in &resp.headers {
            list = list.child(
                row()
                    .w_full()
                    .gap(12.0)
                    .child(col().w(200.0).child(text(name.clone()).font(k.ty.mono).color(c.text_weak).wrap()))
                    .child(col().grow(1.0).min_w(0.0).child(text(value.clone()).font(k.ty.mono).color(c.text_base).wrap())),
            );
        }
        list
    };
    frame(status).child(
        col()
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .padding(12.0)
            .radius(6.0)
            .fill(c.surface_base)
            .border(1.0, c.border_weak)
            .scroll(ScrollSpec { stick_bottom: false })
            .focusable(true)
            .child(content),
    )
}

#[cfg(test)]
mod auth_picker_tests {
    use super::super::workspace::Pane;
    use super::*;
    use crate::store;
    use rune::{Env, Runtime};
    use std::collections::HashMap;
    use std::path::Path;
    use std::sync::Arc;

    /// A project with one request open on its Auth tab, rendered headlessly.
    fn runtime(root: &Path) -> Runtime<App> {
        let col = store::create_collection(root, "API").unwrap();
        let ping = store::create_request(&col, "Ping").unwrap();
        let mut app = App {
            screen: super::super::Screen::Projects,
            app_state: crate::appstate::AppState::default(),
            state_path: root.join("state.toml"),
            search: TextEdit::new(""),
            clone_url: TextEdit::new(""),
            clone_dest: None,
            clone_open: false,
            clone_busy: false,
            notice: None,
            statuses: HashMap::new(),
            waker: Some(Arc::new(|| {})),
            clone_work: None,
            status_work: None,
            ws: None,
        };
        app.open_project(root);
        let ws = app.ws.as_mut().unwrap();
        ws.open_file(&ping);
        ws.section = 1;
        let mut rt = Runtime::new(app, super::super::view, (1280.0, 800.0), Env::default());
        rt.frame(0.0);
        rt
    }

    fn click(rt: &mut Runtime<App>, key: &str) {
        let ([x, y, w, h], _) = rt.presented(key).unwrap_or_else(|| panic!("no element {key}"));
        rt.pointer_down(x + w / 2.0, y + h / 2.0);
        rt.pointer_up(x + w / 2.0, y + h / 2.0);
        rt.frame(1.0 / 60.0);
    }

    fn tab(rt: &Runtime<App>) -> &UiTab {
        match &rt.state.ws.as_ref().unwrap().tabs[0] {
            Pane::Request(t) => t,
            _ => panic!("the first tab is a request"),
        }
    }

    #[test]
    fn auth_dropdown_opens_and_one_pick_sets_api_key() {
        let dir = tempfile::tempdir().unwrap();
        let mut rt = runtime(dir.path());
        assert_eq!(tab(&rt).auth_kind, 0, "new requests inherit");

        click(&mut rt, "auth-trigger");
        assert!(tab(&rt).auth_open, "the dropdown opens on click instead of cycling");
        assert_eq!(tab(&rt).auth_kind, 0, "opening changes nothing");

        click(&mut rt, "option4");
        assert_eq!(tab(&rt).auth_kind, 4, "API key is chosen in one pick");
        assert!(!tab(&rt).auth_open, "the dropdown closes after a choice");
    }

    #[test]
    fn clicking_away_closes_dropdown_and_keeps_kind() {
        let dir = tempfile::tempdir().unwrap();
        let mut rt = runtime(dir.path());

        click(&mut rt, "auth-trigger");
        assert!(tab(&rt).auth_open);
        rt.pointer_down(1270.0, 790.0);
        rt.pointer_up(1270.0, 790.0);
        rt.frame(1.0 / 60.0);
        assert!(!tab(&rt).auth_open, "a press outside closes the listbox");
        assert_eq!(tab(&rt).auth_kind, 0, "the kind is unchanged");
    }

    #[test]
    fn pasting_a_curl_command_into_the_url_bar_fills_the_request() {
        let dir = tempfile::tempdir().unwrap();
        let mut rt = runtime(dir.path());
        click(&mut rt, "url-input");
        rt.paste("curl -H 'Authorization: Bearer abc' https://x/items");
        rt.frame(1.0 / 60.0);
        let draft = &tab(&rt).tab.draft;
        assert_eq!(draft.url, "https://x/items");
        assert_eq!(draft.auth, Auth::Bearer { token: "{{token}}".into() });
    }

    #[test]
    fn pasting_plain_text_into_the_url_bar_is_inserted_as_text() {
        let dir = tempfile::tempdir().unwrap();
        let mut rt = runtime(dir.path());
        click(&mut rt, "url-input");
        rt.paste("https://x/plain");
        rt.frame(1.0 / 60.0);
        assert!(tab(&rt).url.text.contains("https://x/plain"), "{:?}", tab(&rt).url.text);
    }

    #[test]
    fn save_button_only_appears_while_the_tab_is_dirty() {
        let dir = tempfile::tempdir().unwrap();
        let mut rt = runtime(dir.path());
        assert!(rt.presented("save-request").is_none(), "a clean tab has no Save button");
        click(&mut rt, "url-input");
        rt.paste("https://x/dirty");
        rt.frame(1.0 / 60.0);
        // The headless runtime does not run `poll`, which copies the widgets into the draft each frame.
        let ws = rt.state.ws.as_mut().unwrap();
        match &mut ws.tabs[0] {
            Pane::Request(t) => t.commit_widgets(),
            _ => unreachable!(),
        }
        rt.invalidate();
        rt.frame(1.0 / 60.0);
        assert!(rt.presented("save-request").is_some(), "a dirty tab shows Save");
    }

    /// Click into the rename input at `input`, set the name, and press Return.
    fn type_name_and_submit(rt: &mut Runtime<App>, input: &str, name: &str) {
        click(rt, input);
        // Replace only the text: a new TextEdit would also drop the input's focus.
        let edit = &mut rt.state.ws.as_mut().unwrap().rename.as_mut().expect("rename open").name;
        edit.text = name.into();
        (edit.anchor, edit.focus) = (name.len(), name.len());
        rt.invalidate();
        rt.frame(1.0 / 60.0);
        rt.key(rune::KeyEvent { key: rune::Key::Enter, mods: rune::Mods::default() });
        rt.frame(1.0 / 60.0);
    }

    #[test]
    fn double_clicking_the_tab_name_renames_the_request() {
        let dir = tempfile::tempdir().unwrap();
        let mut rt = runtime(dir.path());
        click(&mut rt, "tab-label-0");
        click(&mut rt, "tab-label-0");
        assert!(rt.state.ws.as_ref().unwrap().rename.as_ref().is_some_and(|r| r.in_tab), "the tab is in rename");
        assert!(rt.presented("tab-rename-input").is_some(), "the input is in the tab");
        assert!(rt.presented("rename-input").is_none(), "and not in the sidebar");
        type_name_and_submit(&mut rt, "tab-rename-input", "Pong");
        assert!(dir.path().join("api/pong.toml").is_file());
        assert_eq!(tab(&rt).tab.draft.name, "Pong");
        assert!(rt.state.ws.as_ref().unwrap().rename.is_none());
    }

    #[test]
    fn double_clicking_a_folder_in_the_sidebar_renames_it() {
        let dir = tempfile::tempdir().unwrap();
        let mut rt = runtime(dir.path());
        click(&mut rt, "API");
        click(&mut rt, "API");
        assert!(rt.presented("rename-input").is_some(), "the sidebar row is in rename");
        assert!(rt.state.ws.as_ref().unwrap().tree.is_expanded("API"), "the two clicks fold it and back");
        type_name_and_submit(&mut rt, "rename-input", "Billing");
        assert!(dir.path().join("billing").is_dir());
        let ws = rt.state.ws.as_ref().unwrap();
        assert!(ws.tabs.iter().any(|p| matches!(p, Pane::Scope(e) if e.title == "Billing")), "its open page shows the new name");
    }

    #[test]
    fn cmd_enter_in_the_url_bar_sends_the_request() {
        let dir = tempfile::tempdir().unwrap();
        let mut rt = runtime(dir.path());
        click(&mut rt, "url-input");
        rt.key(rune::KeyEvent { key: rune::Key::Enter, mods: rune::Mods { cmd: true, ..Default::default() } });
        rt.frame(1.0 / 60.0);
        assert!(tab(&rt).pending || tab(&rt).error.is_some(), "the request was sent");
    }

    #[test]
    fn cmd_enter_sends_with_focus_outside_the_url_bar() {
        let dir = tempfile::tempdir().unwrap();
        let mut rt = runtime(dir.path());
        rt.on_key = Some(super::super::on_key);
        click(&mut rt, "tree-viewport");
        rt.key(rune::KeyEvent { key: rune::Key::Enter, mods: rune::Mods { cmd: true, ..Default::default() } });
        rt.frame(1.0 / 60.0);
        assert!(tab(&rt).pending || tab(&rt).error.is_some(), "the request was sent");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Request;

    #[test]
    fn breadcrumb_joins_collection_folder_and_request() {
        let dir = tempfile::tempdir().unwrap();
        let col = crate::store::create_collection(dir.path(), "Payments API").unwrap();
        let folder = crate::store::create_folder(&col, "Charges").unwrap();
        let ping = crate::store::create_request(&folder, "Ping").unwrap();
        let waker: rune::Waker = std::sync::Arc::new(|| {});
        let ws = super::super::workspace::Workspace::load(dir.path(), &crate::appstate::AppState::default(), waker).unwrap();
        assert_eq!(breadcrumb(&ws, &ping), "Payments API / Charges / Ping");
    }

    #[test]
    fn a_file_row_warns_only_when_its_file_is_missing() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("here.png"), b"x").unwrap();
        let k = Kit::neutral(false);
        assert!(missing_file(&k, dir.path(), "here.png").is_none());
        assert!(missing_file(&k, dir.path(), "").is_none(), "an empty path is not yet a missing file");
        assert!(missing_file(&k, dir.path(), "nope.png").is_some());
    }

    #[test]
    fn body_kinds_round_trip_through_the_editor() {
        let tab = OpenTab::new(std::path::PathBuf::from("/p/ping.toml"), Request::new("Ping"));
        let mut ui = UiTab::from_tab(tab, Latest::new(std::sync::Arc::new(|| {})));
        ui.tab.draft.body = Body::FormData {
            fields: vec![
                FormField { key: "avatar".into(), value: "a.png".into(), kind: FormKind::File, content_type: Some("image/png".into()), enabled: true },
                FormField { key: "name".into(), value: "x".into(), kind: FormKind::Text, content_type: None, enabled: true },
            ],
        };
        ui.load_widgets();
        assert_eq!(ui.body_kind, 3);
        ui.commit_widgets();
        match &ui.tab.draft.body {
            Body::FormData { fields } => {
                assert_eq!(fields.len(), 2);
                assert_eq!(fields[0].kind, FormKind::File);
                assert_eq!(fields[0].content_type.as_deref(), Some("image/png"), "a content type the UI cannot edit is kept");
            }
            other => panic!("expected form data, got {other:?}"),
        }
        ui.body_kind = 2;
        ui.encoded = vec![KvRow::from(&KeyValue { key: "a".into(), value: "1".into(), enabled: true })];
        ui.commit_widgets();
        assert!(matches!(&ui.tab.draft.body, Body::Urlencoded { fields } if fields.len() == 1 && fields[0].key == "a"));
        ui.body_kind = 4;
        ui.binary = TextEdit::new("img/x.png");
        ui.commit_widgets();
        assert!(matches!(&ui.tab.draft.body, Body::Binary { path } if path == "img/x.png"));
    }

    #[test]
    fn a_new_request_tab_is_clean_and_reads_its_draft() {
        let tab = OpenTab::new(std::path::PathBuf::from("/p/ping.toml"), Request::new("Ping"));
        let ui = UiTab::from_tab(tab, Latest::new(std::sync::Arc::new(|| {})));
        assert!(!ui.tab.is_dirty());
        assert_eq!(ui.auth_kind, 0);
    }
}

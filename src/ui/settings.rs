//! The environment tab and the settings tab of a collection or folder (its auth and variables).
//! The rules (names, duplicates, blank rows, dirty state) live in plain functions here; the widgets only call them.

use super::App;
use super::request::{AUTH_KINDS, KvRow, auth_fields, auth_from_fields, auth_inputs};
use super::workspace::{Pane, Workspace, ws_mut};
use crate::model::{Auth, EnvVar, Environment, KeyValue};
use crate::store;
use rune::{El, TextEdit, col, row, text};
use rune_kit::{Button, ButtonVariant, Checkbox, Kit, SegmentedControl, TextInput};
use std::path::PathBuf;

/// One environment variable row. Secret values are written to the git-ignored secret file.
pub struct VarRow {
    pub name: TextEdit,
    pub value: TextEdit,
    pub secret: bool,
}

impl VarRow {
    pub fn blank() -> Self {
        Self { name: TextEdit::new(""), value: TextEdit::new(""), secret: false }
    }
}

/// The environment tab's editor. `original` is its saved name, or None for a new one.
pub struct EnvEdit {
    pub original: Option<String>,
    pub name: TextEdit,
    pub vars: Vec<VarRow>,
    pub confirm_delete: bool,
    pub error: Option<String>,
    /// What the editor held when last loaded or saved. `None` while a new environment has no valid name.
    pub saved: Option<Environment>,
}

impl EnvEdit {
    pub fn is_dirty(&self) -> bool {
        env_from_edit(self, &[]).ok() != self.saved
    }
}

/// The settings tab's editor for a collection or folder.
pub struct ScopeEdit {
    pub dir: PathBuf,
    pub title: String,
    pub is_collection: bool,
    /// The saved auth, kept so an API key's location survives an edit.
    pub auth_prev: Auth,
    pub auth_kind: usize,
    pub auth_a: TextEdit,
    pub auth_b: TextEdit,
    pub auth_open: bool,
    /// The open section: 0 is Auth, 1 is Variables.
    pub section: usize,
    /// Variables; always ends with a blank row.
    pub vars: Vec<KvRow>,
    pub error: Option<String>,
    /// Auth and variables as last loaded or saved.
    pub saved: Option<(Auth, Vec<KeyValue>)>,
}

impl ScopeEdit {
    /// The editor for a collection or folder as it is on disk.
    pub fn from_container(dir: PathBuf, meta: store::ContainerMeta) -> Self {
        let (kind, a, b) = auth_fields(&meta.auth);
        let kind = if meta.collection && kind == 0 { 1 } else { kind };
        let mut vars: Vec<KvRow> = meta.variables.iter().map(KvRow::from).collect();
        vars.push(KvRow::empty());
        let mut edit = Self {
            dir,
            title: meta.name,
            is_collection: meta.collection,
            auth_prev: meta.auth,
            auth_kind: kind,
            auth_a: TextEdit::new(&a),
            auth_b: TextEdit::new(&b),
            auth_open: false,
            section: 0,
            vars,
            error: None,
            saved: None,
        };
        edit.saved = scope_from_edit(&edit).ok();
        edit
    }

    pub fn is_dirty(&self) -> bool {
        scope_from_edit(self).ok() != self.saved
    }
}

/// Environment tab state at `i`. Callers only ask for tabs they just saw in the view.
fn env_mut(s: &mut App, i: usize) -> &mut EnvEdit {
    match &mut ws_mut(s).tabs[i] {
        Pane::Env(e) => e,
        _ => panic!("tab {i} is not an environment"),
    }
}

fn scope_mut(s: &mut App, i: usize) -> &mut ScopeEdit {
    match &mut ws_mut(s).tabs[i] {
        Pane::Scope(e) => e,
        _ => panic!("tab {i} is not a settings tab"),
    }
}

/// Auth types the settings tab offers. Collections have no Inherit: it means no auth.
fn auth_kinds_for(is_collection: bool) -> &'static [&'static str] {
    if is_collection { &AUTH_KINDS[1..] } else { AUTH_KINDS }
}

fn is_blank(name: &TextEdit, value: &TextEdit) -> bool {
    name.text.is_empty() && value.text.is_empty()
}

/// The environment the editor describes, or what is wrong with it. `existing` lists the project's environment names.
fn env_from_edit(edit: &EnvEdit, existing: &[String]) -> Result<Environment, String> {
    let name = edit.name.text.trim().to_string();
    if name.is_empty() {
        return Err("Give the environment a name".into());
    }
    let stem = store::slugify(&name);
    if existing.iter().any(|other| Some(other.as_str()) != edit.original.as_deref() && store::slugify(other) == stem) {
        return Err(format!("An environment named {name} already exists"));
    }
    let mut variables: Vec<EnvVar> = Vec::new();
    for row in edit.vars.iter().filter(|r| !is_blank(&r.name, &r.value)) {
        let var = row.name.text.trim().to_string();
        if var.is_empty() {
            return Err("A variable has no name".into());
        }
        if variables.iter().any(|v| v.name == var) {
            return Err(format!("Variable {var} is listed twice"));
        }
        variables.push(EnvVar { name: var, value: row.value.text.clone(), secret: row.secret });
    }
    Ok(Environment { name, variables })
}

/// The auth and variables the settings tab describes, or what is wrong with them.
fn scope_from_edit(edit: &ScopeEdit) -> Result<(Auth, Vec<KeyValue>), String> {
    let kind = if edit.is_collection && edit.auth_kind == 0 { 1 } else { edit.auth_kind };
    let auth = auth_from_fields(&edit.auth_prev, kind, &edit.auth_a.text, &edit.auth_b.text);
    let mut variables: Vec<KeyValue> = Vec::new();
    for row in edit.vars.iter().filter(|r| !is_blank(&r.key, &r.value)) {
        let key = row.key.text.trim().to_string();
        if key.is_empty() {
            return Err("A variable has no name".into());
        }
        if variables.iter().any(|v| v.key == key) {
            return Err(format!("Variable {key} is listed twice"));
        }
        variables.push(KeyValue { key, value: row.value.text.clone(), enabled: row.enabled });
    }
    Ok((auth, variables))
}

/// Keep one blank row at the end of each variable list, so there is always a place to type.
pub fn keep_blank_rows(ws: &mut Workspace) {
    for pane in &mut ws.tabs {
        match pane {
            Pane::Env(edit) if edit.vars.last().is_none_or(|r| !is_blank(&r.name, &r.value)) => edit.vars.push(VarRow::blank()),
            Pane::Scope(edit) if edit.vars.last().is_none_or(|r| !is_blank(&r.key, &r.value)) => edit.vars.push(KvRow::empty()),
            _ => {}
        }
    }
}

/// Save the open tabs and selected environment after a change made in a tab.
pub fn persist(s: &mut App) {
    let mut state = std::mem::take(&mut s.app_state);
    if let Some(ws) = s.ws.as_ref() {
        ws.persist(&mut state);
    }
    s.app_state = state;
    s.save();
}

/// The environment editor for `name`, or a new one when `name` is None.
pub fn env_edit_for(root: &std::path::Path, name: Option<&str>) -> Result<EnvEdit, String> {
    let mut edit = match name {
        None => EnvEdit { original: None, name: TextEdit::new(""), vars: vec![VarRow::blank()], confirm_delete: false, error: None, saved: None },
        Some(name) => {
            let env = store::load_environment(root, name).map_err(|e| format!("{e:#}"))?;
            let mut vars: Vec<VarRow> = env
                .variables
                .iter()
                .map(|v| VarRow { name: TextEdit::new(&v.name), value: TextEdit::new(&v.value), secret: v.secret })
                .collect();
            vars.push(VarRow::blank());
            EnvEdit { original: Some(name.into()), name: TextEdit::new(name), vars, confirm_delete: false, error: None, saved: None }
        }
    };
    edit.saved = env_from_edit(&edit, &[]).ok();
    Ok(edit)
}

impl Workspace {
    /// Show the environments tab on `name` (or a new environment for None). There is only one environments tab.
    /// Switching away from an environment with unsaved changes is refused, so nothing is lost.
    pub fn open_env_tab(&mut self, name: Option<&str>) {
        let existing = self.tabs.iter().position(|t| matches!(t, Pane::Env(_)));
        if let Some(i) = existing {
            let Pane::Env(current) = &self.tabs[i] else { unreachable!() };
            if current.original.as_deref() == name && name.is_some() {
                self.active = i;
                return;
            }
            if current.is_dirty() {
                self.active = i;
                self.toast_error("Save or discard this environment's changes first");
                return;
            }
        }
        match env_edit_for(&self.root, name) {
            Ok(edit) => match existing {
                Some(i) => {
                    self.tabs[i] = Pane::Env(edit);
                    self.active = i;
                }
                None => {
                    self.tabs.push(Pane::Env(edit));
                    self.active = self.tabs.len() - 1;
                }
            },
            Err(e) => self.toast_error(e),
        }
    }

    /// Save environment tab `i`. A renamed environment that was selected stays selected.
    pub fn save_env(&mut self, i: usize) -> Result<(), String> {
        let Pane::Env(edit) = &self.tabs[i] else { return Ok(()) };
        let original = edit.original.clone();
        let result = env_from_edit(edit, &self.project.environments).and_then(|env| {
            store::save_environment_as(&self.root, original.as_deref(), &env).map_err(|e| format!("{e:#}"))?;
            Ok(env)
        });
        match result {
            Ok(env) => {
                if original.is_some() && self.env == original {
                    self.env = Some(env.name.clone());
                }
                if let Pane::Env(edit) = &mut self.tabs[i] {
                    edit.original = Some(env.name.clone());
                    edit.error = None;
                    edit.saved = Some(env);
                }
                self.reload_tree();
                Ok(())
            }
            Err(e) => {
                if let Pane::Env(edit) = &mut self.tabs[i] {
                    edit.error = Some(e.clone());
                }
                Err(e)
            }
        }
    }

    /// Delete the environment in tab `i`. The first press asks for a second one, then the tab closes.
    pub fn delete_env(&mut self, i: usize) {
        let Pane::Env(edit) = &mut self.tabs[i] else { return };
        let Some(name) = edit.original.clone() else {
            self.close_tab(i);
            return;
        };
        if !edit.confirm_delete {
            edit.confirm_delete = true;
            return;
        }
        match store::delete_environment(&self.root, &name) {
            Ok(()) => {
                if self.env.as_deref() == Some(name.as_str()) {
                    self.env = None;
                }
                self.close_tab(i);
                self.reload_tree();
                self.toast(format!("Deleted environment {name}"));
            }
            Err(e) => {
                if let Pane::Env(edit) = &mut self.tabs[i] {
                    edit.error = Some(format!("{e:#}"));
                }
            }
        }
    }

    /// Open the settings tab of a collection or folder. One tab per folder.
    pub fn open_scope_tab(&mut self, dir: PathBuf) {
        if let Some(i) = self.tabs.iter().position(|t| matches!(t, Pane::Scope(e) if e.dir == dir)) {
            self.active = i;
            return;
        }
        match store::read_container(&dir) {
            Ok(meta) => {
                self.tabs.push(Pane::Scope(ScopeEdit::from_container(dir, meta)));
                self.active = self.tabs.len() - 1;
            }
            Err(e) => self.toast_error(format!("{e:#}")),
        }
    }

    /// Save settings tab `i`. The tab stays open, now clean.
    pub fn save_scope(&mut self, i: usize) -> Result<(), String> {
        let Pane::Scope(edit) = &self.tabs[i] else { return Ok(()) };
        let dir = edit.dir.clone();
        let result = scope_from_edit(edit).and_then(|(auth, vars)| {
            store::save_container(&dir, auth.clone(), vars.clone()).map_err(|e| format!("{e:#}"))?;
            Ok((auth, vars))
        });
        match result {
            Ok(saved) => {
                if let Pane::Scope(edit) = &mut self.tabs[i] {
                    edit.error = None;
                    edit.saved = Some(saved);
                }
                self.reload_tree();
                Ok(())
            }
            Err(e) => {
                if let Pane::Scope(edit) = &mut self.tabs[i] {
                    edit.error = Some(e.clone());
                }
                Err(e)
            }
        }
    }
}

/// Secret column width, shared by the heading and its checkboxes.
const SECRET_W: f32 = 64.0;
/// Widths shared by every variable table, so columns line up across rows and headings.
const NAME_W: f32 = 180.0;
const SLOT_W: f32 = 28.0;

/// The environment's variable table: Name, Value and a Secret checkbox, with the delete slot reserved on every row.
fn env_table(k: &Kit, edit: &EnvEdit, idx: usize) -> El {
    let head = row()
        .w_full()
        .gap(8.0)
        .center_y()
        .child(table_heading(k, "Name", Some(NAME_W)))
        .child(table_heading(k, "Value", None))
        .child(table_heading(k, "Secret", Some(SECRET_W)))
        .child(col().w(SLOT_W));
    let mut table = col().w_full().gap(6.0).child(head);
    for (i, var) in edit.vars.iter().enumerate() {
        let filled = !is_blank(&var.name, &var.value);
        let secret = var.secret;
        let mut secret_cell = col().w(SECRET_W);
        let mut trail = col().w(SLOT_W);
        if filled {
            secret_cell = secret_cell.child(
                Checkbox::new(secret)
                    .label("Secret")
                    .hide_label()
                    .on_toggle(move |s: &mut App| {
                        let var = &mut env_mut(s, idx).vars[i];
                        var.secret = !var.secret;
                    })
                    .build(k),
            );
            trail = trail.child(
                Button::new("×")
                    .variant(ButtonVariant::Ghost)
                    .on_press(move |s: &mut App| {
                        env_mut(s, idx).vars.remove(i);
                    })
                    .build(k),
            );
        }
        let line = row()
            .w_full()
            .gap(8.0)
            .center_y()
            .child(
                col().w(NAME_W).child(
                    TextInput::new(&var.name)
                        .placeholder("Name")
                        .width(None)
                        .text_style(k.ty.mono)
                        .on_edit(move |s: &mut App| &mut env_mut(s, idx).vars[i].name)
                        .build(k),
                ),
            )
            .child(
                col().grow(1.0).child(
                    TextInput::new(&var.value)
                        .placeholder("Value")
                        .width(None)
                        .text_style(k.ty.mono)
                        .on_edit(move |s: &mut App| &mut env_mut(s, idx).vars[i].value)
                        .build(k),
                ),
            )
            .child(secret_cell)
            .child(trail);
        table = table.child(line);
    }
    table
}

fn table_heading(k: &Kit, label: &str, width: Option<f32>) -> El {
    let t = text(label).font(k.ty.text_small_medium).color(k.c.text_weak);
    match width {
        Some(w) => col().w(w).child(t),
        None => col().grow(1.0).child(t),
    }
}

/// Column headings for a variable table. A leading checkbox column and the trailing delete column are always reserved.
fn table_head(k: &Kit) -> El {
    row()
        .w_full()
        .gap(8.0)
        .center_y()
        .child(col().w(SLOT_W))
        .child(table_heading(k, "Name", Some(NAME_W)))
        .child(table_heading(k, "Value", None))
        .child(col().w(SLOT_W))
}

/// The collection or folder variable table. Filled rows get a checkbox and a delete button; the blank row keeps both slots empty.
fn variable_table(k: &Kit, edit: &ScopeEdit, idx: usize) -> El {
    let mut table = col().w_full().gap(6.0).child(table_head(k));
    for (i, var) in edit.vars.iter().enumerate() {
        let filled = !is_blank(&var.key, &var.value);
        let enabled = var.enabled;
        let mut lead = col().w(SLOT_W);
        let mut trail = col().w(SLOT_W);
        if filled {
            lead = lead.child(
                Checkbox::new(enabled)
                    .label("Enabled")
                    .hide_label()
                    .on_toggle(move |s: &mut App| {
                        let e = scope_mut(s, idx);
                        e.vars[i].enabled = !e.vars[i].enabled;
                    })
                    .build(k),
            );
            trail = trail.child(
                Button::new("×")
                    .variant(ButtonVariant::Ghost)
                    .on_press(move |s: &mut App| {
                        scope_mut(s, idx).vars.remove(i);
                    })
                    .build(k),
            );
        }
        let line = row()
            .w_full()
            .gap(8.0)
            .center_y()
            .child(lead)
            .child(
                col().w(NAME_W).child(
                    TextInput::new(&var.key)
                        .placeholder("Name")
                        .width(None)
                        .text_style(k.ty.mono)
                        .on_edit(move |s: &mut App| &mut scope_mut(s, idx).vars[i].key)
                        .build(k),
                ),
            )
            .child(
                col().grow(1.0).child(
                    TextInput::new(&var.value)
                        .placeholder("Value")
                        .width(None)
                        .text_style(k.ty.mono)
                        .on_edit(move |s: &mut App| &mut scope_mut(s, idx).vars[i].value)
                        .build(k),
                ),
            )
            .child(trail);
        table = table.child(line.opacity(if enabled { 1.0 } else { 0.5 }));
    }
    table
}

/// Auth section: the auth type dropdown and its fields, for a collection or folder.
fn auth_section(edit: &ScopeEdit, idx: usize, k: &Kit, layer: &mut Vec<El>) -> El {
    let c = &k.c;
    let hint = if edit.is_collection {
        "Requests that inherit use this auth. Set it to No auth to send without any."
    } else {
        "Requests and folders inside this folder that inherit use this auth."
    };
    let auth = auth_inputs(
        k,
        layer,
        auth_kinds_for(edit.is_collection),
        edit.auth_kind,
        edit.auth_open,
        &edit.auth_a,
        &edit.auth_b,
        move |s: &mut App| {
            let e = scope_mut(s, idx);
            e.auth_open = !e.auth_open;
        },
        move |s: &mut App| scope_mut(s, idx).auth_open = false,
        move |s: &mut App, i: usize| {
            let e = scope_mut(s, idx);
            e.auth_kind = i;
            e.auth_open = false;
        },
        move |s: &mut App| &mut scope_mut(s, idx).auth_a,
        move |s: &mut App| &mut scope_mut(s, idx).auth_b,
    );
    col().w_full().gap(12.0).child(auth).child(text(hint).font(k.ty.text_small).color(c.text_weak).wrap())
}

/// Variables section: the variable table, with where the values are stored and what they override.
fn variables_section(edit: &ScopeEdit, idx: usize, k: &Kit) -> El {
    let c = &k.c;
    let mut section = col()
        .w_full()
        .gap(10.0)
        .child(variable_table(k, edit, idx))
        .child(text("Variables are saved in the repository. Put secrets in an environment instead.").font(k.ty.text_small).color(c.warning.icon).wrap());
    if !edit.is_collection {
        section = section.child(text("Folder variables override the environment for requests in this folder.").font(k.ty.text_small).color(c.text_weak).wrap());
    }
    section
}

/// The settings tab for a collection or folder: its auth and variables, saved with the Save button.
pub fn settings_page(ws: &Workspace, idx: usize, k: &Kit, layer: &mut Vec<El>) -> El {
    let Pane::Scope(edit) = &ws.tabs[idx] else { return col() };
    let c = &k.c;
    let kind = if edit.is_collection { "Collection settings" } else { "Folder settings" };
    let header = row()
        .w_full()
        .gap(8.0)
        .center_y()
        .child(text(format!("{} · {kind}", edit.title)).font(k.ty.body_medium).color(c.text_strong))
        .child(col().grow(1.0))
        .child(
            Button::new("Save")
                .variant(ButtonVariant::Contrast)
                .on_press(move |s: &mut App| {
                    let _ = ws_mut(s).save_tab(idx);
                })
                .build(k)
                .key("scope-save"),
        );
    let tabs = SegmentedControl::new(&["Auth", "Variables"], Some(edit.section))
        .as_tabs()
        .fit()
        .on_pick(move |s: &mut App, i, _| scope_mut(s, idx).section = i)
        .build(k);
    let body = if edit.section == 0 { auth_section(edit, idx, k, layer) } else { variables_section(edit, idx, k) };
    let mut page = col().w_full().h_full().padding(14.0).gap(12.0).child(header).child(tabs).child(body);
    if let Some(err) = &edit.error {
        page = page.child(text(err.clone()).font(k.ty.text_small).color(c.danger.icon).wrap());
    }
    page
}

/// The environments tab: the environment list on the left, the selected environment's editor beside it.
pub fn env_page(ws: &Workspace, idx: usize, k: &Kit) -> El {
    let Pane::Env(edit) = &ws.tabs[idx] else { return col() };
    let c = &k.c;

    let mut list = col().w(200.0).gap(6.0).child(text("Environments").font(k.ty.small_medium).color(c.text_weak));
    for name in &ws.project.environments {
        let selected = edit.original.as_deref() == Some(name.as_str());
        let target = name.clone();
        let variant = if selected { ButtonVariant::Contrast } else { ButtonVariant::Ghost };
        list = list.child(Button::new(name.clone()).variant(variant).on_press(move |s: &mut App| ws_mut(s).open_env_tab(Some(&target))).build(k));
    }
    list = list.child(Button::new("+ New environment").variant(ButtonVariant::Outline).on_press(|s: &mut App| ws_mut(s).open_env_tab(None)).build(k));

    let in_use = edit.original.is_some() && ws.env == edit.original;
    let mut header = row()
        .w_full()
        .gap(8.0)
        .center_y()
        .child(text(edit.original.clone().unwrap_or_else(|| "New environment".into())).font(k.ty.body_medium).color(c.text_strong))
        .child(col().grow(1.0));
    if let Some(name) = edit.original.clone() {
        header = header.child(if in_use {
            text("In use").font(k.ty.text_small_medium).color(c.success.icon)
        } else {
            Button::new("Use this environment")
                .variant(ButtonVariant::Outline)
                .on_press(move |s: &mut App| {
                    ws_mut(s).env = Some(name.clone());
                    persist(s);
                })
                .build(k)
                .key("env-use")
        });
        let label = if edit.confirm_delete { "Click again to delete" } else { "Delete" };
        header = header.child(
            Button::new(label)
                .variant(ButtonVariant::Outline)
                .on_press(move |s: &mut App| {
                    ws_mut(s).delete_env(idx);
                    persist(s);
                })
                .build(k)
                .key("env-delete"),
        );
    }
    header = header.child(
        Button::new("Save")
            .variant(ButtonVariant::Contrast)
            .on_press(move |s: &mut App| {
                let _ = ws_mut(s).save_tab(idx);
                persist(s);
            })
            .build(k)
            .key("env-save"),
    );

    let mut form = col().w_full().gap(8.0).child(
        TextInput::new(&edit.name)
            .placeholder("Environment name")
            .width(None)
            .on_edit(move |s: &mut App| &mut env_mut(s, idx).name)
            .build(k)
            .key("env-name"),
    );
    form = form.child(env_table(k, edit, idx));
    form = form.child(text("Secret values are saved to a git-ignored file, so they stay off the repository.").font(k.ty.text_small).color(c.text_weak).wrap());
    if let Some(err) = &edit.error {
        form = form.child(text(err.clone()).font(k.ty.text_small).color(c.danger.icon).wrap());
    }

    row()
        .w_full()
        .h_full()
        .child(col().h_full().padding(14.0).child(list))
        .child(col().grow(1.0).min_w(0.0).h_full().padding(14.0).gap(12.0).child(header).child(form))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env_edit(original: Option<&str>, name: &str, vars: &[(&str, &str, bool)]) -> EnvEdit {
        let mut rows: Vec<VarRow> = vars.iter().map(|(n, v, s)| VarRow { name: TextEdit::new(*n), value: TextEdit::new(*v), secret: *s }).collect();
        rows.push(VarRow::blank());
        EnvEdit { original: original.map(String::from), name: TextEdit::new(name), vars: rows, confirm_delete: false, error: None, saved: None }
    }

    #[test]
    fn environment_rules() {
        let existing = vec!["Dev".to_string(), "Staging".to_string()];
        // A blank row is dropped; secret flag and values are kept.
        let env = env_from_edit(&env_edit(None, " Prod ", &[("baseUrl", "https://x", false), ("token", "t", true)]), &existing).unwrap();
        assert_eq!(env.name, "Prod");
        assert_eq!(env.variables.len(), 2);
        assert!(env.variables[1].secret);

        // Renaming an environment to its own name is fine; another environment's slug is not.
        assert!(env_from_edit(&env_edit(Some("Dev"), "dev", &[]), &existing).is_ok());
        assert!(env_from_edit(&env_edit(None, "staging", &[]), &existing).unwrap_err().contains("already exists"));
        assert!(env_from_edit(&env_edit(None, "  ", &[]), &existing).is_err());
        assert!(env_from_edit(&env_edit(None, "New", &[("", "orphan", false)]), &existing).is_err());
        assert!(env_from_edit(&env_edit(None, "New", &[("a", "1", false), ("a", "2", false)]), &existing).is_err());
    }

    fn scope_edit(is_collection: bool, kind: usize, vars: &[(&str, &str, bool)]) -> ScopeEdit {
        let mut rows: Vec<KvRow> = vars
            .iter()
            .map(|(k, v, enabled)| KvRow { key: TextEdit::new(*k), value: TextEdit::new(*v), enabled: *enabled, file: false })
            .collect();
        rows.push(KvRow::empty());
        ScopeEdit {
            dir: PathBuf::from("unused"),
            title: "API".into(),
            is_collection,
            auth_prev: Auth::None,
            auth_kind: kind,
            auth_a: TextEdit::new("tok"),
            auth_b: TextEdit::new(""),
            auth_open: false,
            section: 0,
            vars: rows,
            error: None,
            saved: None,
        }
    }

    #[test]
    fn collection_cannot_inherit_and_keeps_disabled_variables() {
        // Kind 0 is Inherit; a collection saves it as No auth.
        let (auth, vars) = scope_from_edit(&scope_edit(true, 0, &[("baseUrl", "https://x", false)])).unwrap();
        assert_eq!(auth, Auth::None);
        assert_eq!(vars, vec![KeyValue { key: "baseUrl".into(), value: "https://x".into(), enabled: false }]);

        // A folder keeps Inherit and its variables too.
        let (auth, vars) = scope_from_edit(&scope_edit(false, 0, &[("limit", "20", true)])).unwrap();
        assert_eq!(auth, Auth::Inherit);
        assert_eq!(vars, vec![KeyValue { key: "limit".into(), value: "20".into(), enabled: true }]);

        // Bearer takes the token field.
        let (auth, _) = scope_from_edit(&scope_edit(false, 2, &[])).unwrap();
        assert_eq!(auth, Auth::Bearer { token: "tok".into() });
    }

    #[test]
    fn duplicate_variable_names_are_refused() {
        let mut edit = scope_edit(true, 1, &[("baseUrl", "https://a", true), ("baseUrl", "https://b", true)]);
        assert_eq!(scope_from_edit(&edit).unwrap_err(), "Variable baseUrl is listed twice");
        edit.vars.retain(|r| r.key.text != "baseUrl" || r.value.text == "https://a");
        assert!(scope_from_edit(&edit).is_ok());
    }

    #[test]
    fn collection_auth_choices_exclude_inherit() {
        assert!(!auth_kinds_for(true).contains(&"Inherit"));
        assert_eq!(auth_kinds_for(true)[0], "No auth");
        assert_eq!(auth_kinds_for(false), AUTH_KINDS);
    }

    #[test]
    fn a_clean_editor_is_not_dirty_and_an_edit_is_() {
        let mut scope = ScopeEdit::from_container(
            PathBuf::from("unused"),
            store::ContainerMeta { name: "API".into(), collection: false, auth: Auth::Inherit, variables: vec![KeyValue::new("limit", "20")] },
        );
        assert!(!scope.is_dirty(), "freshly loaded settings are clean");
        scope.vars[0].value = TextEdit::new("21");
        assert!(scope.is_dirty());

        let mut env = env_edit(Some("Dev"), "Dev", &[("baseUrl", "https://x", false)]);
        env.saved = env_from_edit(&env, &[]).ok();
        assert!(!env.is_dirty());
        env.name = TextEdit::new("Dev2");
        assert!(env.is_dirty());
    }

    fn open(root: &std::path::Path) -> Workspace {
        let waker: rune::Waker = std::sync::Arc::new(|| {});
        Workspace::load(root, &crate::appstate::AppState::default(), waker).unwrap()
    }

    /// The environment tab's index, after the caller opened it.
    fn env_index(ws: &Workspace) -> usize {
        ws.tabs.iter().position(|t| matches!(t, Pane::Env(_))).expect("environments tab open")
    }

    #[test]
    fn environment_editor_saves_renames_and_deletes() {
        let dir = tempfile::tempdir().unwrap();
        let mut ws = open(dir.path());
        ws.open_env_tab(None);
        let i = env_index(&ws);
        if let Pane::Env(e) = &mut ws.tabs[i] {
            e.name = TextEdit::new("Dev");
            e.vars.insert(0, VarRow { name: TextEdit::new("token"), value: TextEdit::new("sk_1"), secret: true });
        }
        ws.save_env(i).unwrap();
        assert_eq!(ws.project.environments, vec!["Dev".to_string()]);
        ws.env = Some("Dev".into());

        // Renaming keeps the selection on the renamed environment, and the secret value survives.
        ws.open_env_tab(Some("Dev"));
        if let Pane::Env(e) = &mut ws.tabs[i] {
            e.name = TextEdit::new("Staging");
        }
        ws.save_env(i).unwrap();
        assert_eq!(ws.env.as_deref(), Some("Staging"));
        assert_eq!(ws.project.environments, vec!["Staging".to_string()]);
        assert_eq!(store::load_environment(dir.path(), "Staging").unwrap().variables[0].value, "sk_1");

        // Delete needs a second press, and the tab closes after it.
        ws.delete_env(i);
        assert!(matches!(&ws.tabs[i], Pane::Env(e) if e.confirm_delete));
        ws.delete_env(i);
        assert!(ws.tabs.is_empty());
        assert!(ws.project.environments.is_empty());
        assert_eq!(ws.env, None);
    }

    #[test]
    fn environments_tab_is_single_and_refuses_to_drop_unsaved_edits() {
        let dir = tempfile::tempdir().unwrap();
        let mut ws = open(dir.path());
        ws.open_env_tab(None);
        if let Pane::Env(e) = &mut ws.tabs[0] {
            e.name = TextEdit::new("Dev");
        }
        ws.save_env(0).unwrap();
        ws.open_env_tab(None);
        assert_eq!(ws.tabs.len(), 1, "a second environments tab is not opened");
        // Make an unsaved edit, then try to switch to another environment.
        ws.open_env_tab(Some("Dev"));
        if let Pane::Env(e) = &mut ws.tabs[0] {
            e.name = TextEdit::new("Dev edited");
        }
        ws.open_env_tab(None);
        assert!(matches!(&ws.tabs[0], Pane::Env(e) if e.name.text == "Dev edited"), "the unsaved edit is kept");
    }

    #[test]
    fn settings_save_folder_auth_and_collection_variables() {
        let dir = tempfile::tempdir().unwrap();
        let col = store::create_collection(dir.path(), "Payments API").unwrap();
        let folder = store::create_folder(&col, "Charges").unwrap();
        let mut ws = open(dir.path());

        ws.open_scope_tab(folder.clone());
        let i = ws.tabs.len() - 1;
        if let Pane::Scope(e) = &mut ws.tabs[i] {
            assert_eq!(e.title, "Charges");
            assert!(!e.is_collection);
            e.auth_kind = 2;
            e.auth_a = TextEdit::new("{{token}}");
            e.vars.insert(0, KvRow { key: TextEdit::new("limit"), value: TextEdit::new("20"), enabled: true, file: false });
        }
        ws.save_scope(i).unwrap();
        assert!(matches!(&ws.tabs[i], Pane::Scope(e) if !e.is_dirty()), "the tab stays open, now clean");
        let saved = store::read_container(&folder).unwrap();
        assert_eq!(saved.auth, Auth::Bearer { token: "{{token}}".into() });
        assert_eq!(saved.variables, vec![KeyValue { key: "limit".into(), value: "20".into(), enabled: true }]);

        ws.open_scope_tab(col.clone());
        let c = ws.tabs.len() - 1;
        if let Pane::Scope(e) = &mut ws.tabs[c] {
            assert!(e.is_collection);
            assert_eq!(e.auth_kind, 1, "a collection opens on No auth, not Inherit");
            e.vars.insert(0, KvRow { key: TextEdit::new("baseUrl"), value: TextEdit::new("https://api.dev"), enabled: true, file: false });
        }
        ws.save_scope(c).unwrap();
        let meta = store::read_container(&col).unwrap();
        assert_eq!(meta.auth, Auth::None);
        assert_eq!(meta.variables, vec![KeyValue { key: "baseUrl".into(), value: "https://api.dev".into(), enabled: true }]);
    }

    #[test]
    fn settings_tab_for_a_folder_opens_once() {
        let dir = tempfile::tempdir().unwrap();
        let col = store::create_collection(dir.path(), "Payments API").unwrap();
        let folder = store::create_folder(&col, "Charges").unwrap();
        let mut ws = open(dir.path());
        ws.open_scope_tab(folder.clone());
        ws.open_scope_tab(folder.clone());
        assert_eq!(ws.tabs.len(), 1);
    }
}

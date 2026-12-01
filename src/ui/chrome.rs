//! The frame around the workspace: the top bar, the tab strip, the status bar, toasts, the empty states and the dialogs.

use super::App;
use super::request;
use super::workspace::{CreateKind, ImportState, Pane, Workspace, count_requests, ws_mut};
use crate::appstate;
use rune::{El, FileDialogOptions, Key, KeyEvent, TextEdit, Tx, col, el, icon, row, text};
use rune_kit::shell::Toolbar;
use rune_kit::{Button, ButtonVariant, Dialog, IconButton, IconButtonVariant, Kit, Select, TextArea, TextInput, Toast, ToastRegion, glyphs};

/// "⌘" on macOS, "Ctrl" elsewhere, for shortcut hints.
fn primary_key() -> &'static str {
    if cfg!(target_os = "macos") { "⌘" } else { "Ctrl+" }
}

/// Top bar: the project name (back to the project list), the environment picker, Pull, Push, and Sync with its pending count.
pub fn toolbar(ws: &Workspace, k: &Kit, layer: &mut Vec<El>) -> Toolbar {
    let env_names: Vec<String> = std::iter::once("No environment".to_string()).chain(ws.project.environments.clone()).collect();
    let env_names_ref: Vec<&str> = env_names.iter().map(String::as_str).collect();
    let env_select = Select::new("env", &env_names_ref)
        .label("Environment")
        .current(Some(ws.env.as_deref().unwrap_or("No environment")))
        .open(ws.env_open)
        .width(150.0)
        .surface_fill(super::popup_fill(k))
        .on_toggle(|s: &mut App| ws_mut(s).env_open = !ws_mut(s).env_open)
        .on_close(|s: &mut App| ws_mut(s).env_open = false)
        .on_choose(|s: &mut App, v: &str, _| {
            {
                let ws = ws_mut(s);
                ws.env = (v != "No environment").then(|| v.to_string());
                ws.env_open = false;
            }
            let mut state = std::mem::take(&mut s.app_state);
            if let Some(ws) = s.ws.as_ref() {
                ws.persist(&mut state);
            }
            s.app_state = state;
            s.save();
        })
        .build(k, layer);

    let pending = ws.git.pending.unwrap_or(0);
    let mut sync = row()
        .key("sync-button")
        .h(30.0)
        .px(10.0)
        .gap(6.0)
        .center_y()
        .radius(6.0)
        .border(1.0, k.c.border_base)
        .hover(k.c.hover)
        .on_press(|s: &mut App| {
            let ws = ws_mut(s);
            if !ws.syncing {
                ws.request_sync();
            }
        })
        .child(text(if ws.syncing { "Syncing…" } else { "Sync" }).font(k.ty.ui_medium).color(k.c.text_strong));
    if pending > 0 {
        sync = sync.child(
            row()
                .key("sync-count")
                .px(6.0)
                .h(18.0)
                .radius(9.0)
                .center_y()
                .fill(k.c.surface_raised_base)
                .child(text(pending.to_string()).font(k.ty.text_xsmall_medium).color(k.c.text_strong)),
        );
    }

    let git_btn = |label: &'static str, key: &'static str, pull: bool| {
        Button::new(if ws.syncing { "…" } else { label }).variant(ButtonVariant::Ghost).on_press(move |s: &mut App| {
            let ws = ws_mut(s);
            if !ws.syncing {
                ws.start_git(pull);
            }
        }).build(k).key(key)
    };

    let project = ws.root.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let back = Button::new(project).variant(ButtonVariant::Ghost).on_press(|s: &mut App| {
        s.screen = super::Screen::Projects;
        s.refresh_statuses();
    });
    Toolbar::new()
        .leading(back.build(k).key("project-name"))
        .trailing(row().gap(8.0).center_y().child(env_select).child(git_btn("Pull", "pull-button", true)).child(git_btn("Push", "push-button", false)).child(sync))
}

/// The tab strip: request, settings and environment tabs in one row, and "+" for a new request.
pub fn tab_strip(ws: &Workspace, k: &Kit) -> El {
    let mut tab_row = row().key("tabs").gap(2.0).center_y().scroll_x();
    for (i, pane) in ws.tabs.iter().enumerate() {
        let path = match pane {
            Pane::Request(t) => t.tab.path.as_deref(),
            Pane::Scope(e) => Some(e.dir.as_path()),
            Pane::Env(_) => None,
        };
        let renaming = ws.rename.as_ref().filter(|r| r.in_tab && path == Some(r.path.as_path())).map(|r| &r.name);
        tab_row = tab_row.child(tab_button(k, i, pane, i == ws.active, renaming));
    }
    row()
        .w_full()
        .h(40.0)
        .px(8.0)
        .gap(6.0)
        .center_y()
        .child(tab_row.grow(1.0).min_w(0.0))
        .child(
            IconButton::new(&glyphs::PLUS)
                .variant(IconButtonVariant::Ghost)
                .label("New request")
                .help("New request")
                .shortcut("cmd+t")
                .on_press(|s: &mut App| ws_mut(s).new_request_here())
                .build(k)
                .key("new-tab"),
        )
}

/// One open tab: an icon and its name, a dot while it has unsaved changes, and a close button.
/// Pressing the tab selects it; double-clicking its name renames it. The active tab has the pressed fill and the brighter name.
fn tab_button(k: &Kit, i: usize, pane: &Pane, active: bool, renaming: Option<&TextEdit>) -> El {
    let c = &k.c;
    let ink = if active { c.text_base } else { c.text_faint };
    let lead = match pane {
        Pane::Request(t) => request::method_tag(k, &t.tab.draft.method),
        Pane::Scope(_) => icon(&glyphs::FOLDER, 14.0).color(c.icon_muted),
        Pane::Env(_) => icon(&glyphs::FILE_CODE, 14.0).color(c.icon_muted),
    };
    let title = match pane {
        Pane::Request(t) => t.tab.draft.name.clone(),
        Pane::Scope(e) => e.title.clone(),
        Pane::Env(_) => "Environments".to_string(),
    };
    // The label and the close button are siblings: a press on the button must not also select.
    let mut label = row()
        .key(format!("tab-label-{i}"))
        .gap(6.0)
        .center_y()
        .on_press(move |s: &mut App| {
            let ws = ws_mut(s);
            ws.active = i;
            ws.rename = None;
        })
        .on_double_press(move |s: &mut App| ws_mut(s).start_tab_rename(i))
        .child(lead);
    label = match renaming {
        Some(name) => label.child(
            TextInput::new(name)
                .width(Some(160.0))
                .on_edit(|s: &mut App| &mut ws_mut(s).rename.as_mut().expect("rename open").name)
                .on_submit(|s: &mut App, _| ws_mut(s).commit_rename())
                .on_key(|s: &mut App, ev: &KeyEvent, _: &mut Tx| {
                    if ev.key == Key::Escape {
                        ws_mut(s).rename = None;
                        return true;
                    }
                    false
                })
                .build(k)
                .autofocus()
                .key("tab-rename-input"),
        ),
        None => label.child(text(title).font(k.ty.ui_compact).color(ink).max_w(190.0).truncate()),
    };
    if pane.is_dirty() {
        label = label.child(el().size(6.0, 6.0).radius(3.0).fill(c.warning.icon));
    }
    row()
        .key(format!("tab-{i}"))
        .h(32.0)
        .max_w(240.0)
        .pl(10.0)
        .pr(4.0)
        .gap(4.0)
        .center_y()
        .radius(6.0)
        .fill(if active { c.bg_base } else { rune::Color::TRANSPARENT })
        .hover(c.hover)
        .child(label)
        .child(
            IconButton::new(&glyphs::CLOSE)
                .control_size(rune_kit::ControlSize::Small)
                .variant(IconButtonVariant::GhostMuted)
                .label("Close tab")
                .on_press(move |s: &mut App| ws_mut(s).request_close(i))
                .build(k)
                .key(format!("tab-close-{i}")),
        )
}

/// Bottom bar: branch, sync state with when it last synced, and whether any tab has unsaved changes.
pub fn status_bar(ws: &Workspace, k: &Kit) -> El {
    let c = &k.c;
    let branch = ws.git.branch.clone().map_or("no branch yet".to_string(), |b| format!("⎇ {b}"));
    let mut sync = match ws.git.pending {
        Some(0) => "Nothing to sync".to_string(),
        Some(1) => "1 change to sync".to_string(),
        Some(n) => format!("{n} changes to sync"),
        None => "Sync status unknown".to_string(),
    };
    if let Some(at) = ws.last_synced {
        sync.push_str(&format!(" · Synced {}", appstate::ago(super::now() - at)));
    }
    let unsaved = ws.unsaved();
    let (saved, saved_color) = if unsaved == 0 { ("All changes saved".to_string(), c.text_weak) } else { (format!("{unsaved} unsaved"), c.warning.icon) };
    row()
        .w_full()
        .h(26.0)
        .px(12.0)
        .gap(16.0)
        .center_y()
        .fill(c.surface_base)
        .child(text(branch).font(k.ty.text_small).color(c.text_weak))
        .child(text(sync).font(k.ty.text_small).color(c.text_weak))
        .child(col().grow(1.0))
        .child(text(saved).font(k.ty.text_small).color(saved_color))
}

/// Shown in the main pane while there are no tabs and no collections yet.
pub fn onboarding(k: &Kit) -> El {
    let c = &k.c;
    let step = |n: &str, title: &str, detail: &str| {
        row()
            .w_full()
            .gap(12.0)
            .child(text(n.to_string()).font(k.ty.ui_medium).color(c.text_faint))
            .child(
                col()
                    .gap(2.0)
                    .grow(1.0)
                    .min_w(0.0)
                    .child(text(title.to_string()).font(k.ty.ui_medium).color(c.text_strong))
                    .child(text(detail.to_string()).font(k.ty.text_small).color(c.text_weak).wrap()),
            )
    };
    let card = col()
        .key("onboarding")
        .w(440.0)
        .gap(16.0)
        .padding(24.0)
        .radius(10.0)
        .fill(c.surface_raised_base)
        .border(1.0, c.border_weak)
        .child(text("This project is empty").font(k.ty.body_medium).color(c.text_strong))
        .child(step("1", "Create a request", "It goes into a collection. If you don't have one yet, \"My Collection\" is made for you."))
        .child(step("2", "Send it", "Use {{variables}} from an environment to switch between Dev, Staging and Prod."))
        .child(step("3", "Sync", "Sync commits your requests and pushes them, so they show up on your other machines."))
        .child(
            row()
                .gap(8.0)
                .child(
                    Button::new("New request")
                        .variant(ButtonVariant::Contrast)
                        .on_press(|s: &mut App| ws_mut(s).start_create(CreateKind::Request, None))
                        .build(k)
                        .key("onboarding-new-request"),
                )
                .child(
                    Button::new("New collection")
                        .variant(ButtonVariant::Outline)
                        .on_press(|s: &mut App| ws_mut(s).start_create(CreateKind::Collection, None))
                        .build(k),
                ),
        );
    col().w_full().h_full().center().child(card)
}

/// Shown when the project has collections but no tab is open.
pub fn no_tab(k: &Kit) -> El {
    let c = &k.c;
    col()
        .key("no-tab")
        .w_full()
        .h_full()
        .center()
        .gap(10.0)
        .child(icon(&glyphs::ARROW_RIGHT, 40.0).color(c.icon_faint))
        .child(text("Nothing open yet").font(k.ty.body_medium).color(c.text_strong))
        .child(text("Pick a request on the left, or start a new one.").color(c.text_weak))
        .child(
            row()
                .gap(8.0)
                .child(
                    Button::new("New request")
                        .variant(ButtonVariant::Contrast)
                        .on_press(|s: &mut App| ws_mut(s).new_request_here())
                        .build(k)
                        .key("empty-new-request"),
                )
                .child(
                    Button::new("Import…")
                        .variant(ButtonVariant::Ghost)
                        .on_press(|s: &mut App| ws_mut(s).import = Some(super::workspace::ImportState::new()))
                        .build(k),
                ),
        )
        .child(text(format!("Tip: right-click anything in the sidebar for more actions ({} T for a new request)", primary_key())).font(k.ty.text_small).color(c.text_faint))
}

/// The toast stack at the bottom right: saved, synced, duplicated, deleted and errors.
pub fn toasts(ws: &Workspace, k: &Kit, layer: &mut Vec<El>) {
    if ws.toasts.is_empty() {
        return;
    }
    let mut region = ToastRegion::new();
    for t in &ws.toasts {
        let id = t.id;
        let glyph = if t.error { &glyphs::CIRCLE_X } else { &glyphs::CHECK };
        region = region.toast(
            Toast::new(format!("toast-{id}"), t.text.clone())
                .icon(k, glyph)
                .closable()
                .on_close(move |s: &mut App| ws_mut(s).toasts.retain(|x| x.id != id))
                .build(k),
        );
    }
    layer.push(region.build(k));
}

/// The dialogs the workspace can open: delete confirmation, unsaved changes, sync secrets and conflicts, and Import.
pub fn dialogs(ws: &Workspace, k: &Kit, layer: &mut Vec<El>) {
    delete_dialog(ws, k, layer);
    sync_dialog(ws, k, layer);
    conflict_dialog(ws, k, layer);
    close_dialog(ws, k, layer);
    save_as_dialog(ws, k, layer);
    import_dialog(ws, k, layer);
}

/// Name an untitled request before it is saved. It is written into the folder the tree last used.
fn save_as_dialog(ws: &Workspace, k: &Kit, layer: &mut Vec<El>) {
    let Some(state) = &ws.save_as else { return };
    let location = match ws.create_target() {
        Some(dir) => ws.display_name(&dir),
        None => "a new collection".to_string(),
    };
    Dialog::new("save-as", "Save request")
        .open(true)
        .width(420.0)
        .fit()
        .description(format!("Saved in {location}."))
        .child(super::dialog_body([
            col()
                .gap(8.0)
                .child(
                    TextInput::new(&state.name)
                        .width(None)
                        .on_edit(|s: &mut App| &mut ws_mut(s).save_as.as_mut().expect("save-as open").name)
                        .on_submit(|s: &mut App, _| ws_mut(s).commit_save_as())
                        .build(k)
                        .autofocus()
                        .key("save-as-name"),
                )
                .children(state.error.clone().map(|e| text(e).font(k.ty.text_small).color(k.c.danger.icon)))
                .child(
                    row()
                        .gap(8.0)
                        .justify_end()
                        .w_full()
                        .child(Button::new("Cancel").variant(ButtonVariant::Ghost).on_press(|s: &mut App| ws_mut(s).save_as = None).build(k))
                        .child(Button::new("Save").variant(ButtonVariant::Contrast).on_press(|s: &mut App| ws_mut(s).commit_save_as()).build(k).key("save-as-confirm")),
                ),
        ]))
        .on_close(|s: &mut App| ws_mut(s).save_as = None)
        .build(k, layer);
}

fn delete_dialog(ws: &Workspace, k: &Kit, layer: &mut Vec<El>) {
    let Some(path) = ws.confirm_delete.clone() else { return };
    let name = ws.display_name(&path);
    let what = if path.is_dir() {
        let n = count_requests(&path);
        format!("Delete '{name}' and {n} request{} inside it?", if n == 1 { "" } else { "s" })
    } else {
        format!("Delete '{name}'?")
    };
    let target = path.clone();
    Dialog::new("delete", "Delete")
        .open(true)
        .width(420.0)
        .fit()
        .description(format!("{what} The files are removed from disk and can't be undone."))
        .child(super::dialog_body([
            row()
                .gap(8.0)
                .justify_end()
                .w_full()
                .child(Button::new("Cancel").variant(ButtonVariant::Ghost).on_press(|s: &mut App| ws_mut(s).confirm_delete = None).build(k))
                .child(
                    Button::new("Delete")
                        .variant(ButtonVariant::Contrast)
                        .on_press(move |s: &mut App| {
                            let ws = ws_mut(s);
                            ws.confirm_delete = None;
                            ws.delete_node(&target);
                        })
                        .build(k)
                        .key("delete-confirm"),
                ),
        ]))
        .on_close(|s: &mut App| ws_mut(s).confirm_delete = None)
        .build(k, layer);
}

fn sync_dialog(ws: &Workspace, k: &Kit, layer: &mut Vec<El>) {
    let Some(hits) = &ws.sync_hits else { return };
    let mut list = col().gap(6.0);
    for h in hits {
        list = list.child(
            row()
                .gap(8.0)
                .child(text("⚠").color(k.c.warning.icon))
                .child(text(h.file.clone()).font(k.ty.mono).color(k.c.text_base))
                .child(text(h.field.clone()).font(k.ty.text_small).color(k.c.text_weak)),
        );
    }
    Dialog::new("secrets", "Possible secrets in this sync")
        .open(true)
        .width(460.0)
        .fit()
        .description("These fields contain literal values instead of {{variables}}. They will be committed and pushed.")
        .child(super::dialog_body([
            list,
            row()
                .gap(8.0)
                .justify_end()
                .w_full()
                .child(Button::new("Cancel").variant(ButtonVariant::Ghost).on_press(|s: &mut App| ws_mut(s).sync_hits = None).build(k))
                .child(Button::new("Commit anyway").variant(ButtonVariant::Contrast).on_press(|s: &mut App| ws_mut(s).start_sync()).build(k)),
        ]))
        .on_close(|s: &mut App| ws_mut(s).sync_hits = None)
        .build(k, layer);
}

fn conflict_dialog(ws: &Workspace, k: &Kit, layer: &mut Vec<El>) {
    let Some(files) = &ws.conflicts else { return };
    let mut list = col().gap(4.0);
    for f in files {
        list = list.child(text(f.clone()).font(k.ty.mono).color(k.c.text_base));
    }
    Dialog::new("conflicts", "Sync stopped: conflicting changes")
        .open(true)
        .width(460.0)
        .fit()
        .description("These files changed both here and on the remote. Your commit is kept; resolve the files in your git tool, then Sync again.")
        .child(super::dialog_body([
            list,
            row().w_full().justify_end().child(Button::new("OK").variant(ButtonVariant::Contrast).on_press(|s: &mut App| ws_mut(s).conflicts = None).build(k)),
        ]))
        .on_close(|s: &mut App| ws_mut(s).conflicts = None)
        .build(k, layer);
}

/// Asks before closing a tab that has unsaved changes. Save writes it and closes; Discard closes without saving.
fn close_dialog(ws: &Workspace, k: &Kit, layer: &mut Vec<El>) {
    let Some(i) = ws.close_prompt else { return };
    let noun = match ws.tabs.get(i) {
        Some(Pane::Scope(_)) => "These settings",
        Some(Pane::Env(_)) => "This environment",
        _ => "This request",
    };
    Dialog::new("close", "Unsaved changes")
        .open(true)
        .width(420.0)
        .fit()
        .description(format!("{noun} has unsaved changes."))
        .child(super::dialog_body([
            row()
                .gap(8.0)
                .justify_end()
                .w_full()
                .child(Button::new("Cancel").variant(ButtonVariant::Ghost).on_press(|s: &mut App| ws_mut(s).close_prompt = None).build(k))
                .child(
                    Button::new("Discard")
                        .variant(ButtonVariant::Outline)
                        .on_press(move |s: &mut App| {
                            let ws = ws_mut(s);
                            ws.close_prompt = None;
                            ws.close_tab(i);
                        })
                        .build(k),
                )
                .child(
                    Button::new("Save")
                        .variant(ButtonVariant::Contrast)
                        .on_press(move |s: &mut App| {
                            let ws = ws_mut(s);
                            ws.close_prompt = None;
                            if ws.tabs.get(i).is_some_and(|p| matches!(p, Pane::Request(t) if t.tab.path.is_none())) {
                                // An untitled tab closes only once the save-as dialog has named and written it.
                                ws.open_save_as(i, true);
                            } else if ws.save_tab(i).is_ok() {
                                ws.close_tab(i);
                            }
                        })
                        .build(k),
                ),
        ]))
        .on_close(|s: &mut App| ws_mut(s).close_prompt = None)
        .build(k, layer);
}

fn import_dialog(ws: &Workspace, k: &Kit, layer: &mut Vec<El>) {
    let Some(state) = &ws.import else { return };
    let body = match &state.summary {
        Some(lines) => {
            let mut list = col().gap(4.0);
            for line in lines {
                list = list.child(text(line.clone()).font(k.ty.text_small).color(k.c.text_base));
            }
            col().gap(10.0).child(list).child(
                row().w_full().justify_end().child(Button::new("Done").variant(ButtonVariant::Contrast).on_press(|s: &mut App| ws_mut(s).import = None).build(k)),
            )
        }
        None => import_form(state, k),
    };
    Dialog::new("import", "Import")
        .open(true)
        .width(560.0)
        .fit()
        .child(super::dialog_body([body]))
        .on_close(|s: &mut App| ws_mut(s).import = None)
        .build(k, layer);
}

/// The paste box, the file picker, and the Import / Cancel row of the Import dialog.
fn import_form(state: &ImportState, k: &Kit) -> El {
    let file = match &state.file {
        Some(path) => path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
        None => "No file chosen".into(),
    };
    let mut body = col()
        .gap(10.0)
        .child(
            TextArea::new(&state.text)
                .placeholder("Paste a curl command, a Postman collection or environment, or an OpenAPI spec")
                .rows(8)
                .width(None)
                .on_edit(|s: &mut App| &mut ws_mut(s).import.as_mut().expect("import open").text)
                .build(k)
                .key("import-text"),
        )
        .child(
            row().gap(8.0).center_y().child(Button::new("Choose file…").variant(ButtonVariant::Outline).build(k).on_press_tx(|_s: &mut App, tx: &mut Tx| {
                tx.open_file(FileDialogOptions { title: "Choose a file to import".into(), ..Default::default() }, |s: &mut App, result, _tx| {
                    let Some(state) = ws_mut(s).import.as_mut() else { return };
                    match result {
                        Ok(Some(path)) => {
                            state.file = Some(path);
                            state.error = None;
                        }
                        Ok(None) => {}
                        Err(e) => state.error = Some(e.to_string()),
                    }
                });
            }))
            .child(text(file).font(k.ty.mono).color(k.c.text_weak).truncate()),
        );
    if let Some(e) = &state.error {
        body = body.child(text(e.clone()).font(k.ty.text_small).color(k.c.danger.icon));
    }
    body.child(
        row()
            .gap(8.0)
            .justify_end()
            .w_full()
            .child(Button::new("Cancel").variant(ButtonVariant::Ghost).on_press(|s: &mut App| ws_mut(s).import = None).build(k))
            .child(
                Button::new("Import")
                    .variant(ButtonVariant::Contrast)
                    .on_press(|s: &mut App| {
                        ws_mut(s).run_import();
                        s.persist_workspace();
                    })
                    .build(k)
                    .key("import-confirm"),
            ),
    )
}

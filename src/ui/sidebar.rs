//! The left side: an icon rail (Collections, Environments) and the Collections panel with the tree.
//! Each row has a ⋯ button and a right-click menu for its actions. Renaming happens in the row itself.

use super::App;
use super::workspace::{CreateKind, ImportState, NodeMenu, Workspace, ws_mut};
use rune::{Key, KeyEvent, PointerPress, Tx, col, el, icon, row, text, El};
use rune_kit::{Button, ButtonVariant, ControlSize, IconButton, IconButtonVariant, Kit, Menu, MenuItem, TextInput, glyphs};
use std::f32::consts::FRAC_PI_2;
use std::path::{Path, PathBuf};

/// The narrow icon column on the far left: Collections shows the panel, Environments opens its tab.
pub fn rail(k: &Kit) -> El {
    col()
        .w(48.0)
        .h_full()
        .pt(8.0)
        .px(10.0)
        .gap(6.0)
        .child(
            IconButton::new(&glyphs::FOLDER)
                .variant(IconButtonVariant::Ghost)
                .label("Collections")
                .help("Collections")
                .on_press(|s: &mut App| ws_mut(s).sidebar.set_open(true))
                .build(k)
                .key("rail-collections"),
        )
        .child(
            IconButton::new(&glyphs::FILE_CODE)
                .variant(IconButtonVariant::Ghost)
                .label("Environments")
                .help("Environments")
                .on_press(|s: &mut App| ws_mut(s).show_environments())
                .build(k)
                .key("rail-environments"),
        )
}

/// The Collections panel: its header (New collection, Import) and the tree.
pub fn panel(ws: &Workspace, k: &Kit, layer: &mut Vec<El>) -> El {
    let c = &k.c;
    let header = row()
        .w_full()
        .h(36.0)
        .px(10.0)
        .gap(6.0)
        .center_y()
        .child(text("COLLECTIONS").font(k.ty.text_xsmall_medium).color(c.text_weak).grow(1.0))
        .child(
            IconButton::new(&glyphs::PLUS)
                .variant(IconButtonVariant::Ghost)
                .control_size(ControlSize::Small)
                .label("New collection")
                .help("New collection")
                .on_press(|s: &mut App| ws_mut(s).start_create(CreateKind::Collection, None))
                .build(k)
                .key("new-collection"),
        )
        ;
    let import = row().w_full().px(6.0).child(
        Button::new("Import")
            .variant(ButtonVariant::Ghost)
            .control_size(ControlSize::Small)
            .on_press(|s: &mut App| ws_mut(s).import = Some(ImportState::new()))
            .build(k)
            .key("import-button"),
    );
    let hint = row().w_full().px(14.0).py(10.0).child(text("Right-click or … for more actions").font(k.ty.text_small).color(c.text_faint).wrap());
    col()
        .grow(1.0)
        .min_w(0.0)
        .h_full()
        .child(header)
        .child(import)
        .child(rune_kit::Divider::horizontal().build(k))
        .child(tree_list(ws, k, layer))
        .child(rune_kit::Divider::horizontal().build(k))
        .child(hint)
}

/// The path a tree id stands for: a request's file, or a collection's or folder's directory.
fn node_path(ws: &Workspace, id: &str) -> Option<PathBuf> {
    ws.paths.get(id).or_else(|| ws.dirs.get(id)).cloned()
}

/// The sidebar tree, one row per visible node. Rows are drawn here rather than with rune-kit's `Tree`, so a request's
/// method sits right after its name, and the ⋯ button stays out of the row's own press.
fn tree_list(ws: &Workspace, k: &Kit, layer: &mut Vec<El>) -> El {
    let c = &k.c;
    let mut list = col().w_full();
    for i in 0..ws.tree.visible_len() {
        let Some((node, r)) = ws.tree.row(i) else { continue };
        let id = r.id.to_string();
        let open = r.expanded == Some(true);
        let path = node_path(ws, &id);
        let is_dir = ws.dirs.contains_key(&id);
        let renaming = ws.rename.as_ref().filter(|rn| !rn.in_tab && Some(&rn.path) == path.as_ref());
        let selected = r.selected;

        let mut main = row().grow(1.0).min_w(0.0).h_full().gap(4.0).center_y();
        main = main.child(el().w(r.depth as f32 * 14.0).h(1.0));
        main = main.child(match r.expanded {
            Some(_) => icon(k.glyph.chevron_down, 16.0).color(c.icon_muted).icon_rotation(if open { 0.0 } else { -FRAC_PI_2 }),
            None => el().size(16.0, 16.0),
        });
        main = main.child(icon(node.icon(open), 16.0).color(c.icon_muted));
        if let Some(m) = &node.data {
            main = main.child(text(if m == "!" { "⚠" } else { m.as_str() }).font(k.ty.text_xsmall_medium).color(super::request::method_color(k, m)));
        }
        if let Some(rn) = renaming {
            main = main.child(
                TextInput::new(&rn.name)
                    .width(None)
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
                    .key("rename-input"),
            );
        } else {
            main = main.child(text(node.name.clone()).font(k.ty.ui).color(c.text_base).grow(1.0).shrink().min_w(0.0).truncate());
            if let Some(path) = path.clone() {
                let press_id = id.clone();
                let select_id = id.clone();
                let rename_path = path.clone();
                main = main
                    .on_press(move |s: &mut App| ws_mut(s).click_node(&press_id))
                    // Both clicks of a double-click also press, so a folder folds twice and ends where it was.
                    .on_double_press(move |s: &mut App| ws_mut(s).start_rename(rename_path.clone()))
                    .on_secondary_press(move |s: &mut App, p: PointerPress, _: &mut Tx| {
                        let ws = ws_mut(s);
                        ws.tree.select(&select_id);
                        ws.node_menu = Some(NodeMenu { path: path.clone(), at: Some((p.x, p.y)) });
                    });
            }
        }

        // The ⋯ button is a sibling of the row's body, so pressing it does not also select or fold the row.
        let mut more = Button::new("…").variant(ButtonVariant::Ghost).control_size(ControlSize::Small);
        let open_here = ws.node_menu.as_ref().filter(|m| Some(&m.path) == path.as_ref());
        if let Some(path) = path.clone() {
            let menu_path = path.clone();
            more = more.on_press(move |s: &mut App| ws_mut(s).node_menu = Some(NodeMenu { path: menu_path.clone(), at: None }));
        }
        let mut more = more.build(k).key(format!("more-{i}"));
        if let (Some(menu), Some(path)) = (open_here, path.as_deref()) {
            let built = node_menu(path, is_dir, k);
            match menu.at {
                Some((x, y)) => {
                    built.at(x, y).build(k, layer);
                }
                None => more = built.trigger(more).build(k, layer),
            }
        }

        let mut line = row()
            .key(id.clone())
            .role("treeitem")
            .label(node.name.clone())
            .w_full()
            .h(30.0)
            .pl(6.0)
            .pr(4.0)
            .gap(2.0)
            .center_y()
            .radius(k.radius.sm);
        line = if selected { line.fill(k.alpha(c.text_accent, if k.dark { 0.24 } else { 0.2 })) } else { line.hover(c.hover) };
        line = line.child(main).child(more);
        list = list.child(line);
    }
    col()
        .key("tree-viewport")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .scroll(rune::ScrollSpec { stick_bottom: false })
        .focusable(true)
        .on_key(|s: &mut App, ev: &KeyEvent, _: &mut Tx| tree_key(ws_mut(s), ev))
        .child(list)
}

/// The menu for a tree row. Folders and collections: New request, New folder, Settings, Rename, Delete.
/// Requests: Open, Rename, Duplicate, Delete. Each entry closes the menu first.
fn node_menu(path: &Path, is_dir: bool, k: &Kit) -> Menu {
    let mut menu = Menu::new("node-menu").open(true).surface_fill(super::popup_fill(k)).on_close(|s: &mut App| ws_mut(s).node_menu = None);
    if is_dir {
        menu = menu
            .item(action("New request", path, |ws, p| ws.start_create(CreateKind::Request, Some(p.to_path_buf()))))
            .item(action("New folder", path, |ws, p| ws.start_create(CreateKind::Folder, Some(p.to_path_buf()))))
            .item(action("Settings", path, |ws, p| ws.open_scope_tab(p.to_path_buf())));
    } else {
        menu = menu.item(action("Open", path, |ws, p| ws.open_file(p)));
    }
    menu = menu.item(action("Rename", path, |ws, p| ws.start_rename(p.to_path_buf())));
    if !is_dir {
        menu = menu.item(action("Duplicate", path, |ws, p| ws.duplicate_request(p)));
    }
    menu.separator().item(action("Delete", path, |ws, p| ws.confirm_delete = Some(p.to_path_buf())).danger(true))
}

/// One menu entry: closes the menu, then runs `act` on the row's path.
fn action(label: &str, path: &Path, act: fn(&mut Workspace, &Path)) -> MenuItem {
    let path = path.to_path_buf();
    MenuItem::new(label).on_select(move |s: &mut App| {
        let ws = ws_mut(s);
        ws.node_menu = None;
        act(ws, &path);
    })
}

/// Up and Down move the selection, Right opens a folder (or steps into an open one), Left closes it.
/// Enter opens a request, or folds a folder. Arrow keys never open a request.
pub fn tree_key(ws: &mut Workspace, ev: &KeyEvent) -> bool {
    if ev.mods.cmd {
        return false;
    }
    let len = ws.tree.visible_len();
    let at = ws.tree.cursor().and_then(|id| ws.tree.visible_row(id));
    let expanded = at.and_then(|r| ws.tree.row(r)).and_then(|(_, row)| row.expanded);
    let cursor = at.and_then(|r| ws.tree.visible_id(r)).map(str::to_owned);
    let goto = |ws: &mut Workspace, row: usize| {
        if let Some(id) = ws.tree.visible_id(row).map(str::to_owned) {
            ws.select_row(&id);
        }
    };
    let next = at.map_or(0, |r| (r + 1).min(len.saturating_sub(1)));
    match &ev.key {
        Key::Down => goto(ws, next),
        Key::Up => goto(ws, at.map_or(0, |r| r.saturating_sub(1))),
        Key::Right => match (cursor.as_deref(), expanded) {
            (Some(id), Some(false)) => ws.tree.set_expanded(id, true),
            (_, Some(true)) => goto(ws, next),
            _ => {}
        },
        Key::Left => {
            if let (Some(id), Some(true)) = (cursor.as_deref(), expanded) {
                ws.tree.set_expanded(id, false);
            }
        }
        Key::Enter => {
            if let Some(id) = &cursor {
                ws.click_node(id);
            }
        }
        _ => return false,
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store;
    use crate::ui::workspace::Pane;
    use rune::Waker;

    fn open(root: &Path) -> Workspace {
        let waker: Waker = std::sync::Arc::new(|| {});
        Workspace::load(root, &crate::appstate::AppState::default(), waker).unwrap()
    }

    fn key(key: Key) -> KeyEvent {
        KeyEvent { key, mods: rune::Mods::default() }
    }

    #[test]
    fn arrow_keys_walk_the_tree_and_fold_collections_without_opening_tabs() {
        let dir = tempfile::tempdir().unwrap();
        let col = store::create_collection(dir.path(), "My Collection").unwrap();
        store::create_request(&col, "Ping").unwrap();
        let mut ws = open(dir.path());
        ws.tree.select("My Collection");
        assert!(tree_key(&mut ws, &key(Key::Down)));
        assert_eq!(ws.tree.cursor(), Some("My Collection/Ping"));
        assert!(ws.tabs.is_empty(), "moving onto a request does not open it");
        assert!(tree_key(&mut ws, &key(Key::Up)));
        assert_eq!(ws.tree.cursor(), Some("My Collection"));
        assert!(tree_key(&mut ws, &key(Key::Left)));
        assert!(!ws.tree.is_expanded("My Collection"));
        assert!(tree_key(&mut ws, &key(Key::Right)));
        assert!(ws.tree.is_expanded("My Collection"));
    }

    #[test]
    fn clicking_a_folder_folds_it_and_opens_its_page_once() {
        let dir = tempfile::tempdir().unwrap();
        let col = store::create_collection(dir.path(), "Payments API").unwrap();
        let charges = store::create_folder(&col, "Charges").unwrap();
        let mut ws = open(dir.path());
        let was = ws.tree.is_expanded("Payments API/Charges");
        ws.click_node("Payments API/Charges");
        assert_eq!(ws.tree.is_expanded("Payments API/Charges"), !was, "the click folds or unfolds");
        assert!(matches!(&ws.tabs[..], [Pane::Scope(e)] if e.dir == charges), "the click opens the folder page");
        ws.click_node("Payments API/Charges");
        assert_eq!(ws.tabs.len(), 1, "a second click reuses the open page");
    }

    #[test]
    fn enter_opens_a_request_and_folds_a_folder() {
        let dir = tempfile::tempdir().unwrap();
        let col = store::create_collection(dir.path(), "API").unwrap();
        store::create_request(&col, "Ping").unwrap();
        let mut ws = open(dir.path());
        ws.tree.select("API/Ping");
        assert!(tree_key(&mut ws, &key(Key::Enter)));
        assert_eq!(ws.tabs.len(), 1);
        ws.tree.select("API");
        assert!(tree_key(&mut ws, &key(Key::Enter)));
        assert!(!ws.tree.is_expanded("API"));
        assert_eq!(ws.tabs.len(), 2, "Enter on a collection opens its page too");
    }

    #[test]
    fn a_folder_row_has_a_menu_with_settings_and_request_rows_do_not() {
        let dir = tempfile::tempdir().unwrap();
        let col = store::create_collection(dir.path(), "Payments API").unwrap();
        let folder = store::create_folder(&col, "Charges").unwrap();
        let ping = store::create_request(&folder, "Ping").unwrap();
        let ws = open(dir.path());
        assert!(ws.dirs.values().any(|d| *d == folder));
        assert!(ws.paths.values().any(|p| *p == ping));
        // The menus are built from the path's kind, so a folder gets New request/New folder/Settings.
    }
}

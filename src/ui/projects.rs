//! Projects screen: searchable table of projects, plus Open existing / New / Clone.

use super::{App, now};
use crate::appstate;
use rune::{El, FileDialogOptions, Tx, col, row, spacer, text};
use rune_kit::{Button, ButtonVariant, Divider, Kit, TextInput};

fn status_label(k: &Kit, status: Option<&String>) -> (&'static str, rune::Color) {
    let c = &k.c;
    match status.map(String::as_str) {
        Some("changes") => ("● changes", c.warning.icon),
        Some("no remote") => ("no remote", c.text_faint),
        Some("synced") => ("✓ synced", c.text_weak),
        Some(_) => ("not a repository", c.danger.icon),
        None => ("…", c.text_faint),
    }
}

fn folder_options(title: &str) -> FileDialogOptions {
    FileDialogOptions { title: title.into(), ..Default::default() }
}

pub fn view(s: &App, k: &Kit, layer: &mut Vec<El>) -> El {
    let c = &k.c;
    let head = |t: &'static str| text(t).font(k.ty.text_small_medium).color(c.text_weak);
    let columns = |a: El, b: El, st: El, d: El, action: El| {
        row()
            .w_full()
            .px(12.0)
            .gap(16.0)
            .center_y()
            .child(col().w(220.0).child(a))
            .child(col().grow(1.0).min_w(0.0).child(b))
            .child(col().w(120.0).child(st))
            .child(col().w(90.0).child(d))
            .child(col().w(72.0).child(action))
    };

    let entries = s.app_state.recent(&s.search.text);
    let header = row()
        .w_full()
        .gap(12.0)
        .center_y()
        .child(text("Projects").font(k.ty.body_medium).color(c.text_strong))
        .child(text(format!("{}", s.app_state.projects.len())).font(k.ty.text_small).color(c.text_weak))
        .child(spacer())
        .child(
            TextInput::new(&s.search)
                .placeholder("Search projects")
                .width(Some(260.0))
                .on_edit(|s: &mut App| &mut s.search)
                .build(k),
        )
        .child(Button::new("Open existing").variant(ButtonVariant::Ghost).build(k).on_press_tx(|_s: &mut App, tx: &mut Tx| {
            tx.open_folder(folder_options("Open a project folder"), |s: &mut App, result, _tx| match result {
                Ok(Some(path)) => s.open_existing(path),
                Ok(None) => {}
                Err(e) => s.notice = Some(e.to_string()),
            });
        }))
        .child(Button::new("New").variant(ButtonVariant::Outline).build(k).on_press_tx(|_s: &mut App, tx: &mut Tx| {
            tx.open_folder(folder_options("Choose an empty folder for the new project"), |s: &mut App, result, _tx| match result {
                Ok(Some(path)) => s.create_new(path),
                Ok(None) => {}
                Err(e) => s.notice = Some(e.to_string()),
            });
        }))
        .child(
            Button::new("Clone")
                .variant(ButtonVariant::Contrast)
                .on_press(|s: &mut App| {
                    s.clone_open = true;
                    s.notice = None;
                })
                .build(k),
        );

    let mut list = col().w_full();
    if entries.is_empty() {
        let msg = if s.app_state.projects.is_empty() { "No projects yet" } else { "No projects match" };
        list = list.child(col().w_full().py(32.0).center().child(text(msg).color(c.text_weak)));
    }
    for (i, project) in entries.iter().enumerate() {
        let (label, color) = status_label(k, s.statuses.get(&project.path));
        let synced = project
            .last_synced
            .map(|t| appstate::ago(now() - t))
            .unwrap_or_else(|| "never".into());
        let open_path = project.path.clone();
        let remove_path = project.path.clone();
        if i > 0 {
            list = list.child(Divider::horizontal().build(k));
        }
        let remove = Button::new("Remove")
            .variant(ButtonVariant::Ghost)
            .on_press(move |s: &mut App| s.remove_project(&remove_path))
            .build(k);
        list = list.child(
            columns(
                text(project.name()).font(k.ty.ui_medium).color(c.text_strong).truncate(),
                text(project.path.display().to_string()).font(k.ty.text_small).color(c.text_weak).truncate(),
                text(label).font(k.ty.text_small).color(color),
                text(synced).font(k.ty.text_small).color(c.text_weak),
                remove,
            )
            .key(project.path.display().to_string())
            .h(40.0)
            .radius(6.0)
            .hover_fill(c.surface_hover)
            .on_press(move |s: &mut App| s.open_project(&open_path)),
        );
    }

    let mut page = col()
        .w_full()
        .max_w(1000.0)
        .h_full()
        .px(24.0)
        .pt(52.0)
        .gap(12.0)
        .child(header);
    if let Some(n) = &s.notice {
        page = page.child(text(n.clone()).color(c.danger.icon).wrap());
    }
    page = page
        .child(columns(head("Name"), head("Location"), head("Status"), head("Last synced"), head("")).h(28.0))
        .child(Divider::horizontal().build(k))
        .child(list.scroll(rune::ScrollSpec::default()).grow(1.0).min_h(0.0));

    super::clone_dialog(s, k, layer);
    row().w_full().h_full().justify_center().child(page)
}

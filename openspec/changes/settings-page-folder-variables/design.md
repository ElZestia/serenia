# Design

## Context

See proposal.md for the why. How things work today:

- `Workspace.scope_edit: Option<ScopeEdit>` holds the open collection/folder settings; `settings::scope_dialog` draws it as a 520px `Dialog`. `scope_from_edit` holds the save rules and drops variables for folders.
- `store::read_container` returns no variables for folders; `save_container` ignores them. `FolderMeta` and `store::Folder` have no `variables` field.
- `Workspace::vars_for` builds `vars::build_vars(&col.variables, env)` and uses `store::ancestors_auth` for the auth chain.
- `auth_inputs` (workspace.rs) draws a `Select` with `.open(false)`, and `on_toggle` steps to the next type. The method picker already shows how an opening `Select` works: an `open` bool in state, `on_toggle` / `on_close` / `on_choose`.
- Only `src/ui/` may import rune / rune_kit; storage and resolution stay plain Rust with unit tests.

## Goals / Non-Goals

**Goals:**
- One variable-table helper used by the settings page and, with a Secret column, the environment dialog.
- Folder variables flow through the same path as auth: stored on the folder, collected nearest-first, applied at send time.

**Non-Goals:**
- Reworking the request Params/Headers grid (`kv_grid`); it can adopt the table helper later.
- Using rune-kit's `Table`: it is a virtualised, read-mostly data table (text cells, sort, selection) and does not suit inline text inputs.

## Decisions

- **Main-pane mode, not a new tab type.** When `scope_edit` is `Some`, the main area renders `settings_page` instead of `editor_view`. Selecting a tab, opening a file from the tree, or Cancel sets `scope_edit = None`. Alternative considered: a settings entry in `tabs`, but `UiTab` and the persisted `OpenTab` are request-shaped, so that would touch persistence and dirty tracking for no requested benefit.
- **Page tabs** use the same `SegmentedControl::as_tabs()` as the request editor, with a `section` index on `ScopeEdit` (Auth = 0, Variables = 1).
- **Folder variables in storage.** `FolderMeta.variables: Vec<KeyValue>` with `#[serde(default)]`; `store::Folder` gets `variables`; `read_container` / `save_container` read and write them for folders as for collections. `scope_from_edit` stops dropping folder variables, and the `is_collection` check only decides Inherit.
- **Resolution.** Add `store::ancestors_vars(col, path) -> Vec<Vec<KeyValue>>` beside `ancestors_auth` (nearest folder first). `vars::build_vars(collection, env, folders)` inserts collection vars, then env (non-empty secrets), then the folders from outermost to nearest, skipping disabled ones, so later inserts win. Callers: `Workspace::vars_for` and any tests or import code that call `build_vars` (pass `&[]`).
- **Variable table helper** in `settings.rs`: a header row of small, weak labels over rows of `[Checkbox][Name 180px][Value grow][delete slot 28px]`. The delete slot is always reserved, and empty on the trailing blank row, so nothing shifts. Real `rune_kit::Checkbox` replaces the `☑/☐` buttons. The environment variant swaps the leading checkbox for a trailing Secret `Checkbox` column, since `EnvVar` has no enabled flag.
- **Auth dropdown.** `auth_inputs` takes `open: bool` and `on_toggle` / `on_close` / `on_choose(kind)` closures, following the method picker. The offered kinds come from a slice (collections pass `AUTH_KINDS[1..]`). Fields go in a row beside the picker: each a small label over a `TextInput`, Basic and API key side by side. Open state is `auth_open` on `UiTab` (request) and on `ScopeEdit` (settings). This removes `next_auth_kind` and the "cycles on click" hint.
- **Settings entry point unchanged:** the sidebar "Settings…" button still calls `open_scope`.

## Risks / Trade-offs

- [Unsaved settings edits are dropped when the user clicks away] → Same behaviour as today's dialog Cancel, stated in the spec. A dirty prompt can come later if it is missed.
- [Folder > environment precedence surprises someone switching environments] → It follows Bruno, and the unresolved/resolved display already shows final values. The settings page notes that folder values override the environment.
- [`MODIFIED Resolution order` targets a requirement that only exists in the unarchived `add-mvp` change] → Archive `add-mvp` before this change; noted in the proposal.
- [Fixed 180px name column cuts long names] → Inputs scroll horizontally; matches the request grid's fixed key column.

## Migration Plan

No migration: old `_folder.toml` files load with empty variables, and files without folder variables serialize the same way (empty vec skipped via `skip_serializing_if`, so existing folder files show no diff on save).

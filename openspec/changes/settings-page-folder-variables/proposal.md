# Proposal

## Why

The auth and variables screens are hard to use. The auth type picker cycles one type per click instead of opening. Variable rows use `☑`/`☐` text buttons with no column headings. Delete and Secret buttons appear and disappear while typing, so rows jump around. Folders also cannot hold variables, even though they already hold auth. Bruno supports folder variables, and both Bruno and Postman edit collection/folder settings on a full page with tabs and proper tables. This change follows that model.

## What Changes

- Collection and folder settings open as a page in the main area, replacing the small settings dialog. The page has a title line, Cancel / Save, and `Auth` / `Variables` tabs.
- Folders can store variables in `_folder.toml`, and requests inside the folder use them when sent.
- Resolution order gains folder variables, following Bruno: nearest folder > outer folders > environment (secret file, then committed file) > collection. **BREAKING** only for projects that would add folder variables; existing projects resolve exactly as before.
- Variable lists (collection, folder, environment) become tables with a heading row, a real checkbox per row, and a delete control on every filled row, so columns stay put while typing. Environment tables get a Secret column.
- The auth type picker becomes a dropdown that opens and lists every type, on both the request Auth tab and the settings page.
- Out of scope:
  - settings as a tab in the tab strip
  - folder headers, scripts or docs
  - import changes (Postman folders carry no variables)

## Capabilities

### New Capabilities
- `container-settings`: the collection/folder settings page: how it opens and closes, its Auth and Variables tabs, saving, and the variable table it shares with the environment editor.

### Modified Capabilities
- `variables`: adds folder variables and changes the resolution order to include them; adds the environment editor table.
- `request-auth`: the auth type picker opens as a dropdown instead of cycling.

## Impact

- `src/model.rs`: `FolderMeta` gains `variables` (serde default, so existing files load unchanged).
- `src/store.rs`: `Folder` carries variables; `read_container` / `save_container` handle folder variables; a folder-variable chain helper next to `ancestors_auth`.
- `src/vars.rs`: `build_vars` takes the folder chain.
- `src/ui/workspace.rs`, `src/ui/settings.rs`: settings page in the main pane, table widget, auth dropdown, environment dialog table.
- Specs: the `variables` and `request-auth` capabilities are introduced by the unarchived `add-mvp` change, so `add-mvp` must be archived before this change.
- No new dependencies. Same behaviour on macOS, Windows and Linux (pure layout; no platform code).

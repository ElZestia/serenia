# Tasks

## 1. Folder variables in storage and resolution (specs: variables)

- [x] 1.1 Add `variables: Vec<KeyValue>` to `FolderMeta` (`#[serde(default, skip_serializing_if = "Vec::is_empty")]`) and to `store::Folder`, filled when the tree loads. Verify with a `store` test: a `_folder.toml` without variables loads with an empty list and its auth intact, and saving it back writes no `variables` key.
- [x] 1.2 Make `read_container` / `save_container` read and write folder variables like collection ones, and update their doc comments. Verify by extending `container_auth_and_variables_round_trip`: a folder saved with `limit=20` reads back with it.
- [x] 1.3 Add `store::ancestors_vars(col, path)` returning folder variable lists nearest-first, mirroring `ancestors_auth`. Verify with a test on Payments/Charges nesting: a request in Charges gets `[charges_vars, payments_vars]`.
- [x] 1.4 Change `vars::build_vars(collection, env, folders)` to apply collection, then env (non-empty secrets), then folders outermost to nearest, skipping disabled ones; update callers (`Workspace::vars_for`, `tests/http.rs`, vars tests). Verify with `vars` tests for every Resolution order scenario: env over collection, folder over env, nearest folder wins, disabled folder variable falls through to env.
- [x] 1.5 Add an end-to-end check that a folder variable reaches the wire: in `tests/http.rs`, a request in a folder defining `id` sends `/items/{{id}}` as the folder's value. Verify with `cargo test --test http`.

## 2. Auth dropdown (specs: request-auth)

- [x] 2.1 Rework `auth_inputs` to take the allowed kinds, an `open` flag and `on_toggle` / `on_close` / `on_choose` closures (as the method `Select` does), and lay out each field as a label over a `TextInput` in a row beside the picker. Add `auth_open` to `UiTab`. Remove the cycling and its hint text. Verify with a `Runtime` test: opening the request auth dropdown and choosing "API key" sets kind 4 and shows Key and Value; clicking away leaves the kind unchanged.

## 3. Settings page (specs: container-settings)

- [x] 3.1 Add `section` and `auth_open` to `ScopeEdit`; render `settings_page` in the main area instead of `editor_view` while `scope_edit` is `Some`, with the "<name> · Collection|Folder settings" title, Cancel / Save and `Auth` / `Variables` tabs. Remove `scope_dialog`. Close the page on tab select and on opening a file from the tree. Verify with `ui::workspace` tests: open_scope then open_file clears `scope_edit` and leaves the folder file unchanged.
- [x] 3.2 Build the Auth tab with the new `auth_inputs` (collections offer every kind except Inherit) and the inheritance hint. Drop `next_auth_kind` and its test. Verify the existing `collection_cannot_inherit_and_keeps_disabled_variables` test still passes, plus a test that the collection kind list excludes Inherit.
- [x] 3.3 Build the variable table helper (heading row Name / Value, `rune_kit::Checkbox` per row, 180px name column, value column that grows, reserved 28px delete slot left empty on the trailing blank row, dimmed disabled rows) and use it on the Variables tab for collections and folders, with the committed-values warning and a note that folder values override the environment. Make `scope_from_edit` keep folder variables. Verify by updating `collection_cannot_inherit_and_keeps_disabled_variables` (a folder now keeps its variables) and `settings_save_folder_auth_and_collection_variables` (folder `limit=20` saved and read back); a duplicate name still errors with "Variable baseUrl is listed twice".
- [x] 3.4 Add headless scenes `folder-settings` and `collection-settings` to `ui::run` (scratch project with a collection, a folder and two variables, settings open on the Variables tab). Verify with `--snap` renders that the columns line up and the trailing blank row has the same column positions as filled rows, with `--chrome` reporting 0 overlapping elements.

## 4. Environment dialog table (specs: variables)

- [x] 4.1 Use the table helper in `env_dialog` with Name / Value / Secret columns (Secret as a `Checkbox`, delete slot reserved), replacing the "Secret ☑/☐" button. Verify `environment_editor_saves_renames_and_deletes` still passes and add an `environments` headless scene, snapped with `--chrome` reporting 0 overlapping elements.
- [x] 4.2 Show the environments editor as a main-area page instead of a dialog: Save, Cancel and Delete in the page header, and a request, tab or settings page closes it. Verify with the test `environments_and_settings_pages_replace_each_other` and the `environments` scene snapped with `--chrome` reporting 0 overlapping elements.

## 5. Integration

- [ ] 5.1 Run `cargo test`, `cargo clippy --all-targets` and `cargo build` on macOS, and confirm no new platform-specific code was added (layout only, so Windows and Linux behave the same). Launch the app on a real project, set a folder variable, send a request that uses it, and confirm the sent URL shows the folder value.

## Workflow follow-up

- Archive `add-mvp` before archiving this change: this change's `variables` and `request-auth` deltas modify requirements that `add-mvp` introduces.

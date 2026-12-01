# Tasks

## 1. Crate setup and data model

- [x] 1.1 Create the root crate `serenia` (edition 2024, no `[workspace]`): `src/lib.rs`, a placeholder `src/main.rs` and `.gitignore` (`target/`). Pin Rune: `rune` with feature `native-file-dialog` and `rune-kit`, both at git rev `a781228377ff30e0335d26a5ed57d6c16e78d3c0`, plus the eight `[patch.crates-io]` entries at that rev (copy from `spike/Cargo.toml`). Add the other dependencies:
  - reqwest (`blocking`, `rustls-tls`, `multipart`, no default features), serde, toml, serde_json
  - serde_yaml_ng, anyhow, dirs, mime_guess, shell-words, gethostname, humantime, base64
  - dev: tempfile, tiny_http

  Verify: `cargo build` succeeds.
- [x] 1.2 Implement `src/model.rs`, with serde tags as specified in design.md:
  - `KeyValue` (`enabled` default true)
  - `Auth` (tagged by `type`; Inherit default for requests, None for collections) and `ApiKeyIn`
  - `Body` (tagged by `type`), `FormField`, `FormValue`
  - `Request` (`Request::new(name)` = GET, Inherit)
  - `FolderMeta`, `CollectionMeta`, `EnvVar`, `Environment`
  - `to_toml` / `from_toml`

  Verify with unit tests: a full request round-trips unchanged, its multi-line body is written as `"""`, form-data and binary bodies round-trip, and a minimal file gets the defaults (Inherit, no body, no headers).

## 2. Collection storage (spec: collection-storage)

- [x] 2.1 Implement `slugify` and `unique_path` in `src/store.rs`. Verify with tests: `Users/Admin`→`users-admin`, `a:b*c?`→`a-b-c`, `CON`→`con-1`, `trailing.`→`trailing`, `🚀`→`item`; two "Get" requests get distinct files.
- [x] 2.2 Implement `load_project`, returning a tree of `Collection` and `Node::{Folder, Request, Broken}` plus environment names. It applies the order rules, skips `_*.toml`, `environments/`, unknown files and hidden dirs, and turns unparseable files into `Broken` nodes. Verify with tests: nested tree loads in stored order; unordered items append alphabetically; a file with conflict markers becomes `Broken` while its siblings load; `README.md` is ignored.
- [x] 2.3 Implement the item operations: `create_collection`, `create_folder`, `create_request`, `save_request`, `rename_node`, `delete_node`, `duplicate_request`. All writes are atomic (temp file + rename). Verify with tests: rename moves the file and keeps the order slot; deleting a folder removes everything under it; duplicate creates "<name> copy".
- [x] 2.4 Implement `init_project_files`, `ancestors_auth`, `load_environment` and `save_environment`.
  - `init_project_files` ensures `.gitignore` has `*.secret.toml` and `.gitattributes` has `*.toml text eol=lf`.
  - `ancestors_auth` lists auth nearest folder first, collection last.
  - Environments split secret values into `<env>.secret.toml`.

  Verify with tests: running init twice is idempotent; a secret value appears only in the secret file and loads back merged; ancestor auth comes back in nearest-first order.

## 3. Variables and auth (specs: variables, request-auth)

- [x] 3.1 Implement `src/vars.rs`: `build_vars` (environment overrides collection; disabled collection vars skipped), `substitute` (single pass), `unresolved` and `resolve_request` (every field listed in the variables spec). Verify with tests:
  - the environment value wins over the collection value
  - `{{a}}` whose value is `{{b}}` stays literal
  - `{{ a }}` resolves like `{{a}}`
  - `{{unknown}}`, `x {{ y` and `{{}}` come out unchanged
  - unresolved names are unique and in order
  - every request field is resolved
- [x] 3.2 Implement `src/auth.rs`: `effective_auth` (never returns Inherit) and `apply_auth`. Verify with tests: inherit walks up and all-inherit means None; Bearer header; Basic `u`/`p` → `Basic dTpw`; API key in a header and in the query; an existing Authorization header is not duplicated.

## 4. Sending requests (spec: http-execution)

- [x] 4.1 Implement `http::prepare`: substitute variables, apply effective auth, append enabled params, check enabled file paths and fail with exactly `File not found: <path>`. Also implement `resolve_file_path` and `store_file_path` (repo-relative with `/` inside the repo, absolute outside). Verify with tests: missing-file error text; relative vs absolute stored paths.
- [x] 4.2 Implement `http::send` (blocking reqwest, 30 s timeout, multipart and binary bodies streamed from disk, content type from the field, the user's header or `mime_guess`) and `Response`. Verify with integration tests in `tests/http.rs` against a `tiny_http` echo server:
  - raw JSON with variables and Bearer
  - urlencoded `a=1&b=two+words`
  - multipart with a file part `filename="a.txt"` and a text part
  - binary `.png` with content type `image/png`
  - enabled/disabled params produce `?x=1&y=2`
- [x] 4.3 Implement `display_body` and `human_size`. Verify with tests: `{"a":1}` is pretty-printed on three lines; `[0xff,0xfe,0x00]` → `Binary response, 3 bytes`; 3 MB of text ends with `… truncated (3145728 bytes total)`; 3174 bytes → `3.1 KB`.

## 5. Secret protection (spec: secret-protection)

- [x] 5.1 Implement `secrets::is_literal`, the secret field detection (auth fields and the Authorization/Cookie/X-API-Key headers) and `scan_files` over a list of changed paths. Verify with tests:
  - `sk_1` counts as literal; `{{token}}`, `Bearer {{t}}` and blank values do not
  - a changed request with Bearer `abc`, a header `X-API-Key: k` and a folder with a Basic password yields hits `auth.token`, `header X-API-Key` and `auth.password`
  - files not in the list are not scanned
- [x] 5.2 Implement `extract_from_request` and `extract_from_auth` with the spec's variable names and numeric suffixes. Verify with tests: Bearer `abc` with `token` already taken becomes `{{token2}}` and the environment gets secret `token2`=`abc`.

## 6. Importers (specs: import/curl, import/postman, import/openapi)

- [x] 6.1 Implement `import/curl.rs` `parse`. Verify with tests:
  - GET with headers and `\` continuations plus `--compressed`
  - `-d` JSON with a Content-Type header → POST, raw `application/json`
  - `-d a=1 -d b=2` → urlencoded fields; the same with `-G` → GET with params and no body
  - `Authorization: Bearer abc` header → Bearer auth, header removed; `-u u:p` → Basic
  - `-F avatar=@./a.png -F caption=hi` → form-data; `--data-binary @f.bin` → binary POST
  - `wget x` → "Not a curl command"; `^"` → message mentioning bash
- [x] 6.2 Implement `import/mod.rs`: `ImportedCollection`/`ImportedItem`/`ImportResult`, `detect`, `finish` (secret extraction over collection, folders and requests, with summary lines) and `write_collection` (through store functions, preserving order). Verify with tests: `detect` recognizes each fixture, a curl string, and `hello` as Unknown; a written collection loads back with the same names and order; `finish` moves a literal API key to `{{apiKey}}`.
- [x] 6.3 Implement `import/postman.rs` (`import_collection`, `import_environment`) with fixtures `tests/fixtures/postman_v21.json` and `postman_env.json`. Verify with tests in `tests/import.rs`:
  - nested folders and order are kept
  - collection variable `baseUrl` and collection Bearer auth are kept
  - raw, urlencoded and form-data file bodies are kept
  - summary contains `Dropped pre-request script in "Create charge"`
  - an environment `secret` variable comes in marked secret
- [x] 6.4 Implement `import/openapi.rs` `import` (JSON or YAML) with fixtures `tests/fixtures/openapi_petstore.yaml` and `openapi_min.json`. Verify with tests:
  - folders `pets` and `store`, untagged operation at the root
  - URL `{{baseUrl}}/pets/{{petId}}`, named from the summary
  - disabled query param `limit` with its example value
  - JSON body from the example; no body when there is only a schema
  - collection auth Bearer `{{token}}`, `baseUrl` from the first server
  - a spec with no servers gives the summary `No servers in spec; set {{baseUrl}}`

## 7. Git and Sync (spec: git-sync)

- [x] 7.1 Implement `src/git.rs`:
  - `git` (sets `GIT_TERMINAL_PROMPT=0`; stderr verbatim; "git is not installed or not on PATH")
  - `init` (+ `init_project_files`), `clone`, `status`, `changed_files` (porcelain, untracked files listed individually)
  - `sync` returning `Synced{committed, pushed}` or `Conflict{files}`
  - `sync_message` → `Sync <hostname> <UTC RFC 3339>`

  Verify with integration tests in `tests/git.rs`, using temporary bare repositories:
  - commit and push
  - pull a teammate's change with no local commit
  - conflict keeps the local commit and leaves no rebase in progress
  - with no remote, Sync only commits
  - first push sets the upstream
  - an unreachable remote errors within 10 s and keeps the commit
  - nested untracked files are listed

## 8. App state and tabs (specs: projects, request-tabs)

- [x] 8.1 Implement `src/appstate.rs`:
  - `ProjectEntry`, `AppState`, `state_path` (config dir `serenia/projects.toml`)
  - `load` (a corrupt file is backed up to `.bak`, then defaults are used), `save` (atomic)
  - `add` (deduplicated by path), `remove`, `recent(query)` (most recently opened first, case-insensitive name or path filter)
  - `ago`

  Verify with tests: sort and filter; duplicate path ignored; corrupt file backed up; `ago` outputs `just now`, `5 min ago`, `2 h ago`, `3 d ago`.
- [x] 8.2 Implement `src/tabs.rs`: `OpenTab` (`is_dirty`), `reconcile` (clean tabs refresh; unsaved tabs keep their edits; a missing file sets `deleted_on_disk`), `retarget` and `close_deleted`. Verify with tests covering each reconcile case and closing tabs under a deleted folder.

## 9. Projects screen (spec: projects)

- [x] 9.1 Build the UI shell: `src/ui/mod.rs` (`App`, `view`, `kit` with `Kit::neutral`, `app_spec` with `setup`/`poll` for `Latest` work and `on_key` for shortcuts) and `src/main.rs` running it. Verify: `cargo run` opens a window.
- [x] 9.2 Build `src/ui/projects.rs` matching the approved spike table:
  - header with project count and a search box
  - Open existing, New and Clone buttons
  - Name / Location / Status / Last synced columns, scrollable
  - row menu with Remove from list
  - background status per row ("…" until it is known)

  Verify with `rune::Runtime` tests: typing "pay" leaves only the payments row; clicking a row opens the workspace and updates last opened. Also render `--snap target/projects.png --scene projects`.
- [x] 9.3 Build the Clone dialog (URL + folder picker, spinner, git error verbatim), New (folder picker → `git::init`) and Open existing (rejects a non-repository folder with "Not a git repository"). Verify with Runtime tests for the non-repository error and a successful clone from a temporary bare repo.

## 10. Workspace, tree and tabs (specs: collection-storage, request-tabs, variables)

- [x] 10.1 Build the workspace in `src/ui/workspace.rs`:
  - `SplitView` with a toolbar (project name, environment `Select` remembered per project, Import, Sync, Projects)
  - sidebar `Tree` with method tags, and `Broken` rows showing a warning icon and the error tooltip
  - tree context menu: new collection/folder/request, rename, duplicate, delete with confirmation
  - reload the project and update tabs after each change

  Verify with Runtime tests: rename updates the open tab; deleting a folder closes its tabs.
- [x] 10.2 Build the tab strip:
  - open or focus a tab from the tree
  - `+` and primary+T for an untitled tab; primary+S to save (save-as dialog for untitled tabs)
  - unsaved marker (`TabItemStatus::Attention`)
  - close with Save / Discard / Cancel; Ctrl+Tab and Ctrl+Shift+Tab cycle tabs
  - open tabs saved to and restored from app state

  Verify with Runtime tests: opening the same request twice gives one tab; an edit marks the tab dirty and primary+S writes the file; Discard closes the tab and leaves the file unchanged; saving an untitled tab creates `ping.toml`; restoring after reopening the project.
- [x] 10.3 Build the request editor in `src/ui/editor.rs`:
  - method `Select`, mono URL `TextInput`, Send button, and the list of unresolved variables under the URL
  - Params and Headers key/value rows with checkboxes and an auto-added empty row
  - Auth type `Select` and fields, with "Using <type> from <ancestor>" for Inherit
  - Body type choice: raw (content type + mono `TextArea`), urlencoded, form-data rows (Text/File, Choose file… via `Tx::pick_file` → `store_file_path`, missing-file warning) and binary

  Verify with Runtime tests for the unresolved list and the missing-file warning. Snap the `workspace`, `auth` and `upload` scenes and compare their layout with the spike screenshots.

- [x] 10.4 Add creation controls and onboarding: "+ Request / + Folder / + Collection" sidebar buttons and primary+T open a name dialog showing the target location; an empty project shows a getting-started panel and its first request creates "My Collection"; the tree is built from the store (empty collections and folders listed, stored order kept); primary+S saves the active tab; the window buttons sit in the title band (`Chrome` traffic lights at 16,17 and `SplitView::titlebar_inset`). Verified by `ui::workspace` tests (first request makes "My Collection" and opens a tab; target folder; empty containers listed; blank name rejected) and headless `onboarding` / `create-request` snaps with `--chrome` reporting 0 overlapping elements.

## 11. Send, import and Sync in the UI (specs: http-execution, import/*, git-sync, secret-protection)

- [x] 11.1 Build Send and the response panel (`src/ui/response.rs`):
  - `prepare` errors shown in place with nothing sent
  - per-tab `Latest` send; Send becomes Cancel while pending (mark the socket behaviour with a `shortcut:` comment)
  - status colours, time, size, Body/Headers views with a scrollable read-only body

  Verify with Runtime tests against a `tiny_http` server: 200 is shown with its body; a missing file sends 0 requests and shows `File not found: …`; a cancelled request never shows its response.
- [x] 11.2 Build curl paste in the URL bar (`on_input_paste` + `detect` → `parse` → secret extraction into the selected environment or a new `default` one) and the Import dialog (pick a file or paste text → detect → importer → `finish` → `write_collection` or `save_environment` → reload → show the summary). Verify with Runtime tests: pasting a Bearer curl sets auth `{{token}}` and creates the env secret; importing the Postman fixture adds its collection to the tree and shows the summary.
- [x] 11.3 Build the Sync flow:
  1. Warn when tabs are unsaved.
  2. Scan changed files for secrets and show the warning dialog (spike layout).
  3. Run Sync in the background with a progress state.
  4. Show conflicts (files + "resolve in your git tool") or git's error verbatim.
  5. On success: update last synced, reload the project, reconcile tabs.

  Verify with Runtime tests on temporary repos: a literal secret warns and Cancel makes no commit; a teammate's change to an open clean tab shows after Sync; a conflict shows the file list. Snap the `sync-warning` scene.

## 12. Release readiness

- [x] 12.1 Add `.github/workflows/ci.yml`: a macOS, Windows and Linux matrix on stable Rust, with Linux system packages per Rune's README, git identity configured, and `cargo build --locked` + `cargo test --locked`. Verify: the workflow file is valid YAML and the same commands pass locally.
- [x] 12.2 Write `README.md` covering how to run, where data lives (repo layout, local-only `*.secret.toml`, app state path) and how to bump Rune (same rev everywhere). Delete `spike/`. Verify: `cargo test` is green, `cargo clippy -- -D warnings` is clean, and `cargo run` opens the app on the projects screen.

## Workflow follow-up

- Archive the change with `/opsx:archive` once the user has tried the app and is happy, so the capability specs move into `openspec/specs/`.

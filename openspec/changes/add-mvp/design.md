# Design

## Context

- Greenfield: the repo has no app code yet.
- `spike/` is a throwaway Rune prototype. Its screenshots (project table, workspace, upload, auth, sync warning) are the approved look. It proved Rune at rev `a781228377ff30e0335d26a5ed57d6c16e78d3c0` builds and renders headlessly on macOS with:
  - `SplitView`, `Tree` / `FileTree`, `TabStrip`
  - `TextInput`, `TextArea`, `Select`, `SegmentedControl`, `Dialog`
- Rune is pre-release and requires the app to patch eight core crates (winit, sctk-adwaita, parley_engine, wgpu-hal, naga, accesskit_windows, accesskit_macos, accesskit_atspi_common) at the same rev.
- See proposal.md for why; the requirements live in the specs under `specs/`.

## Goals / Non-Goals

**Goals:**
- Keep every behavior in the specs testable without a window. Logic lives in plain Rust modules; the UI only calls them.
- A Rune breakage or replacement should only require rewriting `src/ui/`.
- Same behavior on macOS, Windows and Linux.

**Non-Goals:**
- Plugin or scripting architecture (later; the embeddable Rune scripting language is a candidate).
- Async runtime. Blocking calls on Rune's background worker pool are enough for one user.
- Generic sync engines or libgit2.

## Decisions

### Crate layout
One binary crate with a `lib.rs`, so tests and the UI share modules:

| Module | Role |
|---|---|
| `model` | data types |
| `store` | repository files |
| `vars` | variable resolution |
| `auth` | auth |
| `http` | prepare + send + display |
| `secrets` | secret scan and extraction |
| `git` | git CLI |
| `appstate` | project list file |
| `tabs` | tab bookkeeping, pure |
| `import/{curl,postman,openapi}` | importers |
| `ui/*` | Rune screens |

*Alternative:* a workspace with a core crate and a UI crate. Rejected for now: one crate with the "no Rune outside `ui/`" rule gives the same isolation with less setup, and we can split later without behavior changes.

### Storage: TOML, one file per request, folder = directory
TOML gives readable multi-line bodies and a well-maintained serde crate. Per-item files keep diffs and merge conflicts local.
- Display names live in the files; on-disk names are slugs made Windows-safe (reserved names, illegal characters, trailing dots).
- Sibling order is an `order` list of slugs in the parent's metadata, tolerant of missing or extra entries. Teammates' new files then simply append.
- Writes go to a temp file and are renamed into place.

*Alternatives:* one JSON file per collection (unreadable diffs, constant conflicts); YAML (more parsing edge cases); SQLite (not diffable).

### Variables: single-pass scanner
A hand-written left-to-right scan replaces `{{ name }}`. It never recurses, leaves anything it can't match untouched, and needs no regex dependency. Resolution builds one map: collection vars, overlaid by the environment file, overlaid by the environment secret file (the loader merges the secret file into the environment).

### HTTP: blocking reqwest on Rune's `Latest`
`http::prepare` runs on the UI thread, so validation errors like a missing file show immediately and nothing is sent. `http::send` (blocking reqwest, rustls, 30 s timeout, files streamed from disk) runs through a per-tab `rune::Latest`, which gives background execution, latest-wins and cancel.

Cancel drops the answer; the socket may finish in the background. That's acceptable for the MVP and marked as a shortcut in code.

*Alternative:* tokio + async reqwest. Rejected: more moving parts for no user-visible gain here.

### Response display limits
Bodies are kept as bytes. `display_body` pretty-prints JSON, shows UTF-8 text, summarizes non-UTF-8 as binary, and truncates text over 2 MB so large downloads never freeze the text view.

### Git via the CLI
Every call runs `git` with `GIT_TERMINAL_PROMPT=0` and returns stderr verbatim on failure. This reuses the user's SSH keys and credential helpers on all three OSes, and git's own error messages are the most useful ones to show.

Sync is `add -A` → commit if staged → `pull --rebase` if upstream → `push` (`-u origin <branch>` when there is no upstream). On a rebase failure it collects `diff --name-only --diff-filter=U`, runs `rebase --abort`, and returns the conflicting files.

*Alternative:* the `git2`/libgit2 crate. Rejected: it needs its own credential handling, and SSH agent/helper support across OSes is fragile.

### Secret handling
One function decides "literal secret" (non-empty, no `{{`) over a fixed set of fields. The Sync scan runs only on files from `git status --porcelain -uall`, so it is cheap and only warns about what is about to be committed. Import extraction runs once in `import::finish` for all importers, plus on curl paste. Environment files are split on save: `<env>.toml` holds names and the secret flag, and `<env>.secret.toml` (git-ignored) holds secret values.

### Importers produce an in-memory collection
Each importer returns an `ImportedCollection` tree plus summary lines. `finish` applies secret extraction, and `write_collection` writes it through the normal store functions, so imported items follow the same slug, order and atomic-write rules. Postman and OpenAPI are read as `serde_json::Value` (YAML converted to `Value`), not full schema types: tolerant of extra fields and much less code.

### UI structure
Rune's model is `view(&State) -> El` plus handlers that mutate state.
- `App` holds the screen (Projects or Workspace) and the shared kit.
- `Workspace` holds the loaded `Project`, the tree model, the `Vec<OpenTab>`, the active tab id and the selected environment.
- Background work (clone, status, sync, send) goes through `Latest` values woken via `AppSpec::setup` and drained in `AppSpec::poll`.
- Global shortcuts use `AppSpec::on_key`, with the primary modifier (⌘ on macOS, Ctrl elsewhere).
- File pickers use Rune's `native-file-dialog` feature (`Tx::pick_file`).
- Theme is `rune_kit::Kit::neutral` (light/dark follows the system), as in the approved prototype.

### Testing approach
- Logic: unit and integration tests per module. A local `tiny_http` echo server covers HTTP, and temporary bare git repos cover Sync.
- UI: `rune::Runtime` tests drive real clicks and keys, and headless `--snap` renders are compared by eye with the approved prototype screenshots.
- CI runs build and test on macOS, Windows and Linux.

## Risks / Trade-offs

- [Rune API churn between revs] → Pin one rev, isolate Rune in `src/ui/`, and bump only deliberately, running the UI tests and snaps.
- [Rune lacks a needed widget, e.g. inline variable highlighting in a text input] → Simplify the feature first (list unresolved variables under the URL bar) rather than build custom text widgets.
- [Rune's patched crates fail to build on Windows or Linux] → CI matrix from the first UI task; the Windows GNU toolchain caveat is documented in Rune's README.
- [Cancel doesn't abort the socket] → The answer is discarded so the UI is correct; marked `shortcut:` in code to revisit if users need hard aborts.
- [Users commit secrets anyway (Commit anyway, hand edits)] → Out of the app's control. The warning, the git-ignored secret files and import extraction cover the common paths.
- [Conflicts leave the repo needing manual work] → Sync always aborts the rebase and keeps the local commit, so no work is lost; the user resolves conflicts in their own git tool (MVP non-goal to do it in-app).
- [Large repos make full reload after Sync slow] → Acceptable for personal-scale projects; reload is a plain directory walk of small TOML files.

## Migration Plan

None: first release. `spike/` is deleted once the real UI matches it.

## Open Questions

- Final app name and icon.

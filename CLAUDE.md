# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

## Commands

- Build: `cargo build`
- Run the app: `cargo run` (opens a native Rune window, needs a display)
- Full test run: `cargo test --no-fail-fast` (plain `cargo test` stops at the first failing test binary)
- Unit tests only: `cargo test --lib`
- One integration binary: `cargo test --test http` (also `git`, `import`)
- One test by name substring: `cargo test auth_picker` or `cargo test --test import <name>`
- Throwaway UI spike: `spike/` is a separate crate with its own `Cargo.toml` and lockfile, not part of the root build.
- Shell PATH: in non-login shells `cargo` may be missing. Run `export PATH="$HOME/.cargo/bin:$PATH"` first.
- Lint: `cargo clippy --all-targets` (not run yet in this repo; treat its output as unverified).

## Architecture

**Two layers, one rule.** The core is plain Rust with unit tests and no UI dependencies: `model`, `store`, `vars`, `auth`, `http`, `git`, `import`, `secrets`, `appstate`, `tabs`. Only `src/ui/` and `src/main.rs` may import `rune` or `rune_kit`. `src/lib.rs` exposes the core and `ui`; `main.rs` just calls `ui::run()`. Keep new logic out of the UI layer. The UI should call plain functions, and their rules should be tested directly.

**Projects are git repos on disk.** A project is a directory that is also a git repo. Its contents are TOML: `_collection.toml`, `_folder.toml`, one file per request, and `environments/<env>.toml`. Secret values go in `environments/<env>.secret.toml`, which the project's `.gitignore` excludes. `store` reads and writes this layout. The field names in `model.rs` are the file format, so renaming a serde field breaks existing projects.

**Request pipeline.** A send goes through these steps:
1. `vars::build_vars` builds the variable map. Precedence is nearest folder, then outer folders, then environment, then collection.
2. `{{name}}` placeholders are substituted in one pass, and any leftovers are reported.
3. `auth::effective_auth` resolves inheritance (folder, then collection). `apply_auth` adds the auth to the request.
4. `http::prepare` builds the outgoing request, and `http::send` sends it.

**Persistence outside the repo.** `appstate` keeps the project list, per-project environment, open tabs and last sync time in `dirs::config_dir()/serenia/projects.toml`. A corrupt file is renamed to `.bak` and defaults are used.

**Sync and secrets.** `git` shells out to the installed `git` CLI with `GIT_TERMINAL_PROMPT=0`. Sync is a manual button. It returns `SyncOutcome::Synced` or `Conflict`, and conflicts are not resolved in the app. Before a commit, `secrets` flags literal values in sensitive headers (`authorization`, `cookie`, `x-api-key`) and in auth fields, meaning non-empty values without `{{`. On import, `import::finish` moves those values into environment secrets.

**Import.** `import::detect` chooses a parser for Postman, curl or OpenAPI. The parser produces an in-memory collection, `finish` handles the secrets, and `store::write_collection` writes it out.

**UI state.** `ui/mod.rs` owns `App`, which has a `Screen` enum (`Projects` or `Workspace`). `ui/workspace.rs` holds the open tabs. Tab rules (dirty tracking, reconcile after reload) are pure data in `tabs.rs`. Slow work (clone, status checks) runs in the background through `rune::Latest` and a `Waker`, so the UI never blocks on it.

**Pinned dependencies.** Rune is pinned to one git rev in `Cargo.toml`. The same rev appears in every `[patch.crates-io]` entry. Bump them all together and only on purpose.

**Cross-platform.** The app targets macOS, Windows and Linux. Shortcuts use ⌘ on macOS and Ctrl elsewhere. Paths come from the `dirs` crate. New projects get a `.gitattributes` with `*.toml text eol=lf`.

**Specs and design.** Dated design docs and plans are in `docs/superpowers/`. Change proposals are in `openspec/changes/`, and `openspec/config.yaml` sets the context for them. Designs and tasks must cover all three platforms.

## graphify

This project has a knowledge graph at graphify-out/ with god nodes, community structure, and cross-file relationships.

Rules:
- When graphify-out/graph.json exists, run `graphify query "<question>"` before your first grep, search or source-file read for a codebase question, and put this rule in every subagent prompt that explores code. Read raw files only for lines the graph or an earlier read already located. Use `graphify path "<A>" "<B>"` for relationships and `graphify explain "<concept>"` for focused concepts. When the answer is under a Markdown heading, `graphify section "<heading>"` prints that section's text, so the .md need not be opened. These return a scoped subgraph, usually much smaller than GRAPH_REPORT.md or raw grep output.
- If graphify-out/wiki/index.md exists, use it for broad navigation instead of raw source browsing.
- Read graphify-out/GRAPH_REPORT.md only for broad architecture review or when query/path/explain do not surface enough context.
- After modifying code, run `graphify update .` to keep the graph current (AST-only, no API cost).
- A committed graphify-out/graph.json is rewritten whole on every build, so a large diff to it in a pull request is expected. Do not flag it as churn or suggest skipping the graph rebuild or its hooks.

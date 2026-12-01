# AGENTS.md

Guidance for coding agents working in this repository. CLAUDE.md has the full architecture notes.

## Commands

- Build: `cargo build`
- Run: `cargo run` (native Rune window, needs a display)
- Test: `cargo test --no-fail-fast` (plain `cargo test` stops at the first failing binary)
- One test: `cargo test <name_substring>`
- If `cargo` is not found: `export PATH="$HOME/.cargo/bin:$PATH"`

## Rules

- Only `src/ui/` and `src/main.rs` may import `rune` or `rune_kit`. All other logic is plain Rust with unit tests.
- The Rune git rev in `Cargo.toml` must match every `[patch.crates-io]` entry. Bump them together and only on purpose.
- Git is used only through the installed `git` CLI with `GIT_TERMINAL_PROMPT=0`.
- Secret values never go into project files that get committed. Use environment `*.secret.toml` files.
- Designs and tasks must cover macOS, Windows and Linux.
- `spike/` is throwaway. Don't build product code on it.

## graphify

This project has a knowledge graph at graphify-out/ with god nodes, community structure, and cross-file relationships.

When the user types `/graphify`, use the installed graphify skill or instructions before doing anything else.

Rules:
- When graphify-out/graph.json exists, run `graphify query "<question>"` before your first grep, search or source-file read for a codebase question, and put this rule in every subagent prompt that explores code. Read raw files only for lines the graph or an earlier read already located. Use `graphify path "<A>" "<B>"` for relationships and `graphify explain "<concept>"` for focused concepts. When the answer is under a Markdown heading, `graphify section "<heading>"` prints that section's text, so the .md need not be opened. These return a scoped subgraph, usually much smaller than GRAPH_REPORT.md or raw grep output.
- Dirty graphify-out/ files are expected after hooks or incremental updates; dirty graph files are not a reason to skip graphify. Only skip graphify if the task is about stale or incorrect graph output, or the user explicitly says not to use it.
- If graphify-out/wiki/index.md exists, use it for broad navigation instead of raw source browsing.
- Read graphify-out/GRAPH_REPORT.md only for broad architecture review or when query/path/explain do not surface enough context.
- After modifying code, run `graphify update .` to keep the graph current (AST-only, no API cost).
- A committed graphify-out/graph.json is rewritten whole on every build, so a large diff to it in a pull request is expected. Do not flag it as churn or suggest skipping the graph rebuild or its hooks.

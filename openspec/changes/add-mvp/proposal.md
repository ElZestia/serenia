# Proposal

## Why

The user wants a personal API client that is a pure native Rust desktop app (no Tauri, no webview) and runs on macOS, Windows and Linux. Projects should sync through git, so the same collections are on every machine without an account or server. Nothing exists yet. A throwaway Rune prototype (`spike/`) proved that Rune builds and renders the approved screens on macOS.

## What Changes

- New desktop app (`Serenia`) built with the Rune UI toolkit.
- First screen: a searchable, scrollable list of projects. Each project is one git repo dedicated to the app, added by Clone, New or Open existing.
- Inside a project: collections with unlimited nested folders, shown as a sidebar tree.
- Requests open in tabs, are edited with Params / Auth / Headers / Body sections, and are sent; the response shows status, time, size, body and headers.
- Request bodies: raw, x-www-form-urlencoded, multipart form-data with file fields, and binary file.
- Auth helpers: Inherit, None, Bearer, Basic, API key, with inheritance from folder and collection.
- `{{variable}}` placeholders, filled from collection variables and a selectable environment. Secret values are kept in git-ignored files.
- A Sync button per project: commit, pull with rebase, push. It warns about literal secrets before committing and stops cleanly on conflicts.
- Import from Postman (collection and environment), pasted curl commands and OpenAPI 3.x specs. Literal secrets found during import are moved into secret environment variables.
- Out of scope for the MVP:
  - scripts, collection runner, history, cookie jar
  - WebSocket, gRPC, GraphQL
  - branches, in-app conflict resolution
  - OAuth 2, export, mock servers

## Capabilities

### New Capabilities
- `projects`: the project list and adding or removing projects (Clone, New, Open existing), with per-project sync status.
- `collection-storage`: how collections, folders and requests live on disk (TOML, folder = directory, ordering, safe file names), and creating, renaming, duplicating and deleting them.
- `request-tabs`: open-request tabs, unsaved changes, saving, and restoring tabs.
- `variables`: environments, collection variables, `{{name}}` resolution and secret variable storage.
- `request-auth`: auth types, inheritance and how auth is applied to a request.
- `http-execution`: building and sending requests (all body types, file upload paths), cancel/timeout, and response display.
- `git-sync`: the Sync operation, its outcomes, and how the workspace refreshes afterwards.
- `secret-protection`: detecting literal secrets before Sync and moving them into secret variables during import.
- `import/curl`: turning a pasted curl command into a request.
- `import/postman`: importing Postman v2.0/v2.1 collections and Postman environments.
- `import/openapi`: importing OpenAPI 3.0/3.1 specs (JSON or YAML) as a collection.

### Modified Capabilities
(none — first change in this project)

## Impact

- New Rust crate at the repo root. Dependencies:
  - Rune and rune-kit, pinned to one git rev, plus the `[patch.crates-io]` block Rune requires
  - reqwest (blocking, rustls, multipart), serde, toml, serde_json, a maintained serde YAML crate
  - anyhow, dirs, mime_guess, shell-words, gethostname, humantime, base64
- Requires the user's installed `git` on all three OSes.
- Writes an app state file under the OS config directory.
- Adds a CI build-and-test matrix (macOS, Windows, Linux).
- Replaces `spike/`, which is deleted at the end.

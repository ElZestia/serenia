<img src="assets/logo/serenia-icon.svg" alt="" width="96" height="96">

# Serenia

I'm fed up with bloated, paywalled API clients, so I made this one. It's a small desktop app for sending HTTP requests, with no account, no cloud and no paywall.

This project is **experimental**. Feel free to use it.

## Is it AI generated?

Yes. If the code is bad, I don't care. For now this is experimental software for my own personal use, and my Rust knowledge isn't that good. Expect rough edges and bugs. Issues and PRs are welcome, but I make no promises.

## What it does

- Send HTTP requests and read the responses
- Organize requests in collections and folders
- Environments and `{{variables}}`, with colored placeholders (green if defined, red if not)
- Auth on a collection, folder or request
- Import from Postman, curl and OpenAPI
- Sync with git (commit, pull, push) so you can share projects with your team
- A warning before you commit a literal secret, and secret values stay out of git
- Tabs, keyboard shortcuts, and macOS, Windows and Linux support

Your projects are plain folders of readable TOML files in a git repo. No lock-in, and you can edit them by hand.

## Build it

You need Rust (stable, 1.85 or newer), `git` on your PATH, and a display to run it.

```bash
git clone https://github.com/ElZestia/serenia.git
cd serenia
cargo run              # debug build, opens the app
cargo build --release  # optimized binary in target/release/
cargo test --no-fail-fast
```

On Linux, install the windowing and dialog libraries first (Debian/Ubuntu names):

```bash
sudo apt-get install -y libxkbcommon-dev libxkbcommon-x11-dev libwayland-dev libx11-dev libxcursor-dev libxi-dev libxrandr-dev libgtk-3-dev libdbus-1-dev libfontconfig1-dev
```

### Installers

Installers (.dmg, .exe/.msi, .deb, .AppImage) are built with [cargo-packager](https://github.com/crabnebula-dev/cargo-packager) on the platform they target. The output goes to `dist/`.

```bash
cargo install cargo-packager --locked
cargo packager --release
```

Or let GitHub Actions build all three: run the "Release build" workflow from the Actions tab, or push a `v*` tag.

## Shortcuts

| Action | macOS | Windows, Linux |
|---|---|---|
| New request | ⌘T | Ctrl+T |
| Save request | ⌘S | Ctrl+S |
| Close tab | ⌘W | Ctrl+W |
| Send request | ⌘Enter | Ctrl+Enter |
| Next / previous tab | Ctrl+Tab / Ctrl+Shift+Tab | Ctrl+Tab / Ctrl+Shift+Tab |

## Good to know

- Git sync is manual, and the app doesn't resolve merge conflicts. It lists them and you fix them in your git tool.
- Secret values live in `environments/<name>.secret.toml`, which the project's `.gitignore` excludes.
- No stability promises. Formats and features may change.

## License

Serenia is free software under the [GNU Affero General Public License v3.0](LICENSE) (AGPL-3.0-only).

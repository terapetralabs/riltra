# Riltra desktop viewer (P0 foundation, Windows only)

A read-only window over the bundled `riltra mcp`: data folder → repository → index status →
Overview list. Nothing here is released. See the open licence decision in
`docs/licensing.md`.

## Layout

| Path | What it is |
|---|---|
| `src-tauri/src/session.rs` | the one owner of what the window shows: queue, cancel, timeout, selection |
| `src-tauri/src/sidecar.rs` | the core process: job object, own temp folder, tool allowlist |
| `src-tauri/src/folder.rs` | which Riltra data folder is used |
| `src-tauri/src/verdict.rs` | index states, including the schema mismatch shapes |
| `src-tauri/src/temp.rs` | removal of temp folders left by a killed instance |
| `src/` | Svelte page; renders snapshots, holds no results |
| `testkit/gitshim` | a slow `git` for tests, never bundled |
| `e2e/installed.ps1` | install, drive, check that nothing changed, uninstall |

## Build and test

Needs Node, a stable Rust toolchain, `tauri-cli` 2, and the released Riltra v0.4.2
Windows binary.

```
npm ci
node prepare-core.mjs <path to riltra.exe>
npm run check
npm run build
node notices.mjs
node --test notices.test.mjs
cargo test --manifest-path src-tauri/Cargo.toml
cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings
python -B e2e/test_scan_paths.py
node build-release.mjs
```

`build-release.mjs` runs `cargo tauri build` with local paths remapped. A plain
`cargo tauri build` is fine for local work, but its installer carries them and is not
for sharing.

`npm run build` and `node notices.mjs` come before the Rust commands: the build embeds
`dist/` and the notice files. On a machine that never built an NSIS installer,
`notices.mjs` reports the NSIS licences as open until the first build.

Before an installer is shared (see `docs/licensing.md`), run the installed package test
below, then the gate on the executable it copied out of the installed package:

```
node notices.mjs --release <Work folder>/installed-riltra-desktop.exe
```

Installed package test, as a normal user in PowerShell 7 with Python 3 on PATH (it also
scans the installer, its payload and the installed files for local paths):

```
cargo build --release --manifest-path testkit/gitshim/Cargo.toml
pwsh -File e2e/installed.ps1 -Installer <setup.exe> -Work <new folder> -Shim testkit/gitshim/target/release/git.exe
```

## Known limits

- Only Overview exists. Changes, Code, Knowledge, search and Back/Forward are not built.
- Process lifetime is designed for Windows only.
- The silent uninstaller keeps the app data folder and a registry key under `HKCU\Software`.
- Layout at 1024 × 720, 200 % text zoom and keyboard-only use have not been checked.

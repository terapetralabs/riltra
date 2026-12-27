# Riltra Desktop (Windows x64)

A window over the bundled `riltra mcp`: data folder → repository → index status →
Overview as a graph or a list of the code areas, and Code: search a definition by name or
words → choose among candidates when the backend says ambiguous → source and evidence →
relationships and impact; and Project records: search notes by text or evidence path → read
one, its evidence, relations and code binding; and Notes: browse the vault's Markdown notes by
zone and project → read one as plain text, with its details, links, backlinks and history →
write it.
Desktop previews are versioned separately from Riltra Core and bundle a pinned core release.
See [desktop licensing and notices](../docs/licensing.md#desktop-viewer) for the package
requirements.

## What the app writes

Only vault notes, and only through the core (`riltra mcp --vault-ui`). The code, the index and
the Project records are only read.

- `Create vault…` sets up the first vault in a folder you pick. It is shown when the core
  reports no vault, and the core refuses it when a vault is already set up, even if that
  folder is gone.
- `New note` creates a note in `Scratch`, `Workspace` or `Wiki`.
- `Edit`, then `Save` or `Ctrl+S`, rewrites a note as its plain text. If the file changed since
  it was read, the save is refused, your text stays in the editor, and `Load current version`
  reads the file again. A CRLF note stays CRLF. The core turns an `origin: agent` line into
  `origin: human`.
- `Move to …` moves a note to another zone after you confirm. Moving a note up is your
  decision: the app never does it by itself. The core's requirements apply, and its refusal is
  shown as sent.
- The History tab shows what the core recorded for a note. It keeps no old text.

The app cannot delete or rename a note, create a subfolder, or save by itself. A note the core
marks `truncated` cannot be edited. Unsaved text is asked about before you leave its page or
close the window.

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
| `e2e/installed.ps1` | install, drive, check that nothing it only read changed, uninstall; an app data folder that is already there is set aside and put back |
| `e2e/installed.ps1` §7–10 | default folder without `APPDATA`; cancel during a hung start (the installed sidecar is swapped for the slow shim and put back); the copied command run in PowerShell; Cancel, window close and forced kill while Git runs |
| `e2e/changes.ps1` | graph proof, Changes by keyboard, cancel/close/kill with an index copy, oversize answer, sockets of the app |
| `e2e/vault.ps1` | the Notes view by keyboard: no vault, zones, projects, pages, a hostile note and its warning, links, backlinks, search, nothing written by reading; then, on a second vault, create, save, a refused save, unsaved text, moves and history |
| `e2e/ui.ps1` | the Code flow, Overview and tabs by keyboard, at 1280×800, 1024×720 and 200% zoom |
| `e2e/knowledge.ps1` | the Project records view by keyboard at the same sizes, and hostile note text |

## Build and test

Needs Node, a stable Rust toolchain, `tauri-cli` 2, and the released Riltra v0.7.0
Windows binary.

```
npm ci
node prepare-core.mjs <path to riltra.exe>
npm run check
npm run build
node notices.mjs
node --test notices.test.mjs notes.test.mjs coverage.test.mjs tree.test.mjs nav.test.mjs edit.test.mjs graph.test.mjs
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
below, then the gate on the executable it copied out of the installed package, with the
same `CARGO_TARGET_DIR` as the build (the gate reads the build output there):

```
node notices.mjs --release <Work folder>/installed-riltra-desktop.exe
```

Installed package test, as a normal user in PowerShell 7 with Python 3 on PATH (it also
scans the installer, its payload and the installed files for local paths):

```
cargo build --release --manifest-path testkit/gitshim/Cargo.toml
pwsh -File e2e/installed.ps1 -Installer <setup.exe> -Work <new folder> -Shim testkit/gitshim/target/release/git.exe
```

It sends a real mouse click and zoom keys to the app window, so leave the desktop alone
while it runs.

It refuses to start while the app is installed. An app data folder that is already there
(`%LOCALAPPDATA%\dev.riltra.desktop.p0`) is renamed to the same name with `.before-e2e` added,
and renamed back at the end. If the run is killed, rename it back by hand; the next run
refuses until you do.

## Overview graph

Overview opens on `Graph`; `List` shows the same report as rows, and the choice is kept until
the project changes.

`Graph` draws the areas of the report as dots and its relations as lines: proven relations
solid, name-match candidates dashed and only when asked for under `Filter`. It fills the page;
where a dot sits is layout, not information. A click or Space on a dot opens a card with the
counts the core reported for that area, `Open area` and `Details`; Enter or a double click
opens the area. The details panel stays closed on this view until asked for. Labels that
would overlap are left out until a closer zoom, hover or focus. What the report omits is
listed under `Report notices`, and a withheld graph proof is said as withheld, never as zero.

Pointing at a dot (or picking it, or reaching it with the keyboard) fades what is not linked
to it, grows the dot and its label, and leaves every other label where it was. With animation
off both are immediate.

The layout takes the shape of the window. `Animation` in Settings is on until it is turned off,
whatever the system's animation setting says; turning it off spares the processor on a slower
device. The choice is kept in `animation.txt` in the app's data folder, apart from the folder
choice. With animation off nothing moves or fades. With it on, dots spread in when the view
first opens, a
line under the pointer is drawn from the caller, the camera glides to a picked dot or a search
hit, neighbours follow a dragged dot, and resting dots float while the window has focus. After
10 seconds without input they stop where they are, to spare the processor, and float on from
there at the next pointer move, click, scroll or key press.

## Network

The page needs no network. `additionalBrowserArgs` in `tauri.conf.json` stops the webview
runtime's own background requests and makes every host name but `localhost` unresolvable
inside it; it replaces the defaults of `wry`, so those are repeated there. It does not
cover a connection to a numeric address, and says nothing about UDP.

## Known limits

- Back/Forward keeps in-memory view, selection and Code tab history for the selected repository.
- The words and commands that repair an index come from the core (`repair` of the status,
  `condition` and `command` of `next_actions` and of the index errors) and are shown as sent.
  The viewer writes none. A core older than that contract (before 0.4.4) sends none, so the
  warning block then shows the index state and no command.
- The app draws its own title bar, so the Windows 11 snap layout menu on the maximize button
  is not available.
- Project records only reads. Core 0.7.0 cannot list the code bindings of a note: they show only
  for a note opened from a definition.
- An answer over 8 MiB is refused (`payload_too_large`): a change with many thousands of
  definitions cannot be shown.
- A file that mixes CRLF and LF line ends is saved all CRLF.
- Unsaved text is not kept: shutting Windows down or logging off is not guarded.
- The package test cannot cut the network; it samples the TCP endpoints of the app's
  processes and does not see UDP or DNS.
- Core 0.7.0 does not name the calling definition: callers and impact paths show the file
  and the byte range of the call.
- Process lifetime is designed for Windows only.
- The silent uninstaller keeps the app data folder and a registry key under `HKCU\Software`.
- Zoom was checked as webview page zoom (Ctrl and plus), not as the Windows text size
  setting. Screen readers have not been checked.

# Axio Capture

Public Tauri v2 region screenshot and annotation app for macOS, Windows, and Linux (Rust owns pixels and OS side effects; overlay/editor render them). Component `axio/capture` with a live GitHub Releases updater and an independent checkout.

## Approvals

These rules are for maintainers and their agents. Ask the owner before pushing,
opening a PR, merging, releasing or deploying, and before changing hosts, DNS,
repositories, secrets or paid services. Merge only the approved commit, once
its checks pass, with no conflicts or serious review findings open. Never
force-push.

Work in a worktree branched from `origin/main`. Run focused tests while working
and the full check once before merging. Use Conventional Commits without AI
attribution. Keep secrets out of notes, commits and output. Remove your
worktrees, temporary files and build output when the work is finished.

## Commands

Use the Node, pnpm, and Rust pins in `umbra.dev.yaml` (esbuild postinstall is approved in `pnpm-workspace.yaml`).

```sh
pnpm install --frozen-lockfile
pnpm dev                         # browser editor only
pnpm app                         # native Tauri dev
pnpm lint && pnpm typecheck && pnpm test && pnpm build
pnpm app:build                   # native bundles in src-tauri/target/release/bundle
python3 scripts/check-release.py # version agreement
pnpm notices                     # after changing a dependency; CI runs it with --check
```

In `src-tauri/`: `cargo check --locked`, `cargo fmt -- --check`, `cargo clippy --all-targets --locked -- -D warnings`, `cargo test --locked`.

## Capture, permissions, and local data

- Keep `xcap` in `capture.rs` and map viewport CSS pixels to image pixels there (`xcap` monitor geometry is logical points on macOS and physical pixels on Windows/X11; place overlays in matching units). Keep window creation, native drag/drop and system settings in Rust, never build a window that exists on Windows inside a plain (non-`async`) command, a shortcut handler or the second-launch callback (Tauri documents a hang there), and every window label (`editor`, `overlay-*`, `shelf`, `island`) in `src-tauri/capabilities/default.json`. Keep IPC names in `src/shared/ipc.ts`; pass images as raw bytes; keep save dialogs and disk writes off the main thread.
- Keep `picture::Original` and `picture::Final` apart: only `press` (every cover in the draft is solid in the flattened picture) and `Original::unmarked` make a `Final`, and Copy, Save, attachments and the shelf take nothing else. Only the editor's window may read an original. Ask `Shelf::has_room` before the screen freezes and never evict work nobody has copied or saved.
- Clipboard history (`clips.rs`, `secrets.rs`, `clipboard.rs`) is off by default and looks at nothing while off or paused. Keep the order in `decide`: private marks and the skip list, checked against every app in front since the last look, come before the text is read. A pause, an off or a longer skip list takes effect before anything that can fail and stays when it does (`toolkit::commit`). Never log, store or send copied text, test only with the fake `Board`, and allow its commands from the shelf's window alone.
- Validate both raw and expanded filename patterns after separator normalization. Auto-Save must use exclusive `export::save_new` (never overwrite or follow a link); only confirmed Save As may replace a file. Preserve unknown tokens verbatim and add new ones to `TOKENS`, `token()` and the tests.
- Preserve `#[serde(default)]` for older settings files and one validation path. Register the new hotkey before writing settings and restore the old hotkey on registration or write failure. Bind shortcuts per action through `hotkey::bind`, on the main thread. Never add a key or value to `settings.json`: 0.2.1 answers an unknown value with all defaults. New settings go in `toolkit.json` (`toolkit.rs`), off by default.
- Preflight Screen Recording before capture (macOS returns wallpaper without grant). Reset only this app's stale entry, leave the grant toggle to the user, and restart after grant. Wayland capture uses the desktop portal. Global shortcuts do not work on Wayland, although the plugin reports success, so `start::wayland_command` names a command to bind instead; keep platform-specific plugin APIs behind `cfg`.
- Never return an error from `setup` for something a user or another program can cause: Tauri ends the app, and on Windows nobody sees why. Say it from `start.rs`. Write whole files through `disk.rs`, so a full disk cannot damage one.

## Signing, updater, and release

- Keep foreground GUI off the owner's Mac; use an authorized isolated host for native capture, permission, and updater checks. Source checks do not authorize signing, installation, publication, or production-feed testing.
- Preserve signature verification against the embedded Tauri updater public key. Keep the matching private key out of the public repo, logs, and artifacts, and preserve its authorized backup for existing installs.
- Keep automatic update checks disabled in debug builds and when `check_updates` is off. Tray checks are interactive: install only after user acceptance, restart only after successful install, and run blocking dialogs off the main thread. Claim a task from `AppState::endings` before any update, move or relaunch, and route new actions that end the process through `ending::install` or `discard::guard`, so they never overlap, cut a selection short or lose an open capture without a warning. `guard` waits for the selection in progress, so never call it from a capture: the Screen Recording relaunch runs inside one and uses `grant::confirm_relaunch`, which must not wait. Tray Quit and the Mac menu's Quit go through `ending::quit`, which warns but never waits, so nobody is trapped in the app. Keep the macOS move-to-Applications offer so the updater targets one installed copy.
- `bundle.createUpdaterArtifacts` requires the contents of `TAURI_SIGNING_PRIVATE_KEY` and `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` (an empty string if the key has none; Tauri CLI 2.11 ignores `_PATH` and prompts when unset) loaded via approved secret handling.
- Set `APPLE_SIGNING_IDENTITY` to an authorized Apple Development identity for stable local Screen Recording grants on macOS (ad-hoc signatures change on rebuild). Distribution requires Developer ID signing, notarization, and stapling; keep Gatekeeper and updater-artifact verification separate from runtime acceptance.
- Keep every part of every package in its notices: `scripts/notices.mjs` writes `THIRD-PARTY-NOTICES.txt` from the lock files and fails on a dependency without its licence text, and `scripts/appimage.mjs` adds what the AppImage copies from Ubuntu and refuses a file it does not list. Read a licence the script does not know before adding it. The AppImage has GPL and LGPL libraries, so `scripts/sources.mjs` must put their source on the same release page.
- Align versions across `package.json`, `src-tauri/Cargo.toml`, and `src-tauri/tauri.conf.json`. The `v*` workflow produces signed artifacts and `latest.json` in a draft — review before publishing to the live feed. Keep Ubuntu 24.04 for `xcap` PipeWire bindings. If a failed DMG build leaves a mounted image, identify and detach the affected image before retrying (`pnpm app:build --bundles app` builds an app-only artifact).

## Definition of done

Pass the affected checks in `umbra.dev.yaml`, keep `docs/handoff.md` and `docs/change-set-2026-09-05.md` accurate, Native capture, shortcuts, permissions, DPI and updater acceptance require evidence on the relevant hosts; report pending cases separately from source, packaging, and feed checks.

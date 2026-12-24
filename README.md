# Axio Capture

[What changed in 0.2.1](CHANGELOG.md#021) · [0.1.1 release evidence](docs/change-set-2026-09-05.md#public-release-verification)

Region screenshots with an annotation editor, for macOS, Windows and Linux.
Press the hotkey, drag a rectangle, draw on it, copy or save. Capture is
part of the Ninja family of desktop utilities maintained by Umbral.
The application and its installers retain the name Axio Capture.

This is the first cut. It captures a region, lets you annotate it, and keeps
itself updated. Window and full-screen capture, recording, uploaders and the
agent-facing API (an MCP server, live capture control, automatic redaction) are
later milestones, not missing pieces of this one.

## Status

**This source is version 0.2.1.** The [releases page](https://github.com/umbral-au/ninja-capture/releases)
shows the newest version you can download; until 0.2.1 is there, that is
0.1.1. Features marked "from 0.2.1" are not in 0.1.1. Version 0.2.0 was never
published.

The published Mac disk images for Apple Silicon and Intel are signed and
notarised. The Linux packages need Ubuntu 24.04 or something as recent. See
the [handoff](docs/handoff.md#what-is-proven-and-what-is-not) for what has
been tried on each system.

## Use

| Action | How |
| --- | --- |
| Capture a region | `Ctrl+Shift+2` (`⌘⇧2` on macOS), the tray icon, or run `axio-capture` again |
| Capture without a pointer · from 0.2.1 | Press an arrow key to place a frame. Arrows move it, `Shift` resizes, `Alt` goes one pixel at a time, `Tab` changes display, `Return` captures |
| Cancel a capture | `Esc` or right-click |
| Open an image in the editor | `axio-capture --open shot.png`, or drop a file on the editor |
| Open the shelf | **Open shelf** in the tray menu, a shortcut you choose, or `axio-capture --shelf` |
| Settings, updates, captures folder | The tray menu |

Capture has no window of its own. The first time you start it, the editor
opens and says how to capture; after that it starts in the background. On
Windows and Linux, if another program holds the capture shortcut, Capture
says so and offers Settings. macOS lets several apps share a shortcut.

**Linux on Wayland:** the capture shortcut does not work there. In your
system's keyboard settings, add a shortcut that runs `axio-capture --capture`.
For the AppImage, use its full path followed by `--capture`.

The editor opens beside the area you captured. It has arrows, lines,
rectangles, ellipses, freehand pen, highlighter, text, numbered steps and Blur
(pixelation). The less common tools are under **More**. Keys `A L R E P H T N B` pick
these tools in order. Hold `Shift` to constrain a shape. `Ctrl/⌘+Z` undoes,
`Ctrl/⌘+C` copies the image and `Ctrl/⌘+S` saves a PNG to the save folder.
`Ctrl/⌘+Shift+S` picks a location.

To mark without a pointer, choose a tool and press `Return` on the picture.
The arrow keys move the mark, `Shift` with them resizes it and `Alt` moves one
pixel at a time. `Return` places it and `Esc` cancels it.

**Redact (D) · from 0.2.1.** Set **After a capture** to **Open the editor**
before capturing sensitive content. The other modes can copy or save the
original crop immediately. Drag a solid rectangle over the entire detail,
release and inspect the edges. Copy, Save, Save As and Export attachment
wait for you to finish drawing and issue a fresh command. `Esc` cancels
the current mark.

Redact replaces the covered pixels in the exported image. Blur samples the
image to create a mosaic. Before a picture leaves, Capture checks that every
cover is solid in it, and otherwise refuses and keeps your marks. A copy or
file made before you added a cover still shows what was there, and the editor
says so.

**Shelf · from 0.2.1.** Every capture goes on the shelf with its marks and
undo history, so you can take several and finish them later. **Keep** or
closing the editor leaves it there. On the shelf, the arrow keys move between
captures, `Ctrl/⌘+C` copies, `S` saves, `E` opens the editor, `P` pins and
`Delete` removes. **Open editor** in the tray returns to the latest one.

- It holds 12 captures or 256 MB, whichever comes first.
- A capture you have copied, saved or closed without marking or keeping leaves
  after 8 hours, or sooner when a new one needs the room.
- A capture you marked or kept, and have not copied or saved, never makes way
  for another, also after you open and close it again. When there is no room,
  Capture says so before it freezes the screen.
- A pinned capture stays until you remove it or quit.
- It is only in memory. Quitting, a crash or a restart empties it, and the
  originals are never written to disk. Undo can reveal the original pixels in
  the editor, but the shelf shows and hands out only finished pictures.
- On Linux the clipboard can lose a copied picture when Capture ends. **Quit**
  and an update therefore also warn about your last copy, unless you saved the
  same picture or have copied something else since.

## Settings

The gear button in the editor, or **Settings…** in the tray menu, opens the
settings panel:

- **After a capture**: open the editor (default), copy to the clipboard, save
  to the folder, or both. The last three skip the editor entirely.
- **Close the editor after copying** (default on) and **after saving**
  (default off).
- **Save folder**, defaulting to `~/Pictures/Axio Capture`.
- **File name pattern**, relative to the save folder, where `/` creates
  subfolders. The default is `capture-%datetime%`; something like
  `%year%/%month%/%day%/%time%-%width%x%height%` sorts captures by day. The
  panel shows a live example and the full token list: `%year%`, `%yy%`,
  `%month%`, `%monthname%`, `%day%`, `%weekday%`, `%hour%`, `%hour12%`,
  `%ampm%`, `%minute%`, `%second%`, `%ms%`, `%date%`, `%time%`, `%datetime%`,
  `%unix%`, `%width%`, `%height%`, `%random%`, `%user%`, and `%n%` for the
  smallest number that keeps the name unused. Tokens are case-insensitive and
  `.png` is added when missing.
- **Capture shortcut**, in Tauri's accelerator syntax such as
  `CmdOrCtrl+Shift+2` or `Alt+F9`. It takes effect as soon as you save.
- **Launch at login**, a Login Item on macOS, a Run key on Windows, an
  autostart desktop entry on Linux.
- **Notify** with a desktop notification when a capture is copied or saved
  without the editor.
- **Dock icon** (macOS): never (default), always, or only while the editor is
  open. The default keeps Axio Capture a pure menu-bar app; the editor still
  opens and takes focus. The while-open mode makes macOS treat each editor
  session as a regular app launch and park a tile in the Dock's recents.

- **Shelf shortcut** · from 0.2.1: opens and closes the shelf from any app. None
  until you set one, and it cannot be the capture shortcut.
- **Show the shelf at the notch** (macOS) · from 0.2.1: a small tab that counts
  your captures and opens the shelf with a click. Without a notch it sits
  under the menu bar of the main display. Off by default. Leave it off if
  macOS already uses your notch.

- **Keep a clipboard history on the shelf** (macOS) · from 0.2.1: see
  [Clipboard history](#clipboard-history). Off by default.

The last tool, colour and stroke width are remembered automatically. Settings
live in the platform config directory (on macOS
`~/Library/Application Support/me.umbra.axio-capture/`); the panel shows the
exact path. The shelf's settings are in `toolkit.json`, beside
`settings.json`, so going back to an older version keeps your other settings.
If `toolkit.json` cannot be read, Capture renames it, says so and leaves
everything in it off.

macOS asks for Screen Recording permission the first time. The app checks
before every capture; when the permission is missing it resets its own stale
entry, triggers the system prompt, opens the Screen Recording pane, and once
you flip the toggle it relaunches itself to apply the grant. The one thing
macOS reserves for you is that toggle.

Copy or save your captures before you flip it, because relaunching or
quitting empties the shelf. Capture's own relaunch and **Quit** warn first;
after **Later**, start a capture to be asked again. Other ways to quit do not
warn: Quit in the Dock menu, `Q` in the app switcher, Quit & Reopen from macOS
and logging out. If macOS offers Quit & Reopen, that
applies the grant too. If nothing relaunches Capture, quit it from its menu
bar icon and open it again.

If the app cannot check the permission, it asks without resetting the entry.

## Clipboard history

From 0.2.1, macOS only and off until you turn it on in Settings. Until then
Capture never looks at the clipboard. It appears as a second tab on the shelf.

- It starts with the next thing you copy and keeps text only: 50 pieces for up
  to 8 hours, and up to 20 pins that stay until you remove them or quit.
- It is only in memory. It is never written to disk, logged or sent anywhere.
- It does not read what an app marks private, what comes from another device,
  or what you copy while an app on your list is in front. The list starts with
  common password managers; **Never keep from** on any item adds its app. An app
  can be listed by name or by bundle identifier, such as `com.apple.Passwords`.
- It drops text over 20,000 characters and text that looks like a password,
  key, sign-in code or card number. It counts what it dropped and says why the
  last one was, without keeping any of it.
- **Pause** lasts until you resume, also after a restart. What you copy in the
  meantime never appears. Turning the history off deletes everything in it,
  pins included. If Capture cannot save a pause, turning it off or an app you
  add to the list, that still applies at once, and Capture says that it lasts
  only until it restarts.
- It copies back. It never pastes into another app.

It cannot catch everything. A passphrase made of ordinary words looks like any
other text. Pause it before you copy a secret that your password manager does
not handle.

macOS does not say which app copied something. Capture looks twice a second and
goes by the apps it saw in front since the time before. If you switched apps in
between, the item names both, and Capture skips it if either is on your list.
**Never keep from** then adds both. If macOS names no app, the copy is kept only
when your list is empty. Capture can still miss an app that was in front for
less than half a second, or one that copies without coming to the front, such as
a menu bar window or a browser extension.

macOS may ask whether Capture may read the clipboard. If you refuse, the shelf
says so and keeps nothing.

## Updates

Installed copies check GitHub Releases shortly after launch and every six
hours, and offer to update and restart when a newer version exists. **Check
for updates…** in the tray menu does it on demand, and the automatic check can
be turned off in settings. Every update artifact is signature-checked against
the public key in `src-tauri/tauri.conf.json` before it is installed.

Updating restarts the app, which empties the shelf. After the download,
Capture checks for captures you have not copied or saved, or that you pinned,
and warns you before installing. **Later** is the default and installs
nothing: copy or save them, then choose **Check for updates…** again. Moving
the app to `/Applications` gives the same warning.

An update or a move waits for a region selection in progress and then asks
about the new capture. The shortcut does nothing while the new version is
being put in place. Only one update, move or relaunch runs at a time.

If you open an image while an update is installing or the app is moving,
Capture asks before it restarts. After **Later**, **Check for updates…**
offers that restart and installs nothing again. So does the regular check.
Quitting and opening Capture again also finishes an update; after a move,
open the copy in Applications.

On macOS the updater replaces whichever copy is running, so keep one: an app
launched from a disk image, Downloads, or a build folder offers to move
itself into `/Applications`, replacing the copy there. The old copy is put
back if that fails. If it cannot be, the message says where it is and how to
recover it.

macOS can run a downloaded app from a temporary read-only location until you
move it in Finder, and the app's own move does not change that. Such a copy
cannot update itself. When a new version exists, Capture asks you to save any
open capture, download the new version, quit, and drag it to Applications in
Finder.

### Releasing

1. Match the version in `package.json`, `src-tauri/tauri.conf.json`,
   `src-tauri/Cargo.toml` and the app entry in `src-tauri/Cargo.lock`.
   Put the version's notes first in `CHANGELOG.md`. Run
   `python3 scripts/check-release.py v0.2.1` for this source.
2. After the source checks pass and packaging is approved, push only
   the corresponding version tag. The [release workflow](.github/workflows/release.yml)
   builds for both Mac architectures, Windows and Linux. It creates a
   **draft** with the changelog entry, signed updater files and `latest.json`.
3. Follow the [distribution checks](docs/handoff.md#how-to-release)
   before publishing. Publishing the draft makes the update visible to
   installed copies.

The workflow needs two repository secrets: `TAURI_SIGNING_PRIVATE_KEY`, the
contents of the private key, and `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`, empty
if the key has none. Losing the private key means no existing install can
ever update again, so keep it somewhere durable.

A local release build must be able to sign the updater artifacts too, and
on macOS it should also code-sign the bundle with a real identity, because
macOS ties the Screen Recording grant to the signature and an ad-hoc
signature changes with every build. `UPDATER_KEY` is the path of the key
file and `UPDATER_KEY_PASSWORD` its password, if it has one:

```bash
APPLE_SIGNING_IDENTITY="Apple Development: Your Name (TEAMID)" \
  TAURI_SIGNING_PRIVATE_KEY="$(cat "$UPDATER_KEY")" \
  TAURI_SIGNING_PRIVATE_KEY_PASSWORD="$UPDATER_KEY_PASSWORD" pnpm app:build
```

`security find-identity -v -p codesigning` lists the identities available.
An Apple Development certificate is enough for a stable local install;
distribution to other Macs needs Developer ID plus notarisation.

## Build

Use Rust 1.98.1, Node 26.12.0, pnpm 11.24.0, Python 3.11+ for the
release check, and the
[Tauri platform dependencies](https://tauri.app/start/prerequisites/) for your
OS (Xcode Command Line Tools on macOS; WebView2 and the MSVC toolchain on
Windows; `webkit2gtk-4.1`, `libappindicator3`, `librsvg2` and `patchelf` on
Debian-family Linux, plus `libxcb`, `libxrandr`, `libdbus-1`, `libpipewire-0.3`,
`libgbm`, `libdrm` and `libegl1-mesa` development packages for capture; the
release workflow has the exact `apt-get` line).

```bash
pnpm install --frozen-lockfile
pnpm app            # run in development
pnpm app:build      # installers under src-tauri/target/release/bundle
```

Without `APPLE_SIGNING_IDENTITY` the macOS bundle is only ad-hoc signed.
Developer ID signing and notarisation are separate distribution steps.

## Layout

```
src-tauri/src/      Rust: capture, overlay and editor windows, export, naming,
                    settings, hotkey, tray, CLI, updater, permission, install
src-tauri/Info.plist  LSUIElement: a menu-bar app with no Dock icon
src/overlay/        the selection overlay page
src/editor/         the annotation editor and settings panel
src/shared/ipc.ts   the typed command layer between the two sides
.github/workflows/  the tagged-release build
```

See `AGENTS.md` for the architecture and the platform gotchas, and
`docs/handoff.md` for the pick-up-here page: where everything lives, how to
release, what is proven, and what comes next.

## License

Apache-2.0. See `LICENSE` and `NOTICE`.

[`THIRD-PARTY-NOTICES.txt`](THIRD-PARTY-NOTICES.txt) has the licences of
everything the app includes. Every package carries it, and **Open-source
licences** in the tray menu opens it. After changing a dependency, run
`pnpm notices` and commit the result.

Frontend lint and standalone typecheck commands: [September 5 verification](docs/receipts/2026-09/lint-verification-2026-09-05.md).

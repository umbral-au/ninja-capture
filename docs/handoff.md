# Axio Capture handoff

This source is version 0.2.1. The [changelog](../CHANGELOG.md#021) has what
changed since 0.1.1, including the work planned for 0.2.0, which was never
published. The [September 5 release
verification](change-set-2026-09-05.md#public-release-verification) applies
to v0.1.1.

## What it is

A ShareX-style region screenshot tool with an annotation editor, for macOS,
Windows and Linux. Built as a subproduct of Axio, the developer-tools brand,
because the intended differentiator is agent-facing: an MCP server,
structured capture metadata, accessibility-tree capture, automatic redaction. None of
that exists yet. By owner decision the first cut is the ShareX basics, and
they ship first.

Stack: Tauri 2, Rust for everything that touches the OS, plain TypeScript
and Vite for the web pages (overlay, editor, shelf, island). No frontend
framework.
Apache-2.0, public from day one.

## Where everything is

| Thing | Location |
| --- | --- |
| Source | [umbral-au/ninja-capture](https://github.com/umbral-au/ninja-capture), branch `main` |
| Published release | [Axio Capture v0.1.1](https://github.com/umbral-au/ninja-capture/releases/tag/v0.1.1) |
| Update feed | `https://github.com/umbral-au/ninja-capture/releases/latest/download/latest.json`, declared in `src-tauri/tauri.conf.json` under `plugins.updater` |
| Updater signing key | Private: held by the owner, with a private backup, and set as repository secret `TAURI_SIGNING_PRIVATE_KEY`. Public half is in `tauri.conf.json`. **Losing the private key means no installed copy can ever update again.** |
| Code-signing identity | The owner's Developer ID Application certificate; verified September 5 signed build, expires September 6, 2031. The Apple Silicon 0.1.1 candidate is notarized/stapled through the reviewed one-off release workflow. CI still has no Developer ID certificate secrets; its macOS outputs require replacement or separate signing/notarization. |
| Installed copy | `/Applications/Axio Capture.app` on the owner's Mac, a local signed build of 0.1.0 |
| Settings file | `~/Library/Application Support/me.umbra.axio-capture/settings.json` (macOS); platform config dir elsewhere |
| Captures | `~/Pictures/Axio Capture` by default; configurable |

## How to work on it

```bash
pnpm install --frozen-lockfile
pnpm notices --check
pnpm lint && pnpm typecheck && pnpm test && pnpm build
python3 scripts/check-release.py
(cd src-tauri && cargo fmt -- --check && cargo check --locked && \
  cargo clippy --all-targets --locked -- -D warnings && cargo test --locked)
```

A running app takes a second launch as a command: `axio-capture` starts a
capture, `axio-capture --open shot.png` opens a file in the editor. That is
also how to poke it from a terminal.

Signed local release, which is the form that keeps the macOS Screen
Recording grant across rebuilds. `UPDATER_KEY` is the path of the key file
and `UPDATER_KEY_PASSWORD` its password, if it has one:

```bash
APPLE_SIGNING_IDENTITY="Apple Development: Your Name (TEAMID)" \
  TAURI_SIGNING_PRIVATE_KEY="$(cat "$UPDATER_KEY")" \
  TAURI_SIGNING_PRIVATE_KEY_PASSWORD="$UPDATER_KEY_PASSWORD" pnpm app:build
```

Install it with quit, `rm -rf "/Applications/Axio Capture.app"`, `cp -R` from
`src-tauri/target/release/bundle/macos/`, `open`. If the DMG step fails on a
stale `/Volumes/dmg.*` mount, eject it or pass `--bundles app`.

## How to release

Keep both GitHub redirects intact. Existing v0.1.1 installations use
`umbra-me/axio-capture` and earlier download links use `umbra-ninja/capture`.
Reusing either repository path would break those links. Check
`releases/latest/download/latest.json` and the signed payloads through
both previous addresses and the current one. Keep the Axio Capture
application identifier, settings location and updater verification key.

1. Match the version across `package.json`, `src-tauri/tauri.conf.json`,
   `src-tauri/Cargo.toml` and the app entry in `src-tauri/Cargo.lock`.
   Start the changelog with `## X.Y.Z`. The workflow uses the text up to the
   next version heading as the draft body. Check the
   intended tag locally with `python3 scripts/check-release.py vX.Y.Z`.
   Only that top entry reaches the draft. If an earlier unreleased version
   will not be published on its own, fold its notes into the top entry first.
2. After review and packaging approval, tag the checked commit and push
   only that tag. The [release workflow](../.github/workflows/release.yml)
   prepares a draft with both Mac architectures, Windows, Linux,
   updater signatures and `latest.json`.
   `pnpm tauri build` and `pnpm app:build` rename your home, Cargo and project
   folders in the app, and `scripts/check-build-paths.mjs` stops the build
   before bundling if one of them or another home folder is still named. The
   0.1.1 downloads have some. Mac, Windows and Linux builds have passed.
   The Linux build also adds `third-party-sources.tar` to the draft, with the
   source of the AppImage's libraries. Do not publish without it, or if any
   part of the release run failed: a second run may have replaced only one of
   the two. The build stops if the AppImage has a file its notices do not
   list, or if the AppImage's start program has changed since its licences
   were read.
3. Complete Developer ID signing, notarisation and stapling for the
   final Mac bundles and disk images. [Check the portable archives](#portable-updater-archive-acceptance).
   Sign the final updater bytes and refresh the matching feed entries
   whenever a package changes.
4. Check each installer’s product, version, platform, architecture,
   format, digest and applicable signatures. Verify install, upgrade
   from v0.1.1, refusal and cancellation on isolated hosts. Include the
   legacy update URL used by existing copies.
5. Publish the reviewed draft only after approval. Verify the public
   feed and assets against the reviewed files, then exercise the
   installed update path. Record delivery and runtime results separately.

## Architecture in one screen

Read `AGENTS.md` for the module map. The shape:

- **Capture** (`capture.rs`): xcap grabs every monitor; each is PNG-encoded on
  its own thread. Selection mapping from CSS pixels to image pixels goes
  through the image size and the overlay's viewport size, so per-platform
  DPI models never leak.
- **Overlay** (`overlay.rs`): one borderless always-on-top window per
  monitor, positioned through the *builder* in logical units (setting
  position then size after creation pushes the top edge off-screen on
  macOS), raised to screen-saver level to cover the menu bar. Revealed only
  once the page has drawn the frozen screen. One display takes the keyboard,
  chosen before any page loads: the one with the pointer, or else the first.
- **Editor** (`src/editor/main.ts`) draws the bitmap and annotations from
  undoable snapshots. Redact covers whole image pixels before any Blur
  samples them and again above the finished annotations. A drag belongs
  to one pointer. It blocks all four editor exports until release or
  cancellation. Closing keeps the original crop and editable history on the
  shelf. The keyboard places the same marks as a pointer.
  A display scale change can happen without a window resize. The editor
  watches both and refits the preview and active text box while keeping
  the canvas bitmap at its original dimensions.
- **Pictures** (`picture.rs`): `Original` is what was captured, `Final` is what
  may leave. `press` makes a `Final` after it has read the covers from the
  draft's own marks and found every one of them solid in the flattened PNG.
- **Shelf** (`shelf.rs`, `shelf_window.rs`, `src/shelf/main.ts`): captures with
  their marks, in memory. The rules are in `shelf.rs` and have no window or
  clock in them. The page gets finished thumbnails and counts, nothing else.
  Pictures, copies and saves take a while and are answered late: `keep` refuses
  a picture whose marks are no longer the shelf's, and `settle` ignores a copy
  made before the latest marks (`Edition`).
- **Island** (`island.rs`, `src/island/main.ts`): a count and a click that
  opens the shelf, on the main display of a Mac. It exists only while it is
  turned on, and `overlay.rs` hides it before a capture and brings it back
  when the selection ends.
- **Clipboard history** (`clips.rs`, `secrets.rs`, `clipboard.rs`,
  `src/shelf/clips.ts`): the first two are the rules and never touch the
  system; `Board` is what they may ask of it. `clipboard.rs` compares the
  pasteboard's change count twice a second, on its own thread, only while the
  history is on. Every pause or restart is a new session, so something read
  before a pause cannot arrive after it. `Watch` notes every app seen in front
  since the last look, and a copy belongs to all of them.
- **IPC** (`commands.rs`, `src/shared/ipc.ts`): images cross as raw bytes,
  never base64. Export takes the marks and the PNG made from them in one raw
  body (`unframe`), with the action and the capture in headers.
  The editor fetches draft metadata first and requests matching PNG bytes
  by capture ID. A stale close cannot attach edits to a different image.
- **Settings** (`settings.rs`): one JSON file, `#[serde(default)]` on every
  field. `apply_system` pushes the login item and the Dock policy.
  `commit` registers a new hotkey before writing the file and puts the old
  one back if either step fails.
- **Shelf settings** (`toolkit.rs`): `toolkit.json`, with a schema number,
  written to a new file and renamed. Unreadable files are set aside and
  everything in them is off. `commit` puts a pause, an off or a longer skip list
  to work before it binds the shortcut or writes the file, and keeps it when
  either fails. What a change allows waits until both have worked.
- **Shortcuts** (`hotkey.rs`): one per action. The new one is registered before
  the old one goes, and two actions cannot share one.
- **Naming** (`naming.rs`): `%year%/%month%/shot-%time%` patterns; unknown
  tokens survive verbatim so typos are visible. Names are checked after `\`
  becomes `/`, both as typed and once expanded. Automatic saves claim a name
  with `export::save_new` (exclusive create, `-2`, `-3`, ... or the next
  `%n%`), so they never replace a file; Save As still may.
- **Ending the process** (`ending.rs`, `discard.rs`, `selection.rs`): one
  update, move or relaunch at a time, a warning before captures on the shelf
  are lost, and turns between region selections and installs.
- **Updater** (`updater.rs`), **permission** (`permission.rs`), **install**
  (`install.rs`), **hotkey**, **tray**, **cli**: each a small file.

## Decisions and why

- **Axio, not Zenco.** The brand is developer tools and agents; Deck and
  Analyst set the precedent for optional workstation components. The retired
  `i.zenco.cc` upload host (ADR 0016) is history, not a home.
- **Public.** Adoption for a ShareX alternative comes from being public, and
  agent-facing features are stronger if third parties can build on them.
- **`CmdOrCtrl+Shift+2`.** `⌘⇧3/4/5` are the system's; `⌘⇧A` collided with
  Chrome, VS Code, Slack and Xcode; `2` is free on every platform and
  crosses over as one string.
- **Menu-bar app, Dock icon never (default).** The while-editor-open mode
  works but every switch to a regular app parks a tile in the Dock's
  recents, which the owner did not want. `LSUIElement` in
  `src-tauri/Info.plist` plus the initial activation policy set on `App`
  in `setup` (tao applies it after setup, so a runtime call there is
  overwritten).
- **Close destroys the window.** Manual and successful automatic closes
  store the draft on the shelf before destroying the webview. No draft file
  is written.
  On macOS, yield focus through AppKit when Capture is still active. If a
  selection interrupted editing, cancelling it restores that editor.
- **Signed with an Apple Development identity.** macOS ties the Screen
  Recording grant to the code signature; an ad-hoc signature changes every
  build and silently loses the grant while the toggle still looks on.
- **Permission recovery automated around the one toggle.** `tccutil reset`
  of the app's own entry, the system prompt, the settings pane, a poll for
  the grant, and a self-relaunch, because a running process never picks a
  new grant up. The poll asks a fresh copy of the executable
  (`--screen-recording-granted`): the running process keeps being told "no".
  Only its exit code 1 means denied. A copy that fails to start or crashes
  has not answered, so the app asks without resetting an entry that may hold
  a valid grant.
- **An update, a move or a relaunch never discards a capture silently.**
  Captures and drafts live only in memory, so `discard.rs` checks for one
  first. Updates and moves go through `discard::guard`. The permission
  relaunch makes its own check in `grant::confirm_relaunch`. With a capture
  held, the prompt warns and makes Later the default button.
  Without one there is no extra prompt. The dialog plugin reports Escape, the
  close button and an alert that failed to open as the last button, so the
  last button is Cancel, never the one that discards. macOS gives Escape only
  to a button with that exact title. Quit in the tray and in the Mac menu ask
  through `ending::quit`, which never waits for a selection, an update or a
  move. Quit in the Dock menu and the app switcher, macOS's own Quit & Reopen
  and logging out still end the app without this check: the locked tao 0.35.3
  has no `applicationShouldTerminate`. This is from reading its source.
- **What counts as something to lose is a counter, not a capture.**
  `Shelf::at_risk` is `None` once everything is copied, saved or let go, and
  otherwise a number that rises when there is more to lose. A person who
  agreed to lose what was there is asked again only if something was added.
- **On Linux a copy ends with this process.** X11 keeps no clipboard of its own,
  so `export::serving` is true until another program copies. Until then the
  last copy counts as something to lose unless the same picture was saved, also
  after its capture has left the shelf. A clipboard manager may keep the copy,
  but Capture cannot tell.
- **Commands, shortcuts and second launches build no window themselves.** Tauri
  documents a hang on Windows when one is built inside them, and the shortcut
  plugin holds its lock while it calls us. Edit on the shelf is an `async`
  command, and the shelf shortcut and a second launch each start a thread.
  This is from reading the sources; nobody has run it on Windows.
- **New settings stay out of `settings.json`.** 0.1.1 and 0.2.1 replace that file with
  defaults when it meets a value it does not know, so somebody going back
  would lose their shortcut and folder.
- **The island is a plain window below the notch.** It uses no private calls,
  no permission and no mouse watcher. macOS does not say whether it uses the
  notch itself, so the island is off by default and the panel says when to
  leave it off. Rounded corners would need a private transparency setting.
- **Clipboard history reads the text last.** The private marks and the app in
  front are checked first, so most secrets are refused unread. The patterns in
  `secrets.rs` err towards skipping. No pattern recognises a passphrase of
  ordinary words, and Settings says so.
- **The clipboard is read off the main thread.** macOS may show a question
  first, and the read waits for the answer.
- **A full shelf refuses before the screen freezes.** Refusing afterwards
  would leave the new capture with nowhere to go.
- **Selections and installs take turns.** `Selection` is free, selecting or
  held. `discard::guard` waits for a selection to end, then holds new ones off
  until the work is over, or for good when the process is about to end. The
  hold is released while a question is open, so captures go on behind it, and
  the check runs again afterwards. The updater and the move also wait before
  they show a dialog, because losing focus resets a drag.
- **One ending at a time, and claiming it never waits.** An update, a move and
  a relaunch each claim `Endings` once the user accepts, and are refused if
  another has it. The permission relaunch runs inside a capture, before its
  selection has ended. If it waited for an update that waits for that
  selection, both would hang. It says that the update or move is in progress
  instead, and the watch for the grant tries again. The claim and the hold are
  released on every way out except the one that ends the process.
- **Installed but not restarted is remembered.** `Endings` keeps what was
  installed. Until the restart, every update check offers only that restart.
  A move restarts into the copy in Applications, also when the permission
  relaunch is what triggers it. The background check waits its usual six hours
  before it asks.
- **An update downloads first and installs second.** The check for a held
  capture sits between them, because a capture can arrive during the download
  and the Windows updater ends the process as it installs. Later drops the
  download, and the next check offers the update again. An image opened while
  an update installs or a move copies is asked about before the restart.
- **Move to Applications swaps, never deletes first.** The copy is made
  beside the target and renamed into place once complete. A quarantined copy
  runs from an App Translocation mount of itself and is judged by the bundle
  it was launched from. If the swap and the rollback both fail, the old copy
  stays at `/Applications/.Axio Capture.app.previous` and the message says
  how to recover it. The next accepted move restores it first.
- **A translocated copy is not offered an in-place update.** The updater
  replaces the path it runs from, which is then a read-only mount. `ditto`
  keeps the quarantine flag, so a copy the app moved itself is in this state
  too. The app points to a reinstall in Finder and leaves the flag alone.

## What is proven and what is not

**Editor check.** `pnpm test` exercises pointer ownership,
cancellation, keyboard repeats, undo, retry and render order with mocked
canvas and native calls. For pixel acceptance, use two fictional crops
that differ only inside the same mask. Add an arrow outside the mask.
Try Copy and Save mid-drag, release, then export each crop with fresh
commands. Decode the clipboard images and PNGs. Require identical RGBA
across all four results, solid opaque pixels throughout the mask and
unchanged pixels outside the mask and arrow. Repeat with Blur intersecting
the mask in both drawing orders. On an isolated host also verify focus
return, cancelled selection, denied writes and retry without recapture.
After manual close and each automatic close, type into the original
window without clicking it. Reopen the editor, check the mask before
export, undo and redo it, and compare the reopened output pixel for pixel.
Opening a new image must start with no marks or undo history.

**Shelf check, not run yet.** Everything below has unit tests with synthetic
pictures only. On an isolated Mac: copy and save a covered capture and confirm
`press` accepts the colour WebKit really writes (it allows ±3 per channel, but
only one colour throughout a cover). Fill the shelf with unused captures and
check that the next one is refused before the screen freezes. Check that the
shelf and editor never appear in a capture. Take, cover and copy a region with
the keyboard alone, using Tab to change display. Check that the editor opens
beside the region on each display, and that closing either returns focus.
Press ⌘Q with the editor open and with only the shelf open. **Keep** an
untouched capture, open Settings from the tray, close the window and check that
Quit still warns. With two displays, check that the overlay under the pointer
takes the keyboard, that the other one appears without taking it, and that a
frame placed at once stays.

On Windows: with the editor closed, choose Edit on the shelf. Press the shelf
shortcut twice quickly. Start Capture a second time with `--shelf` and with
`--open` while no window is open. None of these may freeze the app. On Linux:
copy a capture, choose Quit before pasting and check that it warns. Then copy
something in another program and check that Quit no longer does.

**Island check, not run yet.** On a Mac with a notch and on one without: it
touches the notch or sits under the menu bar, stays out of full-screen apps,
and never interrupts typing when it appears. It stays on show after the shelf
closes and the focus goes back, is absent from captures, and follows the main
display when one is unplugged or rearranged.

**Clipboard check, not run yet.** Use an isolated Mac account with made-up
text, never a personal clipboard. Turn the history on and check what macOS
asks, and what the shelf says after Allow, after Don't Allow and with access
denied in System Settings. Copy from a password manager with a made-up entry:
the count rises and the text appears nowhere. List an app without private
marks, copy in it and press ⌘Tab at once: the text must not appear. Leave the
system's question open, copy in the listed app, switch away and then answer.
Copy during a pause, resume, and check that it never appears. Make the settings
folder read-only, pause, and check that the shelf says it is paused until a
restart. Leave the history on for an hour and watch the memory. Quit, then
search the settings folder for the copied text.

**Display scale check.** Move the editor from 2× to 1× and back at a fixed
window size. A 1280 × 640 image in a 1100 × 604 stage should occupy
640 × 320, then 1068 × 534, then 640 × 320 CSS pixels. Compare the saved
PNGs pixel for pixel. Repeat with unfinished text and check that it
stays editable at the same image coordinates.

**Windows and Linux, tried December 24.** The unsigned 0.2.1 installers were
built, installed and used with a real mouse and keyboard on GitHub's Windows
and Ubuntu 24.04 (X11) computers. The published 0.1.1 went through the
same steps for comparison. These work with the Windows installer, the deb and
the AppImage:

- The folder-name check passes, and still stops a file that names the computer.
- Capture starts while another program holds both shortcuts, and says so. 0.1.1
  quits.
- The first start opens a window, and `--capture` captures at a first start.
- The shortcut and a second launch capture. A dragged region has the right size.
- Typed text is in the saved picture. In 0.1.1 it is missing on both systems.
- A Redact mark is one solid colour in the saved picture.
- `Esc` cancels, and the keyboard alone captures a region.

**The keyboard on Linux.** `overlay::reveal` used to ask for the focus straight
after `show`. GTK had not shown the window yet, and tao drops a request made
before that, so it was up to the window manager. With openbox, the arrow keys
and `Esc` then did nothing before a click, and `Esc` did not in 0.1.1 either. The
window managers of GNOME, KDE and Xfce (mutter, kwin and xfwm4) gave the focus
anyway. `focus_once_visible` waits for the window. No unit test can catch this,
because Tauri's mock window is always visible. The steps were tried with all four
on X11, with a real keyboard.

Not covered: Wayland, whole desktops rather than their window managers, more
than one display, a scale other than 100%, the MSI and rpm packages, and the
warning Windows may show for a download.

### What needs a person

Use the signed files from the draft, in this order. The first four take one
sitting at a Mac.

1. Open the disk image, drag Capture to Applications and open it. macOS asks
   only whether to open a downloaded app, and a window says how to capture.
2. Turn Capture off under Screen Recording if it is on, press `⌘⇧2` and turn it
   on. Capture relaunches by itself, and the next capture shows your windows and
   not only the wallpaper.
3. In that capture, click with Text and type, cover something with Redact, copy
   and paste into another app. The words are there and the cover is solid.
4. With a second display of another sharpness, press `⌘⇧2`. Each frozen screen
   fits exactly, and a region from each is sharp.
5. Right after publishing, put 0.1.1 back and choose **Check for updates…**. It
   offers 0.2.1, restarts as 0.2.1 and keeps your shortcut and folder.

With such a computer at hand:

6. Windows: download and run the installer. Windows may warn about an unknown
   publisher; after that Capture installs, captures and pastes.
7. Linux with Wayland, on GNOME and on KDE: bind the command the first window
   names and press it. The desktop asks once about screenshots, then Capture
   captures.

### What can wait

Unit tests cover the decisions and the texts, and saving was tried on a full disk
image on macOS. None of these loses a picture:

- Fill the disk. **Save**, **Save as…** over an old picture and **Export
  attachment** say there is no space, and the old picture still opens.
- Save to an SMB share with **Save as…**, over an old file too, and with
  Auto-Save.
- Unplug a display during a selection. `Esc` still ends it and the next capture
  works.
- Windows: capture while Windows asks for administrator permission. Capture says
  why it could not and works again afterwards.
- Linux, on a desktop without tray icons: start Capture a second time. It
  captures.

### Historical release checks

Proven on the owner's Apple Silicon Mac: capture, overlay placement,
permission recovery, editor tools, settings, real close, menu-bar mode,
signed local build. In CI: all four platform builds and the release feed.

The 0.2.1 dialogs for updating a translocated copy, keeping a capture before
an update, a move or a relaunch, and a failed rollback have unit tests for
their decisions and text. None has been seen in a signed build with Gatekeeper
on, or on Windows or Linux. Check there that Return, Escape and the close
button all keep the capture.

The turns between selections and installs, the refusal of overlapping
attempts and the restart offered after Later are also covered by unit tests
only. On an isolated host, accept an update and keep a selection open past the
end of the download. Check that no dialog appears until it ends, and that
Later keeps the new capture. Close an overlay with Alt+F4 on Windows and take
another capture.

Wayland is the least certain (portal capture, and no capture shortcut): nobody
has run it there.

Proven September 5: an isolated 0.1.0 fixture accepted a signed localhost update
to 0.1.1 and rejected a tampered archive. The final Apple Silicon candidate is
Developer ID signed, notarized, stapled and accepted by Gatekeeper. These checks
do not establish public-feed delivery, Intel notarization or installer runtime.
Launch at login, notifications and the move-to-Applications offer remain manual
gates. See the dated change-set receipt for exact provenance.

## Next steps, in order

1. Published v0.1.1 is the current release. Both macOS updater apps and DMGs
   are notarized/stapled; all four CI jobs passed. Unauthenticated public feed
   and all seven unique updater downloads have verified signatures and hashes.
   An installed-app public-feed upgrade remains distinct from delivery checks.
2. Run the checks under [What needs a person](#what-needs-a-person). Then verify
   mixed-DPI on Windows and Linux, and attachment import.
3. Verify public-feed upgrade and cancellation/refusal, plus remaining macOS
   screen-selection and system-integration behavior in an isolated fixture.
4. Then the roadmap the product was started for, roughly in this order:
   window and full-screen capture; the MCP server and CLI mirror; the
   structured sidecar and model-ready output profile; accessibility-tree
   capture with numbered markers; automatic redaction before handoff; an event stream;
   recording; uploaders with ShareX `.sxcu` compatibility. The first-party
   upload destination question from ADR 0016 (Worker or Compose service on
   the VPS) comes back with the uploaders.

## Traps worth knowing before touching anything

- pnpm 11 ignores `package.json`'s `pnpm` field; build-script approval is
  `allowBuilds` in `pnpm-workspace.yaml`. Deck still uses the old field.
- `tauri build` needs `TAURI_SIGNING_PRIVATE_KEY` as the key *contents* and
  `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` set even when empty; the `_PATH`
  variant is advertised and ignored, and an unset password makes the CLI
  prompt and die without a TTY.
- The Linux CI job needs Ubuntu 24.04 (xcap's PipeWire bindings) and the
  Mesa and Wayland dev packages; the workflow's `apt-get` line is the
  authoritative list.
- Plugin builder methods that exist on one platform only (`macos_launcher`)
  must sit behind `cfg` or the Windows job fails to compile.
- macOS returns a wallpaper-only image, not an error, without the Screen
  Recording grant.
- A previous build's default can be persisted into the user's settings file
  by the editor's preference writes. Changing a default does not change an
  existing file; check the JSON when behaviour looks stale.

## Portable updater archive acceptance

Both downloaded final archives contain no AppleDouble sidecars. Test portable
extraction with Python 3.13 or later; macOS tar alone can merge sidecars and hide
a broken archive. Set ARCHIVE to the downloaded tar and EXTRACTED to a fresh
local temporary directory, then run:

```sh
python3.13 - "$ARCHIVE" "$EXTRACTED" <<'PY'
import pathlib, sys, tarfile
with tarfile.open(sys.argv[1]) as archive:
    assert not any(pathlib.PurePosixPath(m.name).name.startswith("._") for m in archive.getmembers())
    archive.extractall(sys.argv[2], filter="data")
PY
codesign --verify --deep --strict "$EXTRACTED/Axio Capture.app"
xcrun stapler validate "$EXTRACTED/Axio Capture.app"
spctl --assess --type execute "$EXTRACTED/Axio Capture.app"
```

Repeat for both architectures and independently verify each updater signature.
The September 5 receipt records the downloaded checks, asset hashes and preserved
feed entries. Repacking always requires a fresh updater signature.

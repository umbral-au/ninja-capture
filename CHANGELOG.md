# Changelog

## 0.2.1 (unreleased)

- The Text tool works with a mouse. Clicking the picture opened the text
  field and closed it again at once.
- Windows and Linux: Capture starts when other programs already use its
  shortcut and the default one. Earlier versions quit without a message.
  Capture now says so, offers Settings and can be used from the tray until
  you choose another shortcut. Saving Settings tries the old one again, and
  the first window names only a shortcut that works.
- The first time you start Capture, a window says how to take a capture. On
  Linux with Wayland, where the shortcut does not work, it names the command
  to add to your system's keyboard settings.
- macOS: opening Capture again while it runs shows the editor. Without a
  capture, nothing happened before.
- A display that cannot be read no longer stops captures on the others.
- A full disk no longer damages the file you chose to replace with **Save
  as…**, and exporting an attachment works again once there is space.
- macOS: saving to a network drive that cannot confirm a finished write no
  longer fails.
- Linux with Wayland: refusing the desktop's question about screenshots no
  longer brings up the same question for every other display.
- Captures now stay on a **shelf** until you have used them. Take several in
  a row, then copy, save, pin, remove or reopen each one with its marks still
  editable. Open it from the tray or with `--shelf`. It holds 12 captures or
  256 MB, only in memory. A copied or saved capture leaves after 8 hours or
  when room is needed. One you have not used is never pushed out: Capture
  tells you the shelf is full before it freezes the screen.
- The shelf can have its own shortcut. Set it in Settings; there is none
  until you do.
- macOS: turn on **Show the shelf at the notch** for a small tab that counts
  your captures and opens the shelf. Without a notch it sits under the menu
  bar. It is off until you turn it on, never takes the focus while you type
  and hides during a capture.
- macOS: the shelf can keep a **clipboard history**. It is off until you turn
  it on in Settings. It holds 50 pieces of text for up to 8 hours, only in
  memory, and copies them back without pasting. It skips what an app marks
  private, copies made while an app you list is in front, and text that looks
  like a password, key, sign-in code or card number. It can miss a secret that
  looks like ordinary text.
  Pause it, clear it or turn it off at any time; turning it off deletes
  everything it held.
- The editor opens beside the area you captured, with the five most used
  tools in view and the rest under **More**. **Keep** closes it and leaves
  the capture on the shelf.
- A region can be chosen without a pointer: an arrow key places a frame,
  arrows move it, Shift resizes it and Return captures.
- Marks can be placed without a pointer: choose a tool, press Return on the
  picture, move with the arrows, resize with Shift and press Return again.
- Before a picture leaves, Capture checks that every Redact mark is solid in
  it. If one is not, nothing is copied or saved and your marks stay.
- If you cover something after copying or saving, the editor says which copy
  still shows it. Undoing a cover says so too.
- **Quit** in the tray and on the Mac menu bar warns when you have captures
  that are not copied or saved, or that you pinned. On Linux it also warns
  about the last one you copied but did not save, because the clipboard can
  lose it when Capture ends. Quit in the Dock menu and
  the app switcher does not warn yet.
- A capture that cannot be copied or saved straight away stays on the shelf
  and a message says why. If only one of the two failed, the message says
  which, and **Quit** still warns about the capture.
- macOS: Move to Applications no longer removes the installed copy when
  the move fails. The new copy is completed first and then swapped in. A
  copy that macOS runs from a quarantine location is recognised as
  installed and is not offered the move. If the previous copy cannot be put
  back, the message says where it is and how to recover it.
- Updates no longer discard an open capture silently. Capture downloads the
  update first. If you have a capture open by then, it warns you before
  installing. Later is the default and installs nothing.
- Updates and moves no longer interrupt a region selection. They wait until
  you finish or cancel it, then ask about the new capture. The shortcut does
  nothing while a new version is being put in place.
- Only one update, move or relaunch runs at a time. Checking for updates
  during another one says so.
- If you keep a capture open after an update or a move has finished,
  **Check for updates…** offers the restart. It no longer downloads and
  installs the same version again.
- macOS: Move to Applications gives the same warning before it moves.
- macOS: a copy that macOS runs from a quarantine location cannot update
  itself. Capture now says so and explains how to reinstall in Finder. It
  no longer offers an update that would fail. If you have a capture open,
  it reminds you to copy or save it before you quit.
- macOS: after you turn on Screen Recording, Capture now notices and
  relaunches. Earlier versions kept waiting, and the next capture could
  reset the permission you had just given. The prompt also says how to
  restart by hand, and to save an open capture before you do.
- macOS: if you have a capture open, the relaunch warns that it will be
  discarded and offers Later.
- macOS: when Capture cannot check the Screen Recording permission, it asks
  without resetting a permission you may already have given.

## 0.2.0 (unreleased)

- Cover sensitive details with Redact (D). The solid mask replaces the
  covered pixels in exported images. Blur (B) still pixelates. Choose
  Open the editor before capturing to avoid copying or saving the original.
- Copy, Save, Save As and Export attachment wait until you finish drawing.
  Release the pointer, check the mark, then export.
- Reopen the editor from the tray to resume your draft, including undo
  and redo. The original image stays in memory until you replace it or quit.
- Moving between displays refits the preview and keeps unfinished text
  in place. On macOS, closing the editor or cancelling a selection returns
  keyboard focus to the previous window.
- Save keeps both files when names collide. Save As can still replace
  the file you choose. Capture checks file names after expanding tokens
  and restores your previous shortcut if saving settings fails.

## 0.1.1 (2026-09-05)

- Export an annotated PNG and a JSON attachment manifest for handoff.
- Resume scheduled update checks when automatic updates are enabled again.
- Added frontend tests and release version checks. See the
  [release verification](docs/change-set-2026-09-05.md#public-release-verification).

- New app icon: the Axio family mark, the slate tile with the selection
  corners and a mint point, replacing the off-palette violet. Source of truth
  is `tools/brand/marks/capture.svg` in the Axio workspace; `icons/source.svg`
  is its copy. The menu-bar template is unchanged.

## 0.1.0 (2026-09-02)

First release.

- Region capture from a hotkey (`Ctrl+Shift+2`, `⌘⇧2`), the tray, or a second
  launch; one overlay per monitor.
- Editor: arrow, line, rectangle, ellipse, pen, highlighter, text, numbered
  steps, blur; undo and redo; copy, save, save as.
- Settings: after-capture action, close on copy or save, save folder,
  file-name pattern with date, size, random and counter tokens, shortcut,
  launch at login, notifications, Dock icon mode, automatic update checks.
- Self-updating from signed GitHub Releases; a tagged release builds macOS
  (Apple Silicon and Intel), Windows and Linux.
- macOS: recovers a missing or stale Screen Recording grant around the one
  toggle the system reserves for the user; offers to move itself into
  `/Applications`; runs as a menu-bar app.

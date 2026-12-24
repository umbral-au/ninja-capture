# Changelog

## 0.2.1

The first update since 0.1.1. Version 0.2.0 was never published; its changes
are in this one.

### New

- **Shelf.** Captures stay on a shelf until you have used them. Take several
  in a row, then copy, save, pin, remove or reopen each one with its marks
  still editable. Open it from the tray, with `--shelf`, or with a shortcut
  you choose in Settings. It holds 12 captures or 256 MB, only in memory. One
  you have not used is never pushed out: Capture tells you the shelf is full
  before it freezes the screen. A copied or saved one leaves after 8 hours, or
  sooner when room is needed.
- **Redact (D)** covers details with a solid mask that replaces the pixels in
  the finished picture. Before a picture leaves, Capture checks that every
  mask is solid in it. If one is not, nothing is copied or saved and your
  marks stay. If you cover something after copying or saving, the editor says
  which copy still shows it. Choose **Open the editor** under **After a
  capture** first: the other choices can copy or save the original at once.
- **Capture and mark without a mouse.** An arrow key places a frame, arrows
  move it, Shift resizes it and Return captures. In the editor, choose a tool
  and press Return on the picture to do the same with a mark.
- **A first window** says how to take a capture. On Linux with Wayland, where
  the shortcut does not work, it names the command to add to your system's
  keyboard settings.
- The editor opens beside the area you captured, with the five most used tools
  in view and the rest under **More**. **Keep** closes it and leaves the
  capture on the shelf.
- macOS: **Show the shelf at the notch** is a small tab that counts your
  captures and opens the shelf. Without a notch it sits under the menu bar. It
  is off until you turn it on.
- macOS: the shelf can keep a **clipboard history**. It is off until you turn
  it on. It holds 50 pieces of text for up to 8 hours, only in memory. It skips
  what an app marks private, what you copy while an app you list is in front,
  and text that looks like a password, key, sign-in code or card number. It can
  miss a secret that looks like ordinary text. Pause or clear it at any time;
  turning it off deletes everything it held.

### Fixed

- The Text tool works with a mouse. In 0.1.1, clicking the picture opened the
  text field and closed it again at once.
- Windows and Linux: Capture starts when other programs already use its
  shortcut and the default one. 0.1.1 quit without a message. Capture now says
  so, offers Settings and works from the tray until you choose another
  shortcut.
- A display that cannot be read no longer stops captures on the others.
- Moving the editor between displays refits the picture and keeps unfinished
  text in place.
- Copy, Save, Save as and Export attachment wait until you finish drawing.
- Save keeps both files when two names are the same. **Save as…** can still
  replace the file you choose, and a full disk no longer damages that file.
- Your shortcut comes back if saving Settings fails.
- macOS: after you turn on Screen Recording, Capture notices and relaunches.
  Before, the next capture could reset the permission you had just given.
- macOS: Move to Applications no longer removes the installed copy when the
  move fails.
- macOS: saving works on a network drive that cannot confirm a finished write.
- macOS: opening Capture again while it runs shows the editor. Closing the
  editor or cancelling a capture returns you to the window you were using.
- Linux on X11: Escape cancels a capture straight away. In 0.1.1, with some
  window managers, it did nothing until you clicked the frozen screen.
- Linux with Wayland: refusing the desktop's question about screenshots no
  longer brings up the same question for every other display.

### Your captures are safer

- An update, a move to Applications or a relaunch warns you before it closes a
  capture you have not used. **Later** is the default. None of them interrupts
  a region selection, and only one runs at a time.
- **Quit** in the tray and on the Mac menu bar warns too. On Linux it also
  warns about the last picture you copied but did not save, because the
  clipboard can lose it when Capture ends. Quit in the Dock menu and the app
  switcher does not warn yet.
- A capture that cannot be copied or saved straight away stays on the shelf,
  and a message says why.

### Good to know

- macOS: a copy that macOS runs from a temporary, read-only place cannot update
  itself. Capture now says so and explains how to reinstall it in Finder.
- Linux with Wayland: nobody has tried this version there yet. The capture
  shortcut does not work there, so add one in your system's keyboard settings
  that runs `axio-capture --capture`.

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

# Changelog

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

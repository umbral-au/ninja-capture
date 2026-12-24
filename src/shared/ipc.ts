import { invoke } from "@tauri-apps/api/core";
import { getCurrentWindow } from "@tauri-apps/api/window";

export interface AppInfo {
  version: string;
  /** The one that works now. */
  shortcut: string | null;
  save_dir: string;
  default_save_dir: string;
  settings_path: string;
  /** The command to bind in the desktop's settings, where the shortcut cannot work. */
  wayland_command: string | null;
}

export type AfterCapture = "edit" | "copy" | "save" | "copy-save";

export interface EditorPrefs {
  tool: string;
  color: string;
  width: number;
}

export interface Settings {
  after_capture: AfterCapture;
  close_on_copy: boolean;
  close_on_save: boolean;
  save_dir: string | null;
  file_pattern: string;
  shortcut: string;
  launch_at_login: boolean;
  notify: boolean;
  dock_icon: "always" | "while-editor-open" | "never";
  check_updates: boolean;
  skip_move_prompt: boolean;
  editor: EditorPrefs;
}

export interface ExportResult {
  action: "copy" | "save" | "save-as" | "handoff" | "reveal" | "cancelled";
  /** What to show: the file, or the manifest of an attachment. */
  path: string | null;
  /** The file that holds the picture. */
  picture: string | null;
  close?: boolean;
}

export type ExportAction = "copy" | "save" | "save-as" | "handoff" | "reveal";

/** Fetch PNG bytes from a command that answers with a raw body. */
export async function fetchBitmap(
  command: string,
  args?: Record<string, unknown>,
): Promise<ImageBitmap> {
  const bytes = await invoke<ArrayBuffer>(command, args);
  const blob = new Blob([bytes], { type: "image/png" });
  return createImageBitmap(blob);
}

export function appInfo(): Promise<AppInfo> {
  return invoke<AppInfo>("app_info");
}

export function getSettings(): Promise<Settings> {
  return invoke<Settings>("get_settings");
}

/** Rejects with a human-readable message when a value is invalid. */
export function setSettings(settings: Settings): Promise<Settings> {
  return invoke<Settings>("set_settings", { settings });
}

/** Kept in its own file, because older versions reject what they do not know. */
export interface Toolkit {
  schema: number;
  shelf_shortcut: string | null;
  island: boolean;
  clipboard: boolean;
  clipboard_paused: boolean;
  clipboard_skip: string[];
}

export function getToolkit(): Promise<Toolkit> {
  return invoke<Toolkit>("get_toolkit");
}

/** Rejects with a human-readable message when the shortcut is refused. */
export function setToolkit(toolkit: Toolkit): Promise<Toolkit> {
  return invoke<Toolkit>("set_toolkit", { toolkit });
}

/** Rejects with a message when the pattern is invalid. */
export function previewFileName(pattern: string): Promise<string> {
  return invoke<string>("preview_file_name", { pattern });
}

export function namingTokens(): Promise<[string, string][]> {
  return invoke<[string, string][]>("naming_tokens");
}

export function pickSaveDir(): Promise<string | null> {
  return invoke<string | null>("pick_save_dir");
}

export function startCapture(): Promise<void> {
  return invoke("start_capture");
}

/** Copies of a capture that already left, so a later cover can say they lack it. */
export interface Exports {
  clipboard: boolean;
  files: string[];
}

export interface EditorDraft {
  id: number;
  draft: string | null;
  exports: Exports;
}

export function editorDraft(): Promise<EditorDraft | null> {
  return invoke("editor_draft");
}

/** Tell Rust about the marks after every change, without their picture. */
export function updateDraft(captureId: number, draft: string | null): Promise<void> {
  return invoke("update_draft", { captureId, draft });
}

export function onEditorClose(close: () => Promise<void>) {
  return getCurrentWindow().onCloseRequested((event) => {
    event.preventDefault();
    return close();
  });
}

/** `keep` holds on to a capture nobody has marked, copied or saved. */
export function closeEditor(
  captureId: number | null,
  draft: string | null,
  keep: boolean,
): Promise<void> {
  return invoke("close_editor", { captureId, draft, keep });
}

export function overlayShow(): Promise<void> {
  return invoke("overlay_show");
}

export function overlayCancel(): Promise<void> {
  return invoke("overlay_cancel");
}

/** Move the keyboard to the next display. */
export function overlayNext(): Promise<void> {
  return invoke("overlay_next");
}

export function overlayConfirm(selection: {
  monitor: number;
  x: number;
  y: number;
  width: number;
  height: number;
  viewWidth: number;
  viewHeight: number;
}): Promise<void> {
  return invoke("overlay_confirm", selection);
}

/**
 * The marks and the picture made from them as one message, so Rust can check
 * every cover: a 32-bit big-endian length, the marks, then the PNG.
 */
async function framed(png: Blob, draft: string | null): Promise<Uint8Array> {
  const marks = new TextEncoder().encode(draft ?? "");
  const picture = new Uint8Array(await png.arrayBuffer());
  const bytes = new Uint8Array(4 + marks.length + picture.length);
  new DataView(bytes.buffer).setUint32(0, marks.length);
  bytes.set(marks, 4);
  bytes.set(picture, 4 + marks.length);
  return bytes;
}

/** Hand the finished picture out, once Rust has checked its covers. */
export async function exportPng(
  png: Blob,
  action: ExportAction,
  captureId: number,
  draft: string | null,
): Promise<ExportResult> {
  return invoke<ExportResult>("export_png", await framed(png, draft), {
    headers: { "x-axio-action": action, "x-axio-capture": String(captureId) },
  });
}

/** Leave the marks and their finished picture on the shelf. */
export async function keepCapture(
  png: Blob,
  captureId: number,
  draft: string | null,
): Promise<void> {
  return invoke("keep_capture", await framed(png, draft), {
    headers: { "x-axio-capture": String(captureId) },
  });
}

/** Actions without a body reuse the same command with an empty marker byte. */
export function exportAction(action: ExportAction): Promise<ExportResult> {
  return invoke<ExportResult>("export_png", new Uint8Array([0]), {
    headers: { "x-axio-action": action },
  });
}

/** What the shelf may know about a capture: counts and times, not its marks. */
export interface Card {
  id: number;
  /** Changes with the finished picture. */
  revision: number;
  taken: number;
  width: number;
  height: number;
  marks: number;
  covers: number;
  /** Whether there is a finished picture to show, copy or save. */
  ready: boolean;
  used: boolean;
  pinned: boolean;
  /** In the editor now. */
  open: boolean;
  /** When it leaves by itself, or null while it stays. */
  leaves: number | null;
}

export function shelfList(): Promise<Card[]> {
  return invoke("shelf_list");
}

/** The finished picture, small. */
export async function shelfThumbnail(id: number): Promise<Blob> {
  return new Blob([await invoke<ArrayBuffer>("shelf_thumbnail", { id })], { type: "image/png" });
}

/** Resolves to whether the shelf should close. */
export function shelfCopy(id: number): Promise<boolean> {
  return invoke("shelf_copy", { id });
}

/** Resolves to the path it was saved under. */
export function shelfSave(id: number): Promise<string> {
  return invoke("shelf_save", { id });
}

export function shelfEdit(id: number): Promise<void> {
  return invoke("shelf_edit", { id });
}

export function shelfPin(id: number): Promise<void> {
  return invoke("shelf_pin", { id });
}

export function shelfRemove(id: number): Promise<void> {
  return invoke("shelf_remove", { id });
}

export function shelfClear(): Promise<void> {
  return invoke("shelf_clear");
}

export function shelfClose(): Promise<void> {
  return invoke("shelf_close");
}

export interface IslandCounts {
  captures: number;
  /** Neither copied nor saved. */
  waiting: number;
}

export function islandCounts(): Promise<IslandCounts> {
  return invoke("island_counts");
}

export function islandOpen(): Promise<void> {
  return invoke("island_open");
}

/** Why something copied was not kept. */
export type ClipSkip = "blocked" | "private" | "remote" | "app" | "not-text" | "too-long" | "secret";

export interface ClipLine {
  id: number;
  /** The beginning of it. */
  text: string;
  /** How many characters are not in `text`. */
  more: number;
  /** The app in front when it was copied, which is a guess. */
  app: string | null;
  copied: number;
  /** When it leaves by itself, or null while it is pinned. */
  leaves: number | null;
  pinned: boolean;
}

export interface Clips {
  state: "off" | "paused" | "on";
  skipped: number;
  last: ClipSkip | null;
  /** Newest first. */
  lines: ClipLine[];
}

export function clipsList(): Promise<Clips> {
  return invoke("clips_list");
}

/** Put it back on the clipboard. Resolves to whether the shelf should close. */
export function clipsCopy(id: number): Promise<boolean> {
  return invoke("clips_copy", { id });
}

export function clipsPin(id: number): Promise<void> {
  return invoke("clips_pin", { id });
}

export function clipsRemove(id: number): Promise<void> {
  return invoke("clips_remove", { id });
}

export function clipsClear(pins: boolean): Promise<void> {
  return invoke("clips_clear", { pins });
}

export function clipsPause(paused: boolean): Promise<void> {
  return invoke("clips_pause", { paused });
}

/** Keep nothing more from the app this one came from. Resolves to its name. */
export function clipsExclude(id: number): Promise<string> {
  return invoke("clips_exclude", { id });
}

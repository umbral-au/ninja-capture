// @vitest-environment jsdom
import html from "../index.html?raw";
import { beforeEach, expect, test, vi } from "vitest";
import * as ipc from "../src/shared/ipc";

vi.mock("@tauri-apps/api/event", () => ({ listen: async () => () => {} }));
vi.mock("../src/shared/ipc", () => ({
  appInfo: vi.fn(), exportAction: vi.fn(), exportPng: vi.fn(), fetchBitmap: vi.fn(),
  getSettings: vi.fn(), namingTokens: async () => [], pickSaveDir: vi.fn(),
  getToolkit: vi.fn(), setToolkit: vi.fn(),
  previewFileName: vi.fn(), setSettings: vi.fn(), startCapture: vi.fn(),
  editorDraft: async () => null, closeEditor: vi.fn(), onEditorClose: vi.fn(),
}));

const element = (id: string) => document.getElementById(id)!;
function shown(): string {
  const page = element("empty").cloneNode(true) as HTMLElement;
  page.querySelectorAll("[hidden]").forEach((part) => part.remove());
  return [...page.querySelectorAll("p")].map((line) => line.textContent).join("\n");
}
const info = (shortcut: string | null, wayland_command: string | null = null) => ({
  version: "0.2.1", shortcut, save_dir: "/captures", default_save_dir: "/captures",
  settings_path: "/fixture/settings.json", wayland_command,
});

/** The first window someone sees: the editor without a capture. */
async function open(
  platform: string, wayland_command: string | null, shortcut: string | null = "CmdOrCtrl+Shift+2",
): Promise<void> {
  vi.stubGlobal("navigator", { platform });
  vi.mocked(ipc.appInfo).mockResolvedValue(info(shortcut, wayland_command));
  await import("../src/editor/main");
  await vi.waitFor(() => expect(element("settings-path").textContent).toContain("/fixture"));
}

beforeEach(() => {
  vi.resetModules();
  vi.stubGlobal("matchMedia", () => new EventTarget());
  document.documentElement.innerHTML = html;
  vi.spyOn(HTMLCanvasElement.prototype, "getContext").mockReturnValue({} as never);
  vi.mocked(ipc.getSettings).mockResolvedValue({
    after_capture: "edit", close_on_copy: true, close_on_save: false, save_dir: null,
    file_pattern: "capture", shortcut: "CmdOrCtrl+Shift+2", launch_at_login: false,
    notify: true, dock_icon: "never", check_updates: true, skip_move_prompt: false,
    editor: { tool: "arrow", color: "#ff3b30", width: 4 },
  });
});

test.each([
  ["Win32", "Press Ctrl+Shift+2 or use the tray icon"],
  ["MacIntel", "Press ⌘⇧2 or use the menu bar icon"],
])("the first window says how to capture on %s", async (platform, how) => {
  await open(platform, null);
  expect(shown()).toContain(how);
  expect(shown()).toContain("keeps running");
  expect(shown()).not.toContain("Wayland");
});

test("a shortcut that does not work is not named until it does", async () => {
  await open("Win32", null, null);
  expect(shown()).toContain("Use the tray icon to capture");
  expect(shown()).not.toContain("Press");
  vi.mocked(ipc.setSettings).mockImplementation(async (settings) => settings);
  vi.mocked(ipc.appInfo).mockResolvedValue(info("CmdOrCtrl+Shift+2"));
  (element("settings-form") as HTMLFormElement).requestSubmit();
  await vi.waitFor(() => expect(shown()).toContain("Press Ctrl+Shift+2 or use the tray icon"));
});

test("on Wayland it names the command instead of a shortcut that does nothing", async () => {
  await open("Linux x86_64", "axio-capture --capture");
  expect(shown()).toContain("runs axio-capture --capture");
  expect(shown()).not.toContain("Ctrl+Shift+2");
});

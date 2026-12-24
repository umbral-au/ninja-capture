// @vitest-environment jsdom
import html from "../index.html?raw";
import { beforeAll, beforeEach, describe, expect, test, vi } from "vitest";
import * as ipc from "../src/shared/ipc";

let reload: () => Promise<void>;
let requestClose: () => Promise<void>;
vi.mock("@tauri-apps/api/event", () => ({
  listen: async (name: string, handler: () => Promise<void>) => {
    if (name === "capture-new") reload = handler;
    return () => {};
  },
}));
vi.mock("../src/shared/ipc", () => ({
  appInfo: vi.fn(), exportAction: vi.fn(), exportPng: vi.fn(), fetchBitmap: vi.fn(),
  getSettings: vi.fn(), namingTokens: vi.fn(), pickSaveDir: vi.fn(),
  previewFileName: vi.fn(), setSettings: vi.fn(), startCapture: vi.fn(),
  editorDraft: vi.fn(), closeEditor: vi.fn(), onEditorClose: vi.fn(),
  updateDraft: vi.fn(), keepCapture: vi.fn(), getToolkit: vi.fn(), setToolkit: vi.fn(),
}));
const toolkit: ipc.Toolkit = {
  schema: 1, shelf_shortcut: null, island: false, clipboard: false, clipboard_paused: false,
  clipboard_skip: ["Passwords"],
};
const settings: ipc.Settings = {
  after_capture: "edit", close_on_copy: true, close_on_save: false, save_dir: null,
  file_pattern: "capture-%datetime%", shortcut: "Alt+F9", launch_at_login: false,
  notify: false, dock_icon: "never", check_updates: true, skip_move_prompt: true,
  editor: { tool: "arrow", color: "#ff3b30", width: 4 },
};
const element = <T extends HTMLElement>(id: string) => document.getElementById(id) as T;
const status = () => element("status-text").textContent;
const click = (id: string) => element(id).click();
const nothingLeft = { clipboard: false, files: [] };
const resolutions = new Map<string, EventTarget>();
function moveToScale(scale: number) {
  const old = resolutions.get(`(resolution: ${window.devicePixelRatio}dppx)`);
  vi.stubGlobal("devicePixelRatio", scale);
  old?.dispatchEvent(new Event("change"));
}
const context = {
  setTransform: vi.fn(), clearRect: vi.fn(), drawImage: vi.fn(), save: vi.fn(), restore: vi.fn(),
  strokeRect: vi.fn(), setLineDash: vi.fn(), fillStyle: "", fillRect: vi.fn(),
  strokeText: vi.fn(), fillText: vi.fn(),
};
beforeAll(async () => {
  vi.stubGlobal("matchMedia", (query: string) => {
    const events = new EventTarget();
    resolutions.set(query, events);
    return events;
  });
  vi.mocked(ipc.editorDraft).mockResolvedValue({ id: 1, draft: null, exports: nothingLeft });
  vi.mocked(ipc.onEditorClose).mockImplementation(async (handler) => {
    requestClose = handler;
    return () => {};
  });
  document.documentElement.innerHTML = html;
  vi.spyOn(HTMLCanvasElement.prototype, "getContext").mockReturnValue(context as never);
  vi.spyOn(HTMLCanvasElement.prototype, "toBlob").mockImplementation(callback => callback(new Blob(["fixture png"], { type: "image/png" })));
  vi.mocked(ipc.fetchBitmap).mockResolvedValue({ width: 128, height: 128, close: vi.fn() } as unknown as ImageBitmap);
  vi.mocked(ipc.getSettings).mockResolvedValue(settings);
  vi.mocked(ipc.setSettings).mockResolvedValue(settings);
  vi.mocked(ipc.getToolkit).mockResolvedValue(toolkit);
  vi.mocked(ipc.setToolkit).mockResolvedValue(toolkit);
  vi.mocked(ipc.appInfo).mockResolvedValue({ version: "0.2.0", shortcut: "Alt+F9", save_dir: "/captures", default_save_dir: "/captures", settings_path: "/fixture/settings.json", wayland_command: null });
  vi.mocked(ipc.namingTokens).mockResolvedValue([]);
  vi.mocked(ipc.previewFileName).mockResolvedValue("/captures/example.png");
  await import("../src/editor/main");
  await vi.waitFor(() => expect(status()).toBe("Captured"));
  await vi.waitFor(() => expect(ipc.setSettings).toHaveBeenCalled());
});
beforeEach(() => { vi.mocked(ipc.exportPng).mockReset(); vi.mocked(ipc.setSettings).mockReset().mockResolvedValue(settings); vi.mocked(ipc.exportAction).mockClear(); });

test("attachment result renders a literal path and reveal uses the native action", async () => {
  const path = '/captures/<img src=x onerror=alert(1)>.axio-capture.json';
  vi.mocked(ipc.exportPng).mockResolvedValue({ action: "handoff", path, picture: "/captures/one.png" });
  click("handoff");
  await vi.waitFor(() => expect(status()).toContain("Attachment ready"));
  expect(ipc.exportPng).toHaveBeenCalledWith(expect.any(Blob), "handoff", 1, null);
  expect(element("status-text").querySelector("img")).toBeNull();
  const link = element("status-text").querySelector("a")!;
  expect(link.textContent).toBe(` ${path}`); link.click();
  expect(ipc.exportAction).toHaveBeenCalledExactlyOnceWith("reveal");
});

test("an in-flight export suppresses duplicate actions and unlocks after failure", async () => {
  let reject!: (error: Error) => void;
  vi.mocked(ipc.exportPng).mockReturnValue(new Promise((_resolve, fail) => { reject = fail; }));
  click("save"); click("handoff");
  await vi.waitFor(() => expect(ipc.exportPng).toHaveBeenCalledTimes(1));
  reject(new Error("Disk full"));
  await vi.waitFor(() => expect(status()).toBe("Failed: Error: Disk full"));
  vi.mocked(ipc.exportPng).mockResolvedValue({ action: "copy", path: null, picture: null }); click("copy");
  await vi.waitFor(() => expect(status()).toBe("Copied to clipboard"));
  expect(ipc.exportPng).toHaveBeenCalledTimes(2);
});

test("cancelled save does not present a success path", async () => {
  vi.mocked(ipc.exportPng).mockResolvedValue({ action: "cancelled", path: null, picture: null }); click("save-as");
  await vi.waitFor(() => expect(status()).toBe("Save cancelled"));
  expect(element("status-text").querySelector("a")).toBeNull();
});

test("cancelled settings are not persisted; rejected settings stay editable", async () => {
  click("open-settings");
  const form = element<HTMLFormElement>("settings-form");
  const shortcut = form.elements.namedItem("shortcut") as HTMLInputElement;
  shortcut.value = "invalid"; click("settings-cancel");
  expect(ipc.setSettings).not.toHaveBeenCalled(); expect(element("settings").hidden).toBe(true);
  click("open-settings"); expect(shortcut.value).toBe("Alt+F9");
  vi.mocked(ipc.setSettings).mockRejectedValueOnce(new Error("Shortcut unavailable"));
  form.dispatchEvent(new Event("submit", { bubbles: true, cancelable: true }));
  await vi.waitFor(() => expect(element("settings-error").textContent).toContain("Shortcut unavailable"));
  expect(element("settings").hidden).toBe(false);
  vi.mocked(ipc.setSettings).mockResolvedValue(settings);
  form.dispatchEvent(new Event("submit", { bubbles: true, cancelable: true }));
  await vi.waitFor(() => expect(status()).toBe("Settings saved"));
  expect(element("settings").hidden).toBe(true);
  expect(ipc.setSettings).toHaveBeenLastCalledWith(expect.objectContaining({ skip_move_prompt: true, check_updates: true }));
});

describe("shelf settings", () => {
  const form = () => element<HTMLFormElement>("settings-form");
  const input = (name: string) => form().elements.namedItem(name) as HTMLInputElement;
  const submit = () => form().dispatchEvent(new Event("submit", { bubbles: true, cancelable: true }));
  beforeEach(async () => {
    vi.mocked(ipc.getToolkit).mockReset().mockResolvedValue(toolkit);
    vi.mocked(ipc.setToolkit).mockReset().mockResolvedValue(toolkit);
    click("settings-cancel");
    click("open-settings");
    await vi.waitFor(() => expect(element<HTMLFieldSetElement>("toolkit").disabled).toBe(false));
  });

  test("they are saved apart from the settings older versions read", async () => {
    expect(input("shelf_shortcut").value).toBe("");
    expect(input("island").checked).toBe(false);
    input("shelf_shortcut").value = " Alt+F8 ";
    input("island").checked = true;
    submit();
    await vi.waitFor(() => expect(element("settings").hidden).toBe(true));
    expect(ipc.setToolkit).toHaveBeenCalledExactlyOnceWith({ ...toolkit, shelf_shortcut: "Alt+F8", island: true });
    expect(Object.keys(vi.mocked(ipc.setSettings).mock.lastCall![0])).toEqual(Object.keys(settings));
  });

  test("what changed elsewhere while the panel was open is kept", async () => {
    vi.mocked(ipc.getToolkit).mockResolvedValue({ ...toolkit, clipboard_paused: true });
    submit();
    await vi.waitFor(() => expect(ipc.setToolkit).toHaveBeenCalledWith({ ...toolkit, clipboard_paused: true }));
  });

  test("clipboard history is off until it is ticked, with its limits beside it", async () => {
    expect(input("clipboard").checked).toBe(false);
    expect(input("clipboard_skip").value).toBe("Passwords");
    expect(element("clipboard-help").textContent).toContain("can miss");
    input("clipboard").checked = true;
    input("clipboard_skip").value = "Passwords\n Mail \n\n";
    submit();
    await vi.waitFor(() => expect(ipc.setToolkit).toHaveBeenCalledExactlyOnceWith(
      { ...toolkit, clipboard: true, clipboard_skip: ["Passwords", "Mail"] },
    ));
  });

  test("an app excluded on the shelf stays excluded when other settings are saved", async () => {
    vi.mocked(ipc.getToolkit).mockResolvedValue({ ...toolkit, clipboard_skip: ["Passwords", "Notes"] });
    input("island").checked = true;
    submit();
    await vi.waitFor(() => expect(ipc.setToolkit).toHaveBeenCalledExactlyOnceWith(
      { ...toolkit, island: true, clipboard_skip: ["Passwords", "Notes"] },
    ));
  });

  test("an app excluded on the shelf stays excluded when the list was edited here too", async () => {
    vi.mocked(ipc.getToolkit).mockResolvedValue({ ...toolkit, clipboard_skip: ["Passwords", "Notes"] });
    input("clipboard_skip").value = "Mail";
    submit();
    await vi.waitFor(() => expect(ipc.setToolkit).toHaveBeenCalledExactlyOnceWith(
      { ...toolkit, clipboard_skip: ["Mail", "Notes"] },
    ));
  });

  test("an app taken off the list again does not come back with the next try", async () => {
    vi.mocked(ipc.setSettings).mockRejectedValueOnce("No space left on device");
    input("clipboard_skip").value = "Passwords\nMail ";
    submit();
    await vi.waitFor(() => expect(element("settings-error").hidden).toBe(false));
    vi.mocked(ipc.getToolkit).mockResolvedValue({ ...toolkit, clipboard_skip: ["Passwords", "Mail"] });
    input("clipboard_skip").value = "Passwords";
    submit();
    await vi.waitFor(() => expect(element("settings").hidden).toBe(true));
    expect(ipc.setToolkit).toHaveBeenLastCalledWith({ ...toolkit, clipboard_skip: ["Passwords"] });
  });

  test("a refused shelf shortcut is explained and stays editable", async () => {
    vi.mocked(ipc.setToolkit).mockRejectedValueOnce('"Alt+F9" already takes a capture');
    input("shelf_shortcut").value = "Alt+F9";
    submit();
    await vi.waitFor(() => expect(element("settings-error").textContent).toContain("already takes a capture"));
    expect(element("settings").hidden).toBe(false);
    expect(input("shelf_shortcut").value).toBe("Alt+F9");
  });

  test("clipboard history can be turned off when the other settings cannot be saved", async () => {
    vi.mocked(ipc.getToolkit).mockResolvedValue({ ...toolkit, clipboard: true });
    vi.mocked(ipc.setSettings).mockRejectedValue("No space left on device");
    click("settings-cancel");
    click("open-settings");
    await vi.waitFor(() => expect(input("clipboard").checked).toBe(true));
    input("clipboard").checked = false;
    input("clipboard_skip").value = "Passwords\nMail";
    submit();
    await vi.waitFor(() => expect(element("settings-error").hidden).toBe(false));
    expect(ipc.setToolkit).toHaveBeenCalledExactlyOnceWith(
      { ...toolkit, clipboard: false, clipboard_skip: ["Passwords", "Mail"] });
    expect(element("settings-error").textContent).toBe(
      "No space left on device. The shelf and clipboard settings are saved.");
    expect(element("settings").hidden).toBe(false);

    // The shelf lists another app before the next try, which must not undo it.
    vi.mocked(ipc.getToolkit).mockResolvedValue({ ...toolkit, clipboard_skip: ["Passwords", "Mail", "Notes"] });
    vi.mocked(ipc.setSettings).mockResolvedValue(settings);
    submit();
    await vi.waitFor(() => expect(element("settings").hidden).toBe(true));
    expect(ipc.setToolkit).toHaveBeenLastCalledWith(
      { ...toolkit, clipboard_skip: ["Passwords", "Mail", "Notes"] });
  });

  test("both problems are reported when neither can be saved", async () => {
    vi.mocked(ipc.setSettings).mockRejectedValue("No space left on device");
    vi.mocked(ipc.setToolkit).mockRejectedValue("disk full. Clipboard history is off, but only until Capture restarts.");
    submit();
    await vi.waitFor(() => expect(element("settings-error").textContent).toBe(
      "No space left on device. disk full. Clipboard history is off, but only until Capture restarts."));
  });

  test("settings that could not be read are not replaced by blanks", async () => {
    vi.mocked(ipc.getToolkit).mockRejectedValue(new Error("unavailable"));
    click("settings-cancel");
    click("open-settings");
    expect(element<HTMLFieldSetElement>("toolkit").disabled).toBe(true);
    submit();
    await vi.waitFor(() => expect(element("settings").hidden).toBe(true));
    expect(ipc.setToolkit).not.toHaveBeenCalled();
  });
});

describe("drawing and exporting", () => {
  let captureId = 1;
  const canvas = () => element<HTMLCanvasElement>("canvas");
  const exports = ["copy", "save", "save-as", "handoff"];
  const key = (key: string, options: KeyboardEventInit = {}) =>
    window.dispatchEvent(new KeyboardEvent("keydown", { key, cancelable: true, ...options }));
  const pointer = (type: string, x: number, y: number, pointerId = 1) =>
    canvas().dispatchEvent(new PointerEvent(type, { pointerId, clientX: x, clientY: y, button: 0 }));

  beforeEach(async () => {
    vi.mocked(ipc.closeEditor).mockReset().mockResolvedValue(undefined);
    vi.mocked(ipc.updateDraft).mockReset().mockResolvedValue(undefined);
    vi.mocked(ipc.keepCapture).mockReset().mockResolvedValue(undefined);
    vi.mocked(ipc.editorDraft).mockResolvedValue({ id: ++captureId, draft: null, exports: nothingLeft });
    element("status-text").textContent = "";
    await reload();
    expect(status()).toBe("Captured");
    // The capture from the previous test is put away behind this one.
    await new Promise(resolve => setTimeout(resolve));
    vi.mocked(ipc.keepCapture).mockClear();
    vi.mocked(ipc.updateDraft).mockClear();
    canvas().setPointerCapture = vi.fn();
    canvas().getBoundingClientRect = () => new DOMRect(0, 0, 64, 80);
    vi.mocked(canvas().toBlob).mockClear();
    vi.mocked(ipc.exportPng).mockImplementation(async (_, action) => ({ action, path: null, picture: null }));
    context.fillRect.mockClear();
    key("r");
  });

  describe("moving between displays", () => {
    beforeEach(() => {
      const stage = element("stage");
      const width = vi.spyOn(stage, "clientWidth", "get").mockReturnValue(140);
      const height = vi.spyOn(stage, "clientHeight", "get").mockReturnValue(180);
      const image = canvas();
      image.getBoundingClientRect = () =>
        new DOMRect(0, 0, parseFloat(image.style.width), parseFloat(image.style.height));
      window.dispatchEvent(new Event("resize"));
      return () => {
        width.mockRestore();
        height.mockRestore();
        if (window.devicePixelRatio !== 1) moveToScale(1);
      };
    });

    test("refits the preview without resizing or redrawing the bitmap", () => {
      const image = canvas();
      expect(image.style.width).toBe("108px");
      context.drawImage.mockClear();
      moveToScale(2);
      expect([image.style.width, image.style.height]).toEqual(["64px", "64px"]);
      moveToScale(1.5);
      expect(image.style.width).toBe("85px");
      moveToScale(1);
      expect(image.style.width).toBe("108px");
      expect([image.width, image.height]).toEqual([128, 128]);
      expect(context.drawImage).not.toHaveBeenCalled();
    });

    test("keeps unfinished text anchored to the same image pixel", () => {
      key("t");
      pointer("pointerdown", 54, 27);
      const input = element<HTMLTextAreaElement>("text-input");
      input.value = "Clipped";
      moveToScale(2);
      expect([input.style.left, input.style.top]).toEqual(["32px", "16px"]);
      expect(input.style.fontSize).toBe("11px");
      expect(input.value).toBe("Clipped");
      expect(input.hidden).toBe(false);
      input.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape" }));
    });

    test("the click that opens the text field leaves it open", () => {
      const canvas = element<HTMLCanvasElement>("canvas");
      // What a browser does with a press after telling the page about it.
      const press = (x: number, y: number) => {
        pointer("pointerdown", x, y);
        if (canvas.dispatchEvent(new MouseEvent("mousedown", { bubbles: true, cancelable: true }))) canvas.focus();
      };
      key("t");
      press(54, 27);
      const input = element<HTMLTextAreaElement>("text-input");
      expect(input.hidden).toBe(false);
      expect(document.activeElement).toBe(input);
      input.value = "Clipped";
      press(10, 10);
      expect(input.hidden).toBe(true);
      expect(context.fillText).toHaveBeenLastCalledWith("Clipped", expect.anything(), expect.anything());
    });
  });

  test("closing and reopening restores the mask before export and keeps undo and redo", async () => {
    key("d");
    pointer("pointerdown", 4, 6);
    pointer("pointerup", 22, 31);
    pointer("pointerdown", 31, 38);
    pointer("pointerup", 50, 55);
    click("undo");
    await requestClose();
    expect(ipc.closeEditor).toHaveBeenCalledWith(captureId, expect.any(String), false);
    const saved = vi.mocked(ipc.closeEditor).mock.calls[0]![1];
    // A recreated webview has no cached image. Exercise loading from scratch.
    vi.mocked(ipc.editorDraft).mockResolvedValue({ id: ++captureId, draft: saved, exports: nothingLeft });
    context.fillRect.mockClear();
    await reload();
    expect(status()).toBe("Draft restored");
    expect(context.fillRect).toHaveBeenCalledExactlyOnceWith(8, 9, 36, 41);
    click("redo");
    expect(context.fillRect).toHaveBeenLastCalledWith(62, 60, 38, 28);
    click("undo");
    context.fillRect.mockClear();
    click("copy");
    await vi.waitFor(() => expect(status()).toBe("Copied to clipboard"));
    expect(context.fillRect).toHaveBeenCalledExactlyOnceWith(8, 9, 36, 41);
  });

  test("reopening the current image keeps edits and a new capture starts clean", async () => {
    key("d");
    pointer("pointerdown", 4, 6);
    pointer("pointerup", 22, 31);
    vi.mocked(ipc.fetchBitmap).mockClear();
    await reload();
    expect(ipc.fetchBitmap).not.toHaveBeenCalled();
    expect(element<HTMLButtonElement>("undo").disabled).toBe(false);
    vi.mocked(ipc.editorDraft).mockResolvedValue({ id: ++captureId, draft: null, exports: nothingLeft });
    await reload();
    expect(status()).toBe("Captured");
    expect(element<HTMLButtonElement>("undo").disabled).toBe(true);
    context.fillRect.mockClear();
    click("save");
    await vi.waitFor(() => expect(status()).toBe("Saved"));
    expect(context.fillRect).not.toHaveBeenCalled();
  });

  test.each(["copy", "save", "save-as"] as const)("successful %s can close with an editable draft", async action => {
    key("d");
    pointer("pointerdown", 4, 6);
    pointer("pointerup", 22, 31);
    vi.mocked(ipc.exportPng).mockResolvedValueOnce({ action, path: null, picture: null, close: true });
    click(action);
    await vi.waitFor(() => expect(ipc.closeEditor).toHaveBeenCalledWith(captureId, expect.stringContaining("redact"), false));
  });

  test("a rejected close leaves the draft editable and retryable", async () => {
    key("d");
    pointer("pointerdown", 4, 6);
    pointer("pointerup", 22, 31);
    vi.mocked(ipc.closeEditor).mockRejectedValueOnce(new Error("unavailable"));
    await requestClose();
    expect(status()).toContain("Could not close");
    expect(element<HTMLButtonElement>("undo").disabled).toBe(false);
    await requestClose();
    expect(ipc.closeEditor).toHaveBeenCalledTimes(2);
  });

  test("a late export cannot close the replacement capture", async () => {
    let complete!: () => void;
    vi.mocked(ipc.exportPng).mockImplementationOnce(() => new Promise(resolve => {
      complete = () => resolve({ action: "save", path: "first.png", picture: "first.png", close: true });
    }));
    click("save");
    await vi.waitFor(() => expect(ipc.exportPng).toHaveBeenCalledOnce());
    vi.mocked(ipc.editorDraft).mockResolvedValue({ id: ++captureId, draft: null, exports: nothingLeft });
    await reload();
    expect(status()).toBe("Captured");
    complete();
    await vi.waitFor(() => expect(element<HTMLButtonElement>("copy").disabled).toBe(false));
    expect(ipc.closeEditor).not.toHaveBeenCalled();
    expect(status()).toBe("Captured");
  });

  test("a damaged draft never displays or exports the bare original", async () => {
    vi.mocked(ipc.editorDraft).mockResolvedValue({ id: ++captureId, draft: '{"frames":[[0]],"current":0,"marks":[]}', exports: nothingLeft });
    context.drawImage.mockClear();
    await reload();
    expect(status()).toBe("Could not load the capture");
    expect(element("canvas-wrap").hidden).toBe(true);
    expect(context.drawImage).not.toHaveBeenCalled();
    key("c", { metaKey: true });
    expect(canvas().toBlob).not.toHaveBeenCalled();
  });

  test("an interrupted reopen request keeps the current edits", async () => {
    key("d");
    pointer("pointerdown", 4, 6);
    pointer("pointerup", 22, 31);
    vi.mocked(ipc.editorDraft).mockRejectedValueOnce(new Error("interrupted"));
    await reload();
    expect(element("canvas-wrap").hidden).toBe(false);
    await requestClose();
    expect(ipc.closeEditor).toHaveBeenCalledWith(captureId, expect.stringContaining("redact"), false);
  });

  test("a drag blocks all outputs until a fresh command, including held shortcuts", async () => {
    pointer("pointerdown", 4, 6);
    pointer("pointermove", 20, 24);
    for (const id of exports) expect.soft(element<HTMLButtonElement>(id).disabled).toBe(true);
    key("c", { metaKey: true });
    key("s", { ctrlKey: true });
    key("s", { metaKey: true, shiftKey: true });
    exports.forEach(click);
    await Promise.resolve();
    expect(canvas().toBlob).not.toHaveBeenCalled();
    expect(ipc.exportPng).not.toHaveBeenCalled();

    pointer("pointerup", 20, 24);
    expect(element<HTMLButtonElement>("undo").disabled).toBe(false);
    for (const id of exports) expect(element<HTMLButtonElement>(id).disabled).toBe(false);
    key("c", { metaKey: true, repeat: true });
    key("s", { ctrlKey: true, repeat: true });
    expect(canvas().toBlob).not.toHaveBeenCalled();
    key("s", { ctrlKey: true, shiftKey: true });
    await vi.waitFor(() => expect(ipc.exportPng).toHaveBeenCalledExactlyOnceWith(expect.any(Blob), "save-as", captureId, expect.stringContaining("rect")));
  });

  test.each(["Escape", "pointercancel", "lostpointercapture"])("%s drops only the active mark", (type) => {
    pointer("pointerdown", 4, 6);
    pointer("pointermove", 20, 24);
    pointer("pointerup", 20, 24, 2);
    expect(element<HTMLButtonElement>("copy").disabled).toBe(true);
    if (type === "Escape") key(type);
    else pointer(type, 20, 24);
    pointer("pointerup", 20, 24);
    expect(element<HTMLButtonElement>("copy").disabled).toBe(false);
    expect(element<HTMLButtonElement>("undo").disabled).toBe(true);
    expect(canvas().toBlob).not.toHaveBeenCalled();
  });

  test("Redact rounds out both axes, commits the release point and survives undo, redo and retry", async () => {
    key("d");
    expect(canvas().classList.contains("tool-redact")).toBe(true);
    pointer("pointerdown", 45.25, 51);
    pointer("pointermove", 24, 30);
    key("c", { ctrlKey: true });
    expect(canvas().toBlob).not.toHaveBeenCalled();
    pointer("pointerup", 5.25, 11);
    expect(context.fillRect).toHaveBeenLastCalledWith(10, 17, 81, 65);
    click("undo");
    expect(status()).not.toContain("Redaction applied");
    context.fillRect.mockClear();
    click("copy");
    await vi.waitFor(() => expect(status()).toBe("Copied to clipboard"));
    expect(context.fillRect).not.toHaveBeenCalled();
    click("redo");
    expect(status()).not.toContain("Copied");
    vi.mocked(ipc.exportPng).mockRejectedValueOnce(new Error("Disk full"));
    click("save");
    await vi.waitFor(() => expect(status()).toContain("Disk full"));
    context.fillRect.mockClear();
    click("copy");
    await vi.waitFor(() => expect(status()).toBe("Copied to clipboard"));
    expect(context.fillRect).toHaveBeenLastCalledWith(10, 17, 81, 65);
  });

  test("a second drag cannot undo a committed mask or export it by accident", () => {
    key("d");
    pointer("pointerdown", 4, 6);
    pointer("pointerup", 22, 31);
    pointer("pointerdown", 30, 35);
    key("z", { ctrlKey: true });
    click("clear");
    window.dispatchEvent(new Event("blur"));
    expect(element<HTMLButtonElement>("undo").disabled).toBe(false);
    expect(element<HTMLButtonElement>("redo").disabled).toBe(true);
    expect(element<HTMLButtonElement>("copy").disabled).toBe(false);
    expect(context.fillRect).toHaveBeenLastCalledWith(8, 9, 36, 41);
    expect(canvas().toBlob).not.toHaveBeenCalled();
  });

  test.each([true, false])("Blur samples masked pixels and leaves a solid surface (draw Blur first: %s)", async (blurFirst) => {
    const redact = document.querySelector<HTMLButtonElement>('[data-tool="redact"]')!;
    const fills: string[] = [];
    context.fillRect.mockImplementation(() => fills.push(context.fillStyle));
    for (const blur of [blurFirst, !blurFirst]) {
      if (blur) key("b");
      else redact.click();
      expect(element<HTMLInputElement>("custom-color").disabled).toBe(!blur);
      expect(element<HTMLInputElement>("width").disabled).toBe(!blur);
      pointer("pointerdown", 4, 6);
      pointer("pointerup", blur ? 52 : 28, 42);
    }
    context.fillRect.mockClear();
    context.drawImage.mockClear();
    fills.length = 0;
    click("handoff");
    await vi.waitFor(() => expect(status()).toContain("Attachment ready"));
    expect(fills).toEqual(["#121413", "#121413"]);
    const [under, over] = context.fillRect.mock.invocationCallOrder;
    const [, sample, paint] = context.drawImage.mock.invocationCallOrder;
    expect(under).toBeLessThan(sample!);
    expect(over).toBeGreaterThan(paint!);
    context.fillRect.mockReset();
  });

  const cover = () => {
    key("d");
    pointer("pointerdown", 4, 6);
    pointer("pointerup", 22, 31);
  };

  describe("the shelf", () => {
    test("hears about every change, in order", async () => {
      let first!: () => void;
      vi.mocked(ipc.updateDraft).mockImplementationOnce(() => new Promise(resolve => { first = () => resolve(); }));
      cover();
      click("undo");
      await Promise.resolve();
      await Promise.resolve();
      expect(ipc.updateDraft).toHaveBeenCalledExactlyOnceWith(captureId, expect.stringContaining('"current":1'));
      first();
      await vi.waitFor(() => expect(ipc.updateDraft).toHaveBeenLastCalledWith(captureId, expect.stringContaining('"current":0')));
    });

    test("gets the marked capture with its picture before another one is loaded", async () => {
      cover();
      const marked = captureId;
      vi.mocked(canvas().toBlob).mockClear();
      vi.mocked(ipc.editorDraft).mockResolvedValue({ id: ++captureId, draft: null, exports: nothingLeft });
      await reload();
      expect(status()).toBe("Captured");
      await vi.waitFor(() => expect(ipc.keepCapture).toHaveBeenCalledExactlyOnceWith(
        expect.any(Blob), marked, expect.stringContaining("redact")));
      expect(canvas().toBlob).toHaveBeenCalledOnce();
    });

    test("gets a picture only once it knows the marks in it", async () => {
      let known!: () => void;
      vi.mocked(ipc.updateDraft).mockImplementationOnce(() => new Promise(resolve => { known = () => resolve(); }));
      cover();
      const closing = requestClose();
      await new Promise(resolve => setTimeout(resolve));
      expect(canvas().toBlob).toHaveBeenCalled();
      expect(ipc.keepCapture).not.toHaveBeenCalled();
      known();
      await closing;
      expect(vi.mocked(ipc.keepCapture).mock.lastCall![2]).toBe(vi.mocked(ipc.updateDraft).mock.lastCall![1]);
    });

    test("keeps unfinished words when another capture arrives", async () => {
      key("t");
      pointer("pointerdown", 10, 10);
      element<HTMLTextAreaElement>("text-input").value = "Half a thought";
      vi.mocked(ipc.editorDraft).mockResolvedValue({ id: ++captureId, draft: null, exports: nothingLeft });
      await reload();
      await vi.waitFor(() => expect(ipc.keepCapture).toHaveBeenCalledWith(
        expect.any(Blob), captureId - 1, expect.stringContaining("Half a thought")));
    });

    test("does not hear about an untouched capture that is replaced", async () => {
      vi.mocked(ipc.editorDraft).mockResolvedValue({ id: ++captureId, draft: null, exports: nothingLeft });
      await reload();
      expect(status()).toBe("Captured");
      expect(ipc.keepCapture).not.toHaveBeenCalled();
    });

    test("closing hands over the finished picture, and only Keep holds on to an untouched one", async () => {
      await requestClose();
      expect(ipc.keepCapture).not.toHaveBeenCalled();
      expect(ipc.closeEditor).toHaveBeenLastCalledWith(captureId, null, false);
      click("keep");
      await vi.waitFor(() => expect(ipc.closeEditor).toHaveBeenLastCalledWith(captureId, null, true));
      cover();
      await requestClose();
      expect(ipc.keepCapture).toHaveBeenCalledWith(expect.any(Blob), captureId, expect.stringContaining("redact"));
    });

    test("a picture refused on closing does not trap the user or lose the marks", async () => {
      cover();
      vi.mocked(ipc.keepCapture).mockRejectedValueOnce("A cover is missing");
      await requestClose();
      expect(ipc.closeEditor).toHaveBeenCalledWith(captureId, expect.stringContaining("redact"), false);
    });

    test("gets the picture again when marks changed and came back after a save", async () => {
      cover();
      click("save");
      await vi.waitFor(() => expect(status()).toContain("Saved"));
      click("undo");
      click("redo");
      await requestClose();
      expect(ipc.keepCapture).toHaveBeenCalledExactlyOnceWith(
        expect.any(Blob), captureId, expect.stringContaining("redact"));
    });

    test("closing one capture never closes the next one, which nobody has seen", async () => {
      cover();
      let kept!: () => void;
      vi.mocked(ipc.keepCapture).mockImplementationOnce(() => new Promise(resolve => { kept = () => resolve(); }));
      const closing = requestClose();
      await vi.waitFor(() => expect(ipc.keepCapture).toHaveBeenCalledOnce());
      vi.mocked(ipc.editorDraft).mockResolvedValue({ id: ++captureId, draft: null, exports: nothingLeft });
      await reload();
      kept();
      await closing;
      expect(ipc.closeEditor).not.toHaveBeenCalled();
      expect(status()).toBe("Captured");
    });

    test("Keep waits while a mark is being drawn", () => {
      pointer("pointerdown", 4, 6);
      expect(element<HTMLButtonElement>("keep").disabled).toBe(true);
      click("keep");
      expect(ipc.closeEditor).not.toHaveBeenCalled();
      pointer("pointercancel", 4, 6);
      expect(element<HTMLButtonElement>("keep").disabled).toBe(false);
    });
  });

  describe("a cover added after the picture left", () => {
    test("says the clipboard still has the uncovered copy", async () => {
      click("copy");
      await vi.waitFor(() => expect(status()).toBe("Copied to clipboard"));
      cover();
      expect(status()).toContain("The picture you copied does not have it");
    });

    test("names the picture of an attachment, not the manifest beside it", async () => {
      vi.mocked(ipc.exportPng).mockResolvedValueOnce({
        action: "handoff", path: "/captures/one.axio-capture.json", picture: "/captures/one.png",
      });
      click("handoff");
      await vi.waitFor(() => expect(status()).toContain("one.axio-capture.json"));
      cover();
      expect(status()).toContain("/captures/one.png");
      expect(status()).not.toContain("axio-capture.json");
    });

    test("names the files saved without it, also after reopening", async () => {
      vi.mocked(ipc.editorDraft).mockResolvedValue({
        id: ++captureId, draft: null, exports: { clipboard: false, files: ["/captures/<b>one</b>.png"] },
      });
      await reload();
      cover();
      expect(status()).toContain("/captures/<b>one</b>.png");
      expect(element("status-text").querySelector("b")).toBeNull();
      expect(status()).not.toContain("The picture you copied");
    });

    test("stays quiet when nothing left before it", () => {
      cover();
      expect(status()).toBe("Redaction applied. Check the image before exporting.");
    });
  });

  test("undoing a cover says that what was under it shows again", () => {
    cover();
    click("undo");
    expect(status()).toContain("shows again");
    click("redo");
    expect(status()).toBe("Redone");
  });

  test("the short toolbar keeps every tool one step away", () => {
    const tools = element("tools");
    const more = element<HTMLButtonElement>("more");
    const extra = tools.querySelectorAll("[data-extra]");
    expect([...extra].map(button => (button as HTMLElement).dataset.tool)).toEqual(["line", "ellipse", "pen", "highlight", "blur"]);
    if (more.getAttribute("aria-expanded") === "true") click("more");
    expect(tools.classList.contains("compact")).toBe(true);
    key("p");
    expect(tools.classList.contains("compact")).toBe(false);
    expect(more.getAttribute("aria-expanded")).toBe("true");
    click("more");
    expect(tools.classList.contains("compact")).toBe(false);
    expect(status()).toContain("Pick another tool first");
    key("r");
    click("more");
    expect(tools.classList.contains("compact")).toBe(true);
  });

  test("every tool has a name a screen reader can say", () => {
    for (const button of document.querySelectorAll<HTMLElement>("#toolbar button")) {
      const name = button.getAttribute("aria-label") ?? button.textContent!.trim();
      expect(name, button.outerHTML).toMatch(/^[A-Z][a-z]{2}/);
    }
  });

  describe("without a pointer", () => {
    test("a cover can be placed, moved, resized and applied", () => {
      key("d");
      key("Enter");
      // In the middle, two fifths wide and a quarter high.
      expect(context.fillRect).toHaveBeenLastCalledWith(38, 48, 52, 32);
      expect(element<HTMLButtonElement>("copy").disabled).toBe(true);
      key("ArrowLeft");
      key("ArrowUp");
      expect(context.fillRect).toHaveBeenLastCalledWith(30, 40, 52, 32);
      key("ArrowRight", { shiftKey: true });
      key("ArrowDown", { shiftKey: true });
      expect(context.fillRect).toHaveBeenLastCalledWith(30, 40, 60, 40);
      key("ArrowLeft", { altKey: true });
      expect(context.fillRect).toHaveBeenLastCalledWith(29, 40, 60, 40);
      key("Enter");
      expect(status()).toContain("Redaction applied");
      expect(element<HTMLButtonElement>("copy").disabled).toBe(false);
    });

    test("a mark stays inside the picture and Escape drops it", () => {
      key("d");
      key("Enter");
      for (let i = 0; i < 40; i++) key("ArrowLeft");
      expect(context.fillRect).toHaveBeenLastCalledWith(0, 48, 52, 32);
      for (let i = 0; i < 40; i++) key("ArrowRight", { shiftKey: true });
      expect(context.fillRect).toHaveBeenLastCalledWith(0, 48, 128, 32);
      key("Escape");
      expect(element<HTMLButtonElement>("undo").disabled).toBe(true);
      expect(element<HTMLButtonElement>("copy").disabled).toBe(false);
    });

    test("Return still presses the button that has the focus", () => {
      key("d");
      context.fillRect.mockClear();
      element("save").dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true, cancelable: true }));
      expect(context.fillRect).not.toHaveBeenCalled();
      expect(element<HTMLButtonElement>("copy").disabled).toBe(false);
    });
  });
});

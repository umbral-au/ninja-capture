// @vitest-environment jsdom
import html from "../shelf.html?raw";
import { beforeAll, beforeEach, expect, test, vi } from "vitest";
import * as ipc from "../src/shared/ipc";

let refresh: () => Promise<void>;
vi.mock("@tauri-apps/api/event", () => ({
  listen: async (name: string, handler: () => Promise<void>) => {
    if (name === "clips-changed") refresh = handler;
    return () => {};
  },
}));
vi.mock("../src/shared/ipc", () => ({
  startCapture: vi.fn(), shelfList: vi.fn(), shelfThumbnail: vi.fn(), shelfCopy: vi.fn(),
  shelfSave: vi.fn(), shelfEdit: vi.fn(), shelfPin: vi.fn(), shelfRemove: vi.fn(),
  shelfClear: vi.fn(), shelfClose: vi.fn(),
  clipsList: vi.fn(), clipsCopy: vi.fn(), clipsPin: vi.fn(), clipsRemove: vi.fn(),
  clipsClear: vi.fn(), clipsPause: vi.fn(), clipsExclude: vi.fn(),
}));

const NOW = new Date("2026-12-23T20:15:00").getTime();
const line = (id: number, changes: Partial<ipc.ClipLine> = {}): ipc.ClipLine =>
  ({ id, text: `clip ${id}`, more: 0, app: "Notes", copied: NOW, leaves: NOW + 8 * 3_600_000, pinned: false, ...changes });
const get = <T extends HTMLElement>(id: string) => document.getElementById(id) as T;
const rows = () => [...document.querySelectorAll<HTMLElement>("#clip-list > li")];
const act = (at: number, name: string) => rows()[at]!.querySelector<HTMLButtonElement>(`[data-clip="${name}"]`)!;
const status = () => get("status").textContent;
const settled = () => new Promise((resolve) => setTimeout(resolve));
const key = (key: string, options: KeyboardEventInit = {}) =>
  document.activeElement!.dispatchEvent(new KeyboardEvent("keydown", { key, bubbles: true, cancelable: true, ...options }));
async function show(lines: ipc.ClipLine[], changes: Partial<ipc.Clips> = {}) {
  vi.mocked(ipc.clipsList).mockResolvedValue({ state: "on", skipped: 0, last: null, lines, ...changes });
  await refresh();
}

beforeAll(async () => {
  document.documentElement.innerHTML = html;
  vi.spyOn(Date, "now").mockReturnValue(NOW);
  vi.mocked(ipc.shelfList).mockResolvedValue([]);
  vi.mocked(ipc.clipsList).mockResolvedValue({ state: "off", skipped: 0, last: null, lines: [] });
  await import("../src/shelf/main");
  await vi.waitFor(() => expect(ipc.clipsList).toHaveBeenCalled());
});
beforeEach(async () => {
  for (const mock of Object.values(ipc)) if (vi.isMockFunction(mock)) mock.mockReset();
  vi.mocked(ipc.clipsCopy).mockResolvedValue(false);
  vi.mocked(ipc.clipsExclude).mockResolvedValue("Notes");
  await show([]);
  get("show-clips").click();
  get("status").textContent = "";
});

test("there is no sign of a history until it is turned on, and none once it is off", async () => {
  await show([line(1)]);
  expect(get("views").hidden).toBe(false);
  expect(get("clips").hidden).toBe(false);
  expect(get("captures").hidden).toBe(true);
  await show([], { state: "off" });
  expect(get("views").hidden).toBe(true);
  expect(get("clips").hidden).toBe(true);
  expect(get("captures").hidden).toBe(false);
  expect(rows()).toHaveLength(0);
});

test("the two views are tabs the arrow keys move between", async () => {
  get("show-clips").focus();
  key("ArrowLeft");
  expect(document.activeElement).toBe(get("show-captures"));
  expect(get("captures").hidden).toBe(false);
  expect(get("show-captures").getAttribute("aria-selected")).toBe("true");
  expect(get("show-clips").tabIndex).toBe(-1);
  key("ArrowRight");
  expect(get("clips").hidden).toBe(false);
  expect(get("show-clips").getAttribute("aria-selected")).toBe("true");
});

test("a clip is shown as text, never as markup, with where it came from and how long it stays", async () => {
  await show([
    line(2, { text: "<img src=x onerror=alert(1)>", more: 1200, leaves: NOW + 7 * 3_600_000 }),
    line(1, { app: null, pinned: true, leaves: null }),
  ]);
  expect(document.querySelector("#clip-list img")).toBeNull();
  expect(rows()[0]!.querySelector(".words")!.textContent).toBe("<img src=x onerror=alert(1)>…");
  expect(rows()[0]!.textContent).toContain("1,200 more characters");
  expect(rows()[0]!.textContent).toContain("Notes");
  expect(rows()[0]!.textContent).toContain("Leaves in 7 h");
  expect(rows()[1]!.textContent).toContain("Pinned");
  expect(act(1, "pin").getAttribute("aria-pressed")).toBe("true");
  expect(act(1, "exclude")).toBeNull();
});

test("copying puts it back on the clipboard and pastes nothing", async () => {
  await show([line(2), line(1)]);
  act(1, "copy").click();
  await vi.waitFor(() => expect(status()).toContain("Copied"));
  expect(ipc.clipsCopy).toHaveBeenCalledExactlyOnceWith(1);
  expect(ipc.shelfClose).not.toHaveBeenCalled();
  vi.mocked(ipc.clipsCopy).mockResolvedValue(true);
  act(0, "copy").click();
  await vi.waitFor(() => expect(ipc.shelfClose).toHaveBeenCalledOnce());
});

test("what was skipped is counted and explained without saying what it was", async () => {
  await show([], { skipped: 1, last: "secret" });
  expect(get("clips-state").textContent).toBe("1 copy not kept. The last one looked like a password, key, code or card number.");
  await show([], { skipped: 3, last: "private" });
  expect(get("clips-state").textContent).toBe("3 copies not kept. The last one was marked private by its app.");
  // macOS does not say which app copied, so this must not either.
  await show([], { skipped: 1, last: "app" });
  expect(get("clips-state").textContent).toBe("1 copy not kept. The last one may have come from an app on your list.");
  await show([], { skipped: 2, last: "blocked" });
  expect(get("clips-state").textContent).toContain("System Settings");
});

test("a pause is plain to see and lasts until it is ended", async () => {
  expect(get("pause").textContent).toBe("Pause");
  get("pause").click();
  await vi.waitFor(() => expect(ipc.clipsPause).toHaveBeenCalledExactlyOnceWith(true));
  await settled();
  await show([line(1)], { state: "paused" });
  expect(get("pause").textContent).toBe("Resume");
  expect(get("clips-state").textContent).toContain("Paused. Nothing you copy is read");
  get("pause").click();
  await vi.waitFor(() => expect(ipc.clipsPause).toHaveBeenLastCalledWith(false));
});

test("clearing spares the pins, and asks before it takes them too", async () => {
  await show([line(2), line(1, { pinned: true })]);
  expect(get("clear-clips").textContent).toBe("Clear");
  get("clear-clips").click();
  await vi.waitFor(() => expect(ipc.clipsClear).toHaveBeenCalledExactlyOnceWith(false));
  await settled();
  await show([line(1, { pinned: true })]);
  expect(get("clear-clips").textContent).toBe("Clear pins");
  get("clear-clips").click();
  expect(ipc.clipsClear).toHaveBeenCalledOnce();
  expect(status()).toContain("Press again");
  get("clear-clips").click();
  await vi.waitFor(() => expect(ipc.clipsClear).toHaveBeenLastCalledWith(true));
  await settled();
  await show([]);
  expect(get<HTMLButtonElement>("clear-clips").disabled).toBe(true);
});

test("one press keeps an app out from then on", async () => {
  await show([line(1)]);
  expect(act(0, "exclude").textContent).toBe("Never keep from Notes");
  act(0, "exclude").click();
  await vi.waitFor(() => expect(status()).toContain("Nothing from Notes is kept"));
  expect(ipc.clipsExclude).toHaveBeenCalledExactlyOnceWith(1);
});

test("the list works from the keyboard and keeps the focus when it changes", async () => {
  await show([line(3), line(2), line(1)]);
  act(0, "copy").focus();
  key("ArrowDown");
  expect(document.activeElement).toBe(act(1, "copy"));
  for (const [letter, options, command] of [
    ["p", {}, ipc.clipsPin], ["c", { metaKey: true }, ipc.clipsCopy], ["Delete", {}, ipc.clipsRemove],
  ] as const) {
    key(letter, options);
    expect(command).toHaveBeenCalledExactlyOnceWith(2);
    await settled();
  }
  // The capture shortcuts of the other view stay out of it.
  key("e"); key("s");
  expect(ipc.shelfEdit).not.toHaveBeenCalled();
  expect(ipc.shelfSave).not.toHaveBeenCalled();
  await show([line(4), line(3), line(1)]);
  expect(document.activeElement).toBe(act(2, "copy"));
  key("Escape");
  expect(ipc.shelfClose).toHaveBeenCalledOnce();
});

test("a new clip does not take the focus from the one being chosen", async () => {
  await show([line(1)]);
  act(0, "pin").focus();
  await show([line(2), line(1)]);
  expect(document.activeElement).toBe(act(1, "pin"));
});

test("a refusal is shown", async () => {
  await show([line(1)]);
  vi.mocked(ipc.clipsPin).mockRejectedValue("20 are pinned already. Unpin one first.");
  act(0, "pin").click();
  await vi.waitFor(() => expect(status()).toBe("20 are pinned already. Unpin one first."));
});

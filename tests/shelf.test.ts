// @vitest-environment jsdom
import html from "../shelf.html?raw";
import { beforeAll, beforeEach, describe, expect, test, vi } from "vitest";
import * as ipc from "../src/shared/ipc";

let refresh: () => Promise<void>;
vi.mock("@tauri-apps/api/event", () => ({
  listen: async (name: string, handler: () => Promise<void>) => {
    if (name === "shelf-changed") refresh = handler;
    return () => {};
  },
}));
vi.mock("../src/shared/ipc", () => ({
  startCapture: vi.fn(), shelfList: vi.fn(), shelfThumbnail: vi.fn(), shelfCopy: vi.fn(),
  shelfSave: vi.fn(), shelfEdit: vi.fn(), shelfPin: vi.fn(), shelfRemove: vi.fn(),
  shelfClear: vi.fn(), shelfClose: vi.fn(), clipsList: vi.fn(),
}));
const noClips: ipc.Clips = { state: "off", skipped: 0, last: null, lines: [] };

const NOW = new Date("2026-12-23T19:42:00").getTime();
const card = (id: number, changes: Partial<ipc.Card> = {}): ipc.Card => ({
  id, revision: 0, taken: NOW, width: 640, height: 480, marks: 0, covers: 0, ready: true,
  used: false, pinned: false, open: false, leaves: null, ...changes,
});
const cards = () => [...document.querySelectorAll<HTMLElement>("#cards > li")];
const action = (at: number, name: string) =>
  cards()[at]!.querySelector<HTMLButtonElement>(`[data-action="${name}"]`)!;
const status = () => document.getElementById("status")!.textContent;
const key = (key: string, options: KeyboardEventInit = {}) =>
  document.activeElement!.dispatchEvent(new KeyboardEvent("keydown", { key, bubbles: true, cancelable: true, ...options }));
async function show(...list: ipc.Card[]) {
  vi.mocked(ipc.shelfList).mockResolvedValue(list);
  await refresh();
}

beforeAll(async () => {
  document.documentElement.innerHTML = html;
  let urls = 0;
  URL.createObjectURL = vi.fn(() => `blob:${++urls}`);
  URL.revokeObjectURL = vi.fn();
  vi.spyOn(Date, "now").mockReturnValue(NOW);
  vi.mocked(ipc.shelfList).mockResolvedValue([]);
  vi.mocked(ipc.clipsList).mockResolvedValue(noClips);
  await import("../src/shelf/main");
  await vi.waitFor(() => expect(document.getElementById("empty")!.hidden).toBe(false));
});
beforeEach(async () => {
  for (const mock of Object.values(ipc)) if (vi.isMockFunction(mock)) mock.mockReset();
  vi.mocked(ipc.shelfThumbnail).mockResolvedValue(new Blob());
  vi.mocked(ipc.clipsList).mockResolvedValue(noClips);
  vi.mocked(ipc.shelfCopy).mockResolvedValue(false);
  vi.mocked(ipc.shelfSave).mockResolvedValue("/captures/one.png");
  await show();
  document.getElementById("status")!.textContent = "";
  // A window that has just opened has no focus yet.
  (document.activeElement as HTMLElement).blur();
});

test("each capture says what it is, what is on it and how long it stays", async () => {
  await show(
    card(3),
    card(2, { marks: 3, covers: 1, used: true, leaves: NOW + 7.6 * 3_600_000 }),
    card(1, { pinned: true, used: true, marks: 1 }),
  );
  const [first, second, third] = cards().map(item => item.textContent!.replace(/\s+/g, " "));
  expect(first).toContain("640 × 480");
  expect(first).toContain("Not copied or saved yet");
  expect(first).toContain("As captured, nothing covered");
  expect(second).toContain("3 marks, 1 of them a cover");
  expect(second).toContain("Leaves in 8 h");
  expect(third).toContain("Pinned");
  expect(document.getElementById("empty")!.hidden).toBe(true);
});

test("a capture with unfinished marks shows no picture and offers only the editor", async () => {
  await show(card(1, { marks: 1, covers: 1, ready: false }));
  expect(ipc.shelfThumbnail).not.toHaveBeenCalled();
  expect(cards()[0]!.querySelector("img")).toBeNull();
  expect(cards()[0]!.textContent).toContain("Open it to finish");
  expect(action(0, "copy").disabled).toBe(true);
  expect(action(0, "save").disabled).toBe(true);
  expect(action(0, "edit").disabled).toBe(false);
});

test("a thumbnail is fetched again only when the picture changed", async () => {
  await show(card(1), card(2));
  await vi.waitFor(() => expect(cards()[1]!.querySelector("img")).not.toBeNull());
  await show(card(1), card(2));
  expect(ipc.shelfThumbnail).toHaveBeenCalledTimes(2);
  await show(card(1, { revision: 1 }), card(2));
  await vi.waitFor(() => expect(ipc.shelfThumbnail).toHaveBeenCalledTimes(3));
  expect(ipc.shelfThumbnail).toHaveBeenLastCalledWith(1);
  vi.mocked(URL.revokeObjectURL).mockClear();
  await show();
  expect(URL.revokeObjectURL).toHaveBeenCalledTimes(2);
});

describe("using a capture", () => {
  test("Return copies the newest one as soon as the shelf opens", async () => {
    await show(card(2), card(1));
    expect(document.activeElement).toBe(action(0, "copy"));
    vi.mocked(ipc.shelfCopy).mockResolvedValue(true);
    action(0, "copy").click();
    await vi.waitFor(() => expect(ipc.shelfClose).toHaveBeenCalledOnce());
    expect(ipc.shelfCopy).toHaveBeenCalledExactlyOnceWith(2);
  });

  test("copying keeps the shelf open when the settings say so, and saving names the file", async () => {
    await show(card(1));
    action(0, "copy").click();
    await vi.waitFor(() => expect(status()).toBe("Copied. Paste it where you need it."));
    expect(ipc.shelfClose).not.toHaveBeenCalled();
    action(0, "save").click();
    await vi.waitFor(() => expect(status()).toBe("Saved to /captures/one.png"));
  });

  test("a failure is shown and changes nothing", async () => {
    await show(card(1));
    vi.mocked(ipc.shelfSave).mockRejectedValueOnce("creating /captures: denied");
    action(0, "save").click();
    await vi.waitFor(() => expect(status()).toBe("creating /captures: denied"));
    expect(cards()).toHaveLength(1);
  });

  test("two quick presses copy once", async () => {
    await show(card(1));
    let done!: (close: boolean) => void;
    vi.mocked(ipc.shelfCopy).mockReturnValue(new Promise(resolve => { done = resolve; }));
    action(0, "copy").click();
    action(0, "copy").click();
    action(0, "edit").click();
    expect(ipc.shelfCopy).toHaveBeenCalledOnce();
    expect(ipc.shelfEdit).not.toHaveBeenCalled();
    done(false);
    await vi.waitFor(() => expect(status()).toContain("Copied"));
  });
});

describe("removing", () => {
  test("unused work asks once more, and moving on calls it off", async () => {
    await show(card(2), card(1));
    action(0, "remove").focus();
    action(0, "remove").click();
    expect(ipc.shelfRemove).not.toHaveBeenCalled();
    expect(action(0, "remove").textContent).toBe("Remove for good");
    action(1, "copy").focus();
    expect(action(0, "remove").textContent).toBe("Remove");
    action(0, "remove").focus();
    action(0, "remove").click();
    action(0, "remove").click();
    await vi.waitFor(() => expect(ipc.shelfRemove).toHaveBeenCalledExactlyOnceWith(2));
  });

  test("a used capture goes at once and an open one cannot go", async () => {
    await show(card(2, { used: true }), card(1, { open: true }));
    action(0, "remove").click();
    await vi.waitFor(() => expect(ipc.shelfRemove).toHaveBeenCalledExactlyOnceWith(2));
    expect(action(1, "remove").disabled).toBe(true);
    expect(cards()[1]!.textContent).toContain("Open in the editor");
  });

  test("clearing asks only when there is something to lose", async () => {
    const clear = document.getElementById("clear") as HTMLButtonElement;
    expect(clear.disabled).toBe(true);
    await show(card(1, { used: true }));
    clear.click();
    await vi.waitFor(() => expect(ipc.shelfClear).toHaveBeenCalledTimes(1));
    await show(card(1, { used: true, pinned: true }));
    clear.focus();
    clear.click();
    expect(ipc.shelfClear).toHaveBeenCalledTimes(1);
    expect(clear.textContent).toBe("Clear for good");
    clear.click();
    await vi.waitFor(() => expect(ipc.shelfClear).toHaveBeenCalledTimes(2));
    await show();
    expect(document.activeElement).toBe(document.getElementById("capture"));
  });
});

describe("with the keyboard", () => {
  test("arrows move between captures and letters act on the one in focus", async () => {
    await show(card(3), card(2), card(1));
    key("ArrowDown");
    expect(document.activeElement).toBe(action(1, "copy"));
    key("ArrowDown");
    key("ArrowDown");
    expect(document.activeElement).toBe(action(2, "copy"));
    key("ArrowUp");
    for (const [letter, options, command] of [
      ["e", {}, ipc.shelfEdit], ["s", {}, ipc.shelfSave], ["p", {}, ipc.shelfPin],
      ["c", { metaKey: true }, ipc.shelfCopy],
    ] as const) {
      key(letter, options);
      expect(command).toHaveBeenCalledExactlyOnceWith(2);
      await new Promise(resolve => setTimeout(resolve));
    }
    key("Delete");
    expect(ipc.shelfRemove).not.toHaveBeenCalled();
    key("Delete");
    await vi.waitFor(() => expect(ipc.shelfRemove).toHaveBeenCalledExactlyOnceWith(2));
  });

  test("the focus survives a change and moves on when its capture leaves", async () => {
    await show(card(3), card(2), card(1));
    action(1, "save").focus();
    await show(card(4), card(3), card(2), card(1));
    expect(document.activeElement).toBe(action(2, "save"));
    await show(card(4), card(3), card(1));
    expect(document.activeElement).toBe(action(2, "copy"));
    await show();
    expect(document.activeElement).toBe(document.getElementById("capture"));
  });

  test("Escape closes it", () => {
    key("Escape");
    expect(ipc.shelfClose).toHaveBeenCalledOnce();
  });
});

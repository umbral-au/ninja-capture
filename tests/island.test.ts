// @vitest-environment jsdom
import html from "../island.html?raw";
import { beforeAll, beforeEach, expect, test, vi } from "vitest";
import * as ipc from "../src/shared/ipc";

let refresh: () => Promise<void>;
vi.mock("@tauri-apps/api/event", () => ({
  listen: async (name: string, handler: () => Promise<void>) => {
    if (name === "shelf-changed") refresh = handler;
    return () => {};
  },
}));
vi.mock("../src/shared/ipc", () => ({ islandCounts: vi.fn(), islandOpen: vi.fn() }));

const button = () => document.querySelector("button")!;
async function show(captures: number, waiting: number) {
  vi.mocked(ipc.islandCounts).mockResolvedValue({ captures, waiting });
  await refresh();
}

beforeAll(async () => {
  document.documentElement.innerHTML = html;
  vi.mocked(ipc.islandCounts).mockResolvedValue({ captures: 0, waiting: 0 });
  await import("../src/island/main");
  await vi.waitFor(() => expect(button().ariaLabel).toBeTruthy());
});
beforeEach(() => vi.mocked(ipc.islandOpen).mockReset().mockResolvedValue(undefined));

test("it says how many captures wait, in words as well as a number", async () => {
  expect(button().textContent!.trim()).toBe("Shelf");
  expect(button().ariaLabel).toBe("Open the shelf, empty");
  await show(1, 1);
  expect(button().textContent!.trim()).toBe("Shelf 1");
  expect(button().ariaLabel).toBe("Open the shelf, 1 capture, 1 not copied or saved");
  expect(button().dataset.waiting).toBe("true");
  await show(3, 0);
  expect(button().ariaLabel).toBe("Open the shelf, 3 captures");
  expect(button().dataset.waiting).toBe("false");
});

test("a click opens the shelf and pointing at it does not", async () => {
  button().dispatchEvent(new MouseEvent("pointerenter"));
  button().dispatchEvent(new MouseEvent("mouseover", { bubbles: true }));
  expect(ipc.islandOpen).not.toHaveBeenCalled();
  button().click();
  expect(ipc.islandOpen).toHaveBeenCalledOnce();
});

test("an older answer that arrives late does not replace a newer one", async () => {
  let late: (counts: ipc.IslandCounts) => void = () => {};
  vi.mocked(ipc.islandCounts).mockReturnValueOnce(new Promise((resolve) => { late = resolve; }));
  const first = refresh();
  await show(2, 0);
  late({ captures: 9, waiting: 9 });
  await first;
  expect(button().textContent!.trim()).toBe("Shelf 2");
});

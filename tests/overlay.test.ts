// @vitest-environment jsdom
import html from "../overlay.html?raw";
import { beforeAll, beforeEach, expect, test, vi } from "vitest";
import * as ipc from "../src/shared/ipc";

vi.mock("../src/shared/ipc", () => ({
  fetchBitmap: vi.fn(), overlayCancel: vi.fn(), overlayConfirm: vi.fn(), overlayNext: vi.fn(), overlayShow: vi.fn(),
}));

const hint = () => document.getElementById("hint")!.textContent!;
const canvas = () => document.getElementById("screen")!;
const key = (key: string, options: KeyboardEventInit = {}) => {
  const event = new KeyboardEvent("keydown", { key, bubbles: true, cancelable: true, ...options });
  window.dispatchEvent(event);
  return event;
};
const pointer = (type: string, clientX: number, clientY: number, button = 0) =>
  canvas().dispatchEvent(new MouseEvent(type, { clientX, clientY, button, bubbles: true }));
const taken = () => vi.mocked(ipc.overlayConfirm).mock.lastCall![0];

beforeAll(async () => {
  document.documentElement.innerHTML = html;
  const context = new Proxy({} as Record<string, unknown>, {
    get: (target, name: string) => target[name] ?? (() => ({ width: 40 })),
    set: (target, name: string, value) => { target[name] = value; return true; },
  });
  HTMLCanvasElement.prototype.getContext = vi.fn(() => context) as never;
  HTMLElement.prototype.setPointerCapture = vi.fn();
  vi.mocked(ipc.fetchBitmap).mockResolvedValue({} as ImageBitmap);
  await import("../src/overlay/main");
  await vi.waitFor(() => expect(ipc.overlayShow).toHaveBeenCalled());
});
beforeEach(() => {
  // A refused capture leaves the page ready for another try.
  vi.mocked(ipc.overlayConfirm).mockReset().mockRejectedValue(new Error("fixture"));
  vi.mocked(ipc.overlayNext).mockReset().mockResolvedValue(undefined);
  vi.spyOn(console, "error").mockImplementation(() => {});
  window.dispatchEvent(new Event("blur"));
});
const settled = () => new Promise((resolve) => setTimeout(resolve));

test("a region can be placed, moved, resized and captured from the keyboard", async () => {
  expect(key("ArrowRight").defaultPrevented).toBe(true);
  key("Enter");
  await settled();
  const start = taken();
  expect(start.width).toBeGreaterThan(100);
  expect(start.x + start.width / 2).toBeCloseTo(innerWidth / 2, 0);

  key("ArrowRight");
  key("ArrowRight"); key("ArrowUp"); key("ArrowLeft", { altKey: true });
  key("ArrowRight", { shiftKey: true }); key("ArrowUp", { shiftKey: true, altKey: true });
  key("Enter");
  await settled();
  expect(taken()).toEqual({
    ...start, x: start.x + 9, y: start.y - 10, width: start.width + 10, height: start.height - 1,
  });
});

test("Return places a frame before it captures anything", async () => {
  key("Enter");
  await settled();
  expect(ipc.overlayConfirm).not.toHaveBeenCalled();
  key("Enter", { repeat: true });
  await settled();
  expect(ipc.overlayConfirm).not.toHaveBeenCalled();
  key("Enter");
  await settled();
  expect(ipc.overlayConfirm).toHaveBeenCalledOnce();
});

test("the frame stays on the display and never disappears", async () => {
  key("Enter");
  for (let step = 0; step < 300; step++) { key("ArrowLeft"); key("ArrowDown"); }
  for (let step = 0; step < 300; step++) { key("ArrowLeft", { shiftKey: true }); key("ArrowDown", { shiftKey: true }); }
  key("Enter");
  await settled();
  const { x, y, width, height } = taken();
  expect(x).toBe(0);
  expect(width).toBeGreaterThanOrEqual(10);
  expect(y + height).toBe(innerHeight);
});

test("moving the pointer does not disturb the frame, and dragging replaces it", async () => {
  key("Enter");
  pointer("pointermove", 5, 5);
  key("Enter");
  await settled();
  expect(taken().width).toBeGreaterThan(100);
  key("Enter");
  pointer("pointerdown", 20, 30); pointer("pointermove", 60, 90); pointer("pointerup", 60, 90);
  await settled();
  expect(taken()).toMatchObject({ x: 20, y: 30, width: 40, height: 60 });
});

test("it says what the keys do and where the frame is", () => {
  expect(hint()).toContain("arrow keys");
  key("Enter");
  expect(hint()).toMatch(/^\d+ × \d+ at \d+, \d+/);
  expect(hint()).toContain("Return captures");
  expect(document.getElementById("hint")!.getAttribute("role")).toBe("status");
});

test("Tab goes to the next display", () => {
  expect(key("Tab").defaultPrevented).toBe(true);
  expect(ipc.overlayNext).toHaveBeenCalledOnce();
});

test("Escape cancels with a frame on show", async () => {
  key("Enter");
  key("Escape");
  await settled();
  expect(ipc.overlayCancel).toHaveBeenCalledOnce();
  expect(ipc.overlayConfirm).not.toHaveBeenCalled();
});

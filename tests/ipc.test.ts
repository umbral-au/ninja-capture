// @vitest-environment jsdom
import { beforeEach, expect, test, vi } from "vitest";
import { exportPng, keepCapture } from "../src/shared/ipc";

const invoke = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/api/core", () => ({ invoke }));
vi.mock("@tauri-apps/api/window", () => ({ getCurrentWindow: vi.fn() }));

const png = { arrayBuffer: async () => new Uint8Array([137, 80, 78, 71]).buffer } as Blob;
beforeEach(() => invoke.mockReset());

test("the marks and the picture made from them travel as one message", async () => {
  await exportPng(png, "copy", 7, "naïve ✓");
  const marks = new TextEncoder().encode("naïve ✓");
  expect(invoke).toHaveBeenCalledExactlyOnceWith(
    "export_png",
    new Uint8Array([0, 0, 0, marks.length, ...marks, 137, 80, 78, 71]),
    { headers: { "x-axio-action": "copy", "x-axio-capture": "7" } },
  );
});

test("an unmarked capture says so with an empty length", async () => {
  await keepCapture(png, 8, null);
  expect(invoke).toHaveBeenCalledExactlyOnceWith(
    "keep_capture",
    new Uint8Array([0, 0, 0, 0, 137, 80, 78, 71]),
    { headers: { "x-axio-capture": "8" } },
  );
});

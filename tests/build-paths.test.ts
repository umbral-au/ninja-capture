import { join, resolve } from "node:path";
import { expect, test } from "vitest";
// @ts-expect-error A plain script.
import { buildTarget, folders, leaks, packs, rustflags } from "../scripts/build-paths.mjs";

const named = [["/Users/sam lee", "~"], ["D:\\cargo", "~/.cargo"], ["E:\\work\\capture", "."]];
const app = (text: string, encoding: BufferEncoding = "utf8") =>
  Buffer.concat([Buffer.from([0xff, 1, 2]), Buffer.from(`before${text}after`, encoding)]);

test.each([
  ["this home folder, with a space", "/Users/sam lee/.cargo/registry/a.rs"],
  ["Cargo on another drive", "D:\\cargo\\registry\\a.rs"],
  ["the project on another drive", "E:\\work\\capture\\src-tauri\\a.rs"],
  ["another case and slash", "e:/Work/capture/src-tauri/a.rs"],
  ["doubled backslashes", "E:\\\\work\\\\capture\\\\src-tauri\\\\a.rs"],
  ["somebody else's Mac", "/Users/kim/project/a.rs"],
  ["letters outside English", "/home/søren/project/a.rs"],
  ["somebody else's Windows", "C:\\Users\\kim\\project\\a.rs"],
  ["a build as root", "/root/.cargo/registry/a.rs"],
])("%s is found in both ways of storing text", (_, path) => {
  expect(leaks(app(path), named)).toHaveLength(1);
  expect(leaks(app(path, "utf16le"), named)).toHaveLength(1);
  expect(leaks(app(`a${path}`, "utf16le").subarray(1), named)).toHaveLength(1);
});

test("what a clean app contains is not a leak", () => {
  const clean = ["~/.cargo/registry/a.rs", "./src-tauri/a.rs", "/rustc/0123abcd/library/core/a.rs",
    "https://example.com/root/a", "/root/a.svg", "/Users/", "D:\\cargoship\\a"];
  expect(leaks(app(clean.join("\0")), named)).toEqual([]);
});

test("flags that were set already are kept, in the form Cargo would use", () => {
  const renames = ["--remap-path-prefix=/Users/sam lee=~", "--remap-path-prefix=D:\\cargo=~/.cargo", "--remap-path-prefix=E:\\work\\capture=."];
  const flags = (env: object) => rustflags(env, named).split("\x1f");
  expect(flags({})).toEqual(renames);
  expect(flags({ RUSTFLAGS: "-C  debuginfo=1" })).toEqual(["-C", "debuginfo=1", ...renames]);
  expect(flags({ RUSTFLAGS: "ignored", CARGO_ENCODED_RUSTFLAGS: "--cfg\x1fa b" })).toEqual(["--cfg", "a b", ...renames]);
});

test("only the app that was just built is checked", () => {
  expect(buildTarget(["build"], {})).toBe("");
  expect(buildTarget(["build"], { CARGO_BUILD_TARGET: "a" })).toBe("a");
  for (const args of [["--target", "b"], ["--target=b"], ["-t", "b"], ["--bundles", "app", "-tb", "--no-sign"]]) {
    expect(buildTarget(["build", ...args], { CARGO_BUILD_TARGET: "a" })).toBe("b");
  }
});

test("the folders are the ones in use", () => {
  const [home, cargo, checkout] = ["/home/kim", "/cargo", "/work/capture"].map((folder) => resolve(folder));
  expect(folders({}, home, checkout).map(([folder]: string[]) => folder))
    .toEqual([home, join(home, ".cargo"), checkout]);
  expect(folders({ CARGO_HOME: cargo }, "/", checkout).map(([folder]: string[]) => folder))
    .toEqual([cargo, checkout]);
});

test("every command that makes packages gets the checks", () => {
  for (const args of [["build"], ["bundle", "--bundles", "appimage"], ["-v", "build", "--target", "x"]]) expect(packs(args)).toBe(true);
  for (const args of [["dev"], ["info"], ["icon", "a.png"], []]) expect(packs(args)).toBe(false);
});

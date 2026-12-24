import { existsSync, readFileSync } from "node:fs";
import { resolve } from "node:path";
import { expect, test } from "vitest";
// @ts-expect-error A plain script.
import { covered, problems, render } from "../scripts/notices.mjs";

const text = (name: string) => readFileSync(resolve("scripts/notices", name), "utf8");
const mit = text("mit.txt");
const apache = text("gl.txt");
const part = (over = {}) => ({ name: "a 1.0.0", licence: "MIT", texts: [mit], ...over });

test.each([
  ["MIT", [mit], true],
  ["MIT", [apache], false],
  ["MIT OR Apache-2.0", [apache], true],
  ["MIT/Apache-2.0", [mit], true],
  ["MIT AND Apache-2.0", [mit], false],
  ["MIT AND Apache-2.0", [mit, apache], true],
  ["(MIT OR Apache-2.0) AND BSL-1.0", [mit, apache], false],
  ["Apache-2.0 WITH LLVM-exception", [apache], true],
  // A sentence that names a licence is not its text.
  ["MIT OR Apache-2.0", ["Licensed under MIT or http://www.apache.org/licenses/LICENSE-2.0"], false],
  ["MIT", [], false],
])("%s with those texts is covered: %#", (licence, texts, expected) => {
  expect(covered(licence, texts)).toBe(expected);
});

test("a part without its licence text, or with an unknown licence, is a problem", () => {
  expect(problems([part()])).toEqual([]);
  expect(problems([part({ texts: [] })])).toEqual([expect.stringContaining("a 1.0.0")]);
  expect(problems([part({ licence: "GPL-3.0" })])).toEqual([expect.stringContaining("GPL-3.0")]);
  expect(problems([part({ licence: null })])).toEqual([expect.stringContaining("a 1.0.0")]);
});

test("each part names its texts, and a text several parts share is printed once", () => {
  const file = render([["Crates", "", [part(), part({ name: "b 2.0.0", texts: [apache, mit.replaceAll("\n", "\r\n")] })]]]);
  expect(file.match(/Permission is hereby granted/g)).toHaveLength(1);
  expect(file).toMatch(/a 1\.0\.0\n {2}Licence: MIT {3}Text 1\n/);
  expect(file).toMatch(/b 2\.0\.0\n {2}Licence: MIT {3}Texts 1, 2\n/);
  expect(file).not.toContain("\r");
});

test("every package carries the notices and the app's own licence", () => {
  const { bundle } = JSON.parse(readFileSync("src-tauri/tauri.conf.json", "utf8"));
  expect(Object.values(bundle.resources).sort()).toEqual(["LICENSE", "NOTICE", "THIRD-PARTY-NOTICES.txt"]);
  for (const file of Object.keys(bundle.resources)) expect(existsSync(resolve("src-tauri", file))).toBe(true);
});

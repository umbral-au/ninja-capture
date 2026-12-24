import { spawnSync } from "node:child_process";
import { mkdirSync, mkdtempSync, symlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { expect, test } from "vitest";
// @ts-expect-error A plain script.
import { copied, leftOut, owners, packages, packagesFile, prepare, programs, stopped, unlisted, withoutLoader } from "../scripts/appimage.mjs";
// @ts-expect-error A plain script.
import { lockedCrate, sourceFiles } from "../scripts/sources.mjs";

test("a loader that is left out is also gone from GTK's list of loaders", () => {
  const loader = (name: string) => `"libpixbufloader-${name}.so"\n"${name}" 5 "gdk-pixbuf" "" "LGPL"\n"image/${name}" ""\n""\n`;
  const list = `# GdkPixbuf Image Loader Modules file\n#\n${loader("svg")}\n${loader("tiff")}\n${loader("xbm")}\n`;
  expect(withoutLoader(list, "libpixbufloader-tiff.so"))
    .toBe(`# GdkPixbuf Image Loader Modules file\n#\n${loader("svg")}\n${loader("xbm")}\n`);
  expect(() => withoutLoader(list, "libpixbufloader-gone.so")).toThrow("libpixbufloader-gone.so");
});

test("a link to a library that is left out goes with it", () => {
  const folder = mkdtempSync(join(tmpdir(), "axio-"));
  mkdirSync(join(folder, "loaders"));
  for (const file of ["libtiff.so.6", "libz.so.1", "loaders/libpixbufloader-tiff.so"]) writeFileSync(join(folder, file), "");
  symlinkSync("loaders/libpixbufloader-tiff.so", join(folder, "libpixbufloader-tiff.so"));
  symlinkSync("gone", join(folder, "libjbig.so.0"));
  expect(leftOut(folder)).toEqual(["libjbig.so.0", "libpixbufloader-tiff.so", "libtiff.so.6", join("loaders", "libpixbufloader-tiff.so")]);
});

test("the reason our step stopped the build is kept, because Tauri does not show it", () => {
  const folder = mkdtempSync(join(tmpdir(), "axio-"));
  expect(stopped(folder)).toBe("");
  const { status } = spawnSync(process.execPath, ["scripts/appimage.mjs", "finish", folder, folder]);
  expect(status).toBe(1);
  expect(stopped(folder)).toContain("loaders.cache");
});

test("only the files that are Axio Capture's own need no package", () => {
  const own = ["AppRun", "AppRun.wrapped", "Axio Capture.png", "apprun-hooks/linuxdeploy-plugin-gtk.sh", "usr/bin/axio-capture",
    "usr/lib/Axio Capture/LICENSE", "usr/lib/Axio Capture/NOTICE", "usr/lib/Axio Capture/THIRD-PARTY-NOTICES.txt",
    "usr/lib/gdk-pixbuf-2.0/2.10.0/loaders.cache", "usr/lib/gtk-3.0/3.0.0/immodules.cache", "usr/share/applications/Axio Capture.desktop",
    "usr/share/glib-2.0/schemas/gschemas.compiled", "usr/share/icons/hicolor/256x256@2/apps/axio-capture.png"];
  const others = ["other.png", "apprun-hooks/other.sh", "usr/bin/other", "usr/lib/Axio Capture/other.so", "usr/share/applications/other.desktop",
    "usr/share/icons/hicolor/32x32/apps/other.png", "usr/share/icons/Other/index.theme", "usr/lib/other/loaders.cache"];
  expect(copied([...own, ...others])).toEqual(others);
});

test("the source archive needs the list of packages from this build", async () => {
  const tools = mkdtempSync(join(tmpdir(), "axio-"));
  writeFileSync(packagesFile(tools), '[{"source":"old","version":"1","lines":[]}]');
  expect(packages(packagesFile(tools))).toHaveLength(1);
  await prepare(tools, async () => "");
  expect(() => packages(packagesFile(tools))).toThrow("appimage-packages.json");
  writeFileSync(packagesFile(tools), "[]");
  expect(() => packages(packagesFile(tools))).toThrow("appimage-packages.json");
});

test("what a library is and needs comes from readelf", () => {
  const output = `
File: usr/lib/liba.so.1

Dynamic section at offset 0x1 contains 2 entries:
 0x0000000000000001 (NEEDED)             Shared library: [libb.so.2]
 0x0000000000000001 (NEEDED)             Shared library: [libc.so.6]

  GNU                  0x00000014	NT_GNU_BUILD_ID (unique build ID bitstring)
    Build ID: 0123abcd

File: usr/lib/libb.so.2
There is no dynamic section in this file.
`;
  expect(programs(output)).toEqual(new Map([
    ["usr/lib/liba.so.1", { id: "0123abcd", needs: ["libb.so.2", "libc.so.6"] }],
    ["usr/lib/libb.so.2", { id: undefined, needs: [] }],
  ]));
});

test("a file belongs to the package whose copy is the same, not only the same name", () => {
  const search = "liba1:amd64: /usr/lib/x86_64-linux-gnu/liba.so.1\nother, more: /opt/other/liba.so.1\ndiversion by x from: /y\n";
  const same = (_: string, path: string) => path.startsWith("/usr/lib");
  expect(owners(["usr/lib/liba.so.1"], search, same)).toEqual(new Map([["usr/lib/liba.so.1", "liba1:amd64"]]));
  const texts = "a: /usr/share/doc/a/copyright\nb: /usr/share/doc/b/copyright\n";
  expect(owners(["usr/share/doc/b/copyright"], texts, () => true).get("usr/share/doc/b/copyright")).toBe("b");
  expect(() => owners(["usr/lib/liba.so.1"], search, () => false)).toThrow("usr/lib/liba.so.1");
  expect(() => owners(["usr/lib/libz.so.1"], search, same)).toThrow("usr/lib/libz.so.1");
});

test("a file the notices do not list is found", () => {
  const notices = "tiff 4\n  Licence: x   Text 1\n  usr/lib/liba.so.1\n";
  expect(unlisted(["usr/lib/liba.so.1"], notices)).toEqual([]);
  expect(unlisted(["usr/lib/liba.so.1", "usr/lib/liba.so"], notices)).toEqual(["usr/lib/liba.so"]);
});

test("the source archive takes its files and hashes from the package's own description", () => {
  const dsc = "Format: 3.0\nSource: a\nVersion: 1:2.0-1\nChecksums-Sha256:\n aa11 10 a_2.0.orig.tar.xz\n bb22 20 a_2.0-1.debian.tar.xz\nFiles:\n cc33 10 a_2.0.orig.tar.xz\n dd44 20 a_2.0-1.debian.tar.xz\n";
  expect(sourceFiles(dsc, "a", "1:2.0-1")).toEqual([
    { sha256: "aa11", name: "a_2.0.orig.tar.xz" }, { sha256: "bb22", name: "a_2.0-1.debian.tar.xz" },
  ]);
  expect(() => sourceFiles(dsc, "b", "1:2.0-1")).toThrow("b 1:2.0-1");
  expect(() => sourceFiles(dsc, "a", "2.0-1")).toThrow("a 2.0-1");
  expect(() => sourceFiles(dsc.replace(" bb22 20 a_2.0-1.debian.tar.xz\n", ""), "a", "1:2.0-1")).toThrow("a_2.0-1.debian.tar.xz");
  const lock = '[[package]]\nname = "a"\nversion = "1.0.0"\nchecksum = "0a"\n\n[[package]]\nname = "a"\nversion = "2.0.0"\nchecksum = "0b"\n';
  expect(lockedCrate(lock, "a", "2.0.0")).toEqual({ url: "https://static.crates.io/crates/a/a-2.0.0.crate", sha256: "0b" });
});

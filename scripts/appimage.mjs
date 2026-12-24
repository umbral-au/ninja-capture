/**
 * What Tauri does not do for the AppImage: leave out what the app never uses,
 * list every file copied from Ubuntu, and check both in the finished file.
 */
import { execFile, execFileSync, spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import { closeSync, existsSync, mkdirSync, mkdtempSync, openSync, readFileSync, readSync, readdirSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { basename, dirname, join, relative } from "node:path";
import { project } from "./build-paths.mjs";
import { FILE, build } from "./notices.mjs";

// GTK's TIFF loader is all that uses the other three, and the app never opens
// a TIFF. libjbig is under the GPL.
const LOADER = "libpixbufloader-tiff.so";
const UNUSED = [LOADER, "libtiff.so.6", "libLerc.so.4", "libjbig.so.0"];
const LOADERS = "usr/lib/gdk-pixbuf-2.0/2.10.0/loaders.cache";

// Written during the build, or part of Axio Capture itself. Whole names, so
// that nothing else in these folders passes.
const OURS = [
  /^AppRun(\.wrapped)?$/, /^apprun-hooks\/linuxdeploy-plugin-gtk\.sh$/, /^usr\/bin\/axio-capture$/,
  /^Axio Capture\.png$/, /^(usr\/share\/applications\/)?Axio Capture\.desktop$/, /^usr\/share\/icons\/hicolor\/[^/]+\/apps\/axio-capture\.png$/,
  /^usr\/lib\/Axio Capture\/(LICENSE|NOTICE|THIRD-PARTY-NOTICES\.txt)$/, /^usr\/share\/glib-2\.0\/schemas\/gschemas\.compiled$/,
  /^usr\/lib\/(gdk-pixbuf-2\.0\/2\.10\.0\/loaders|gtk-3\.0\/3\.0\.0\/immodules)\.cache$/,
];

// The start program changes without a new name, so the check reads this from it.
const RUNTIME = "fedfad5";
const START = [
  { name: `type2-runtime, commit ${RUNTIME}`, licence: "MIT", files: ["type2-runtime.txt"] },
  { name: "libfuse 3.15.0, with the change in type2-runtime's patches folder", licence: "LGPL-2.1", files: ["libfuse.txt"] },
  { name: "squashfuse 0.5.2", licence: "BSD-2-Clause", files: ["squashfuse.txt"] },
  { name: "zstd", licence: "BSD-3-Clause", files: ["zstd.txt"] },
  { name: "zlib", licence: "Zlib", files: ["zlib.txt"] },
  { name: "mimalloc", licence: "MIT", files: ["mimalloc.txt"] },
  { name: "musl", licence: "MIT", files: ["musl.txt"] },
  { name: "AppRun.wrapped, from AppImageKit", licence: "MIT", files: ["appimagekit.txt"] },
  { name: "AppRun, from linuxdeploy", licence: "MIT", files: ["linuxdeploy.txt"] },
  { name: "apprun-hooks, from linuxdeploy-plugin-gtk", licence: "MIT", files: ["linuxdeploy-plugin-gtk.txt"] },
];

/** Tauri downloads the newest one on every build. This one was read. */
export const GTK = {
  url: "https://raw.githubusercontent.com/tauri-apps/linuxdeploy-plugin-gtk/dda522bce37387f1b853d9095713bfaa924c8423/linuxdeploy-plugin-gtk.sh",
  sha256: "7804c9eef13e59bf2783aad9882ef9db8f3f3f9e8d631874b1d348d550a3693f",
};

export async function download({ url, sha256 }) {
  // Not `fetch`, which unpacks the .gz files that Launchpad marks as encoded.
  const data = await new Promise((done, fail) => execFile(
    "curl", ["-fsSL", "--retry", "3", "--proto", "=https", url], { encoding: "buffer", maxBuffer: 2 ** 30 },
    (error, stdout) => error ? fail(error) : done(stdout),
  ));
  if (createHash("sha256").update(data).digest("hex") !== sha256) throw new Error(`${url} is not the file it was`);
  return data;
}

/** GTK's list of picture loaders without one of them. */
export function withoutLoader(list, loader) {
  const start = list.indexOf(`"${loader}"\n`);
  if (start < 0) throw new Error(`${loader} is not in GTK's list of loaders`);
  const end = list.indexOf("\n\n", start);
  return list.slice(0, start) + list.slice(end < 0 ? list.length : end + 2);
}

/** The build ID and the libraries each program needs, from `readelf -Wnd`. */
export function programs(output) {
  return new Map(output.split(/^File: /m).slice(1).map((part) => [
    part.slice(0, part.indexOf("\n")),
    { id: part.match(/Build ID: (\w+)/)?.[1], needs: [...part.matchAll(/\(NEEDED\).*\[(.+)\]/g)].map(([, name]) => name) },
  ]));
}

/** The package of each file, from `dpkg-query -S` and a check of its copy. */
export function owners(files, search, same) {
  const installed = [...search.matchAll(/^(\S+): (\/.*)$/gm)];
  return new Map(files.map((file) => {
    // Many packages have a file called `copyright`, some with the same text.
    const found = installed.filter(([, , path]) => basename(path) === basename(file))
      .sort(([, , a], [, , b]) => Number(b === `/${file}`) - Number(a === `/${file}`))
      .find(([, , path]) => same(file, path));
    if (!found) throw new Error(`${file} is not the same as any installed package's copy`);
    return [file, found[1]];
  }));
}

/** The files that the notices do not name. */
export function unlisted(files, notices) {
  const lines = new Set(notices.split("\n").map((line) => line.trim()));
  return files.filter((file) => !lines.has(file));
}

const inside = (folder, kind) => readdirSync(folder, { recursive: true, withFileTypes: true })
  .filter(kind)
  .map((entry) => relative(folder, join(entry.parentPath, entry.name)))
  .sort();
const filesIn = (folder) => inside(folder, (entry) => entry.isFile());

/** What should not be in the folder, with the links that linuxdeploy makes to it. */
export const leftOut = (folder) => inside(folder, (entry) => UNUSED.includes(entry.name));

export const copied = (files) => files.filter((file) => !OURS.some((own) => own.test(file)));
const run = (program, args, options = {}) =>
  execFileSync(program, args, { encoding: "utf8", maxBuffer: 2 ** 28, env: { ...process.env, LC_ALL: "C" }, ...options });
// readelf fails when one of many files is not a program, and still reads the rest.
const inspect = (paths, cwd) => programs(
  spawnSync("readelf", ["-Wnd", ...paths], { cwd, encoding: "utf8", maxBuffer: 2 ** 28, env: { ...process.env, LC_ALL: "C" } }).stdout,
);
export const packagesFile = (tools) => join(tools, "appimage-packages.json");
const stoppedFile = (tools) => join(tools, "stopped.txt");

/** Why our step stopped the build. Tauri says only that linuxdeploy failed. */
export const stopped = (tools) => existsSync(stoppedFile(tools)) ? readFileSync(stoppedFile(tools), "utf8") : "";

/** The Ubuntu packages of the last AppImage, for the source archive. */
export function packages(path) {
  const found = existsSync(path) ? JSON.parse(readFileSync(path, "utf8")) : [];
  if (found.length === 0) throw new Error(`${basename(path)} names no packages. Build the AppImage first.`);
  return found;
}

/** Put our step where Tauri looks for linuxdeploy's GTK step. */
export async function prepare(tools, get = download) {
  mkdirSync(tools, { recursive: true });
  // From an earlier build.
  for (const file of [stoppedFile(tools), packagesFile(tools)]) rmSync(file, { force: true });
  const executable = { mode: 0o755 };
  writeFileSync(join(tools, "gtk-upstream.sh"), await get(GTK), executable);
  writeFileSync(join(tools, "linuxdeploy-plugin-gtk.sh"), `#!/usr/bin/env bash
set -e
tools="$(dirname "$(readlink -f "$0")")"
"$tools/gtk-upstream.sh" "$@"
if [ "$1" = "--appdir" ]; then
  "$AXIO_NODE" "$AXIO_PROJECT/scripts/appimage.mjs" finish "$2" "$tools"
fi
`, executable);
  process.env.AXIO_NODE = process.execPath;
  process.env.AXIO_PROJECT = project;
}

/** The last step before the folder becomes the AppImage. */
function finish(appdir, tools) {
  for (const file of leftOut(appdir)) rmSync(join(appdir, file));
  writeFileSync(join(appdir, LOADERS), withoutLoader(readFileSync(join(appdir, LOADERS), "utf8"), LOADER));

  const files = copied(filesIn(appdir));
  const search = spawnSync("dpkg-query", ["-S", ...new Set(files.map((file) => `*/${basename(file)}`))],
    { encoding: "utf8", maxBuffer: 2 ** 28, env: { ...process.env, LC_ALL: "C" } }).stdout;
  const here = inspect(files, appdir);
  const missing = [...here].filter(([, { needs }]) => needs.some((name) => UNUSED.includes(name)));
  if (missing.length > 0) throw new Error(`${missing.map(([file]) => file).join(", ")} needs a library that was left out`);
  const names = new Set([...here.keys()].filter((file) => here.get(file).id).map((file) => basename(file)));
  const there = inspect([...search.matchAll(/: (\/.*)$/gm)].map(([, path]) => path).filter((path) => names.has(basename(path)) && existsSync(path)), "/");
  // linuxdeploy rewrites where a library looks for others, so its bytes differ.
  const same = (file, path) => existsSync(path) && (here.get(file)?.id
    ? here.get(file).id === there.get(path)?.id
    : readFileSync(join(appdir, file)).equals(readFileSync(path)));
  const owner = owners(files, search, same);

  const sources = new Map();
  const query = run("dpkg-query", ["-W", "-f", "${binary:Package}\\t${Version}\\t${source:Package}\\t${source:Version}\\n", ...new Set(owner.values())]);
  for (const line of query.trim().split("\n")) {
    const [name, version, source, sourceVersion] = line.split("\t");
    const plain = name.split(":")[0];
    const own = [...owner].filter(([, it]) => it.split(":")[0] === plain).map(([file]) => file);
    const key = `${source} ${sourceVersion}`;
    const part = sources.get(key) ?? { name: key, source, version: sourceVersion, texts: [], lines: [] };
    part.texts.push(readFileSync(`/usr/share/doc/${plain}/copyright`, "utf8"));
    part.lines.push(`From package ${plain} ${version}:`, ...own.map((file) => `  ${file}`));
    sources.set(key, part);
  }
  const ubuntu = [...sources.values()].sort((a, b) => a.name < b.name ? -1 : 1).map((part) => ({
    ...part,
    licence: [...new Set(part.texts.flatMap((text) => [...text.matchAll(/^License:[ \t]*(\S.*)$/gm)].map(([, name]) => name.trim())))].sort().join(", ") || "see its text",
  }));
  const common = "/usr/share/common-licenses";
  const shared = readdirSync(common, { withFileTypes: true }).filter((entry) => entry.isFile())
    .map(({ name }) => ({ name, licence: name, texts: [readFileSync(join(common, name), "utf8")] }));

  const { wrong, file } = build([
    ["The AppImage's start program and scripts", "Only in the AppImage. The source of the first three is in the file named below.",
      START.map(({ files: names, ...part }) => ({ ...part, texts: names.map((name) => readFileSync(join(project, "scripts/notices", name), "utf8")) }))],
    ["The AppImage's libraries and other files from Ubuntu", UBUNTU, ubuntu],
    ["Licences that Ubuntu's texts refer to by name", "", shared],
  ]);
  if (wrong.length > 0) throw new Error(wrong.join("\n"));
  writeFileSync(join(appdir, "usr/lib/Axio Capture", basename(FILE)), file);
  writeFileSync(packagesFile(tools), JSON.stringify(ubuntu.map(({ source, version, lines }) => ({ source, version, lines })), null, 1));
  console.log(`The AppImage's notices list ${files.length} files from ${ubuntu.length} Ubuntu source packages.`);
}

const UBUNTU = `Only in the AppImage. The build changed where the libraries look for each other,
and "/usr" to "././" in libwebkit2gtk. Their program code is unchanged. Their
source is in the third-party-sources file on the release page of this version:
https://github.com/umbral-au/ninja-capture/releases`;

/** Refuse a finished AppImage with a file that its notices do not list. */
export function check(appimage) {
  const start = Buffer.alloc(2 ** 20);
  const handle = openSync(appimage, "r");
  readSync(handle, start, 0, start.length, 0);
  closeSync(handle);
  const runtime = start.toString("latin1").match(/type2-runtime\/commit\/([0-9a-f]{7})/)?.[1];
  if (runtime !== RUNTIME) throw new Error(`The AppImage starts with type2-runtime ${runtime}, not ${RUNTIME}. Read what it is made of, then update scripts/appimage.mjs and scripts/sources.mjs.`);
  const folder = mkdtempSync(join(tmpdir(), "axio-appimage-"));
  try {
    run(appimage, ["--appimage-extract"], { cwd: folder, stdio: ["ignore", "ignore", "inherit"] });
    const root = join(folder, "squashfs-root");
    const files = filesIn(root);
    const wrong = new Set([
      ...leftOut(root),
      ...unlisted(copied(files), readFileSync(join(root, "usr/lib/Axio Capture", basename(FILE)), "utf8")),
    ]);
    if (wrong.size > 0) throw new Error(`The AppImage has files its notices do not list, or that should be left out:\n${[...wrong].join("\n")}`);
    console.log("The AppImage's notices list every file in it.");
  } finally {
    rmSync(folder, { recursive: true, force: true });
  }
}

if (process.argv[1] === import.meta.filename && process.argv[2] === "finish") {
  const [appdir, tools] = process.argv.slice(3);
  try {
    finish(appdir, tools);
  } catch (error) {
    writeFileSync(stoppedFile(tools), error.message);
    throw error;
  }
}

/**
 * Pack the source of the software whose licence asks for it, to go beside the
 * downloads: node scripts/sources.mjs <packages.json> <archive.tar>
 *
 * The packages are the ones `appimage.mjs` found in the AppImage. Ubuntu keeps
 * only the newest version of each, and Launchpad keeps them all.
 */
import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { basename, dirname, join, resolve } from "node:path";
import { GTK, download, packages } from "./appimage.mjs";
import { project } from "./build-paths.mjs";

const OTHERS = {
  "appimage-build": [GTK],
  "appimage-runtime": [
    { url: "https://github.com/AppImage/type2-runtime/archive/fedfad51acc2860b2916a1eef32ba4a500ff31ef.tar.gz", name: "type2-runtime-fedfad5.tar.gz", sha256: "e27ea3c837e9c660e1a9a2993b673ae93bbb53077330efba8654031e302d4e8e" },
    { url: "https://github.com/libfuse/libfuse/releases/download/fuse-3.15.0/fuse-3.15.0.tar.xz", sha256: "70589cfd5e1cff7ccd6ac91c86c01be340b227285c5e200baa284e401eea2ca0" },
    { url: "https://github.com/vasi/squashfuse/archive/0.5.2.tar.gz", name: "squashfuse-0.5.2.tar.gz", sha256: "db0238c5981dabbd80ee09ae15387f390091668ca060a7bc38047912491443d3" },
  ],
  "windows-installers": [
    { url: "https://downloads.sourceforge.net/project/nsis/NSIS%203/3.11/nsis-3.11-src.tar.bz2", sha256: "19e72062676ebdc67c11dc032ba80b979cdbffd3886c60b04bb442cdd401ff4b" },
    { url: "https://github.com/wixtoolset/wix3/archive/refs/tags/wix3141rtm.tar.gz", name: "wix3-wix3141rtm.tar.gz", sha256: "374ec1923954c0df5874964d845c09d887012fbab5aa13d000201d0b9f789d96" },
  ],
};

const README = `Source code for software included in Axio Capture

Licences and copyright notices are in THIRD-PARTY-NOTICES.txt inside the app.
SHA256SUMS lists every file here.

appimage-libraries
  The source of every library and file the AppImage copies from Ubuntu 24.04, one
  folder for each source package, at the version in the AppImage.
  To unpack one on Ubuntu or Debian: dpkg-source -x NAME.dsc

appimage-build
  The script that copied the GTK and WebKitGTK files into the AppImage. The build
  changed where the libraries look for each other. This script also changed "/usr"
  to "././" in libwebkit2gtk. The libraries' program code is unchanged.

appimage-runtime
  The AppImage's start program, with the libfuse and squashfuse it is built from.

windows-installers
  NSIS, used for the setup.exe, and WiX Toolset, used for the msi.

rust
  Crates under the Mozilla Public License, included unchanged in every download.

Which AppImage files come from which source
`;

/** The files that a Debian source package's description names, with their hashes. */
export function sourceFiles(dsc, source, version) {
  const field = (name) => dsc.match(new RegExp(`^${name}: (.+)$`, "m"))?.[1];
  if (field("Source") !== source || field("Version") !== version) throw new Error(`The description of ${source} ${version} is for ${field("Source")} ${field("Version")}`);
  const list = (name) => dsc.match(new RegExp(`^${name}:\\s*\\n((?: .+\\n?)+)`, "m"))[1].trim().split("\n").map((line) => line.trim().split(/\s+/));
  const files = list("Checksums-Sha256").map(([sha256, , name]) => ({ sha256, name }));
  const missing = list("Files").map(([, , name]) => name).filter((name) => !files.some((file) => file.name === name));
  if (missing.length > 0) throw new Error(`The description of ${source} ${version} has no SHA-256 for ${missing.join(", ")}`);
  return files;
}

/** Crates in the lock file that `cargo tree` names, with the hash Cargo checks. */
export function lockedCrate(lock, name, version) {
  const entry = lock.split("[[package]]").find((it) => it.includes(`name = "${name}"\n`) && it.includes(`version = "${version}"\n`));
  return { url: `https://static.crates.io/crates/${name}/${name}-${version}.crate`, sha256: entry.match(/checksum = "(\w+)"/)[1] };
}

async function inTurn(jobs, limit = 6) {
  const rest = jobs.values();
  await Promise.all(Array.from({ length: limit }, async () => {
    for (const job of rest) await job();
  }));
}

async function pack(needed, archive) {
  const work = mkdtempSync(join(dirname(archive), "sources-"));
  const root = join(work, basename(archive, ".tar"));
  const sums = [];
  const save = (path, data) => {
    mkdirSync(dirname(join(root, path)), { recursive: true });
    writeFileSync(join(root, path), data);
    sums.push(`${createHash("sha256").update(data).digest("hex")}  ${path}\n`);
  };
  try {
    const files = Object.entries(OTHERS).flatMap(([folder, items]) => items.map((item) => ({ ...item, path: `${folder}/${item.name ?? basename(item.url)}` })));
    const notices = readFileSync(join(project, "THIRD-PARTY-NOTICES.txt"), "utf8");
    const lock = readFileSync(join(project, "src-tauri/Cargo.lock"), "utf8").replaceAll("\r\n", "\n");
    for (const [, name, version] of notices.matchAll(/Included unchanged\. Source: https:\/\/crates\.io\/crates\/([^/\n]+)\/(\S+)/g)) {
      const crate = lockedCrate(lock, name, version);
      files.push({ ...crate, path: `rust/${basename(crate.url)}` });
    }
    await inTurn(needed.map(({ source, version }) => async () => {
      const name = `${source}_${version.replace(/^\d+:/, "")}`;
      const from = `https://launchpad.net/ubuntu/+archive/primary/+sourcefiles/${source}/${encodeURIComponent(version)}/`;
      const response = await fetch(`${from}${encodeURIComponent(`${name}.dsc`)}`);
      if (!response.ok) throw new Error(`Launchpad answered ${response.status} for ${name}`);
      const dsc = await response.text();
      const described = sourceFiles(dsc, source, version);
      save(`appimage-libraries/${name}/${name}.dsc`, dsc);
      for (const file of described) {
        files.push({ url: from + encodeURIComponent(file.name), sha256: file.sha256, path: `appimage-libraries/${name}/${file.name}` });
      }
    }));
    await inTurn(files.map((file) => async () => save(file.path, await download(file))));
    save("README.txt", `${README}\n${needed.map(({ source, version, lines }) => [`${source} ${version}`, ...lines.map((line) => `  ${line}`), ""].join("\n")).join("\n")}`);
    writeFileSync(join(root, "SHA256SUMS"), sums.sort((a, b) => a.slice(66) < b.slice(66) ? -1 : 1).join(""));
    // No account names or times from the computer that packs it.
    execFileSync("tar", ["--sort=name", "--owner=0", "--group=0", "--numeric-owner", "--mode=u=rw,go=r,a+X", "--mtime=@0", "-cf", archive, "-C", work, basename(root)], { stdio: "inherit" });
    console.log(`${basename(archive)} has ${sums.length} files from ${needed.length} Ubuntu source packages and ${files.length} downloads.`);
  } finally {
    rmSync(work, { recursive: true, force: true });
  }
}

if (process.argv[1] === import.meta.filename) {
  const [list, archive] = process.argv.slice(2).map((path) => resolve(path));
  await pack(packages(list), archive);
}

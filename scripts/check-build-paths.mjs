/** Refuse to bundle an app that contains folder names from the machine that built it. */
import { execFileSync } from "node:child_process";
import { existsSync, readFileSync } from "node:fs";
import { homedir } from "node:os";
import { join } from "node:path";
import { folders, leaks, project } from "./build-paths.mjs";

// Set by `tauri.mjs`, and empty for a build without `--target`.
const target = process.env.AXIO_BUILD_TARGET;

function builtApps() {
  const metadata = JSON.parse(execFileSync(
    "cargo", ["metadata", "--no-deps", "--locked", "--format-version", "1", "--manifest-path", join(project, "src-tauri/Cargo.toml")],
    { encoding: "utf8" },
  ));
  const name = process.platform === "win32" ? "axio-capture.exe" : "axio-capture";
  // Tauri names a target even when none was asked for and the app is in the
  // plain folder. Without the wrapper only looking in both is safe.
  const targets = target === undefined ? [process.env.TAURI_ENV_TARGET_TRIPLE ?? "", ""] : [target];
  return [...new Set(targets)]
    .map((folder) => join(metadata.target_directory, folder, "release", name))
    .filter((path) => existsSync(path));
}

if (process.env.TAURI_ENV_DEBUG === "true") process.exit();
const apps = process.argv.length > 2 ? process.argv.slice(2) : builtApps();
if (apps.length === 0) {
  console.error("There is no release build to check.");
  process.exit(1);
}
for (const app of apps) {
  const found = leaks(readFileSync(app), folders());
  if (found.length === 0) continue;
  // The names stay out of the message, because build logs are public.
  console.error(`${app.replace(homedir(), "~")} contains ${found.length} paths from this or another computer.
${target === undefined
    ? "Build it with `pnpm app:build`, which leaves them out."
    : "Rust was told to leave them out, so look for C code or a file that is built in."}`);
  process.exitCode = 1;
}
if (!process.exitCode) console.log("The app contains no folder names from this computer.");

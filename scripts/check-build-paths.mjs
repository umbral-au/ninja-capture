/** Refuse to bundle an app that contains folder names from the machine that built it. */
import { execFileSync } from "node:child_process";
import { existsSync, readFileSync } from "node:fs";
import { homedir } from "node:os";
import { join } from "node:path";

const HOME_FOLDER = /(?:\/Users\/|\/home\/|[A-Z]:\\Users\\)[\w.-]+[/\\]/gi;

function builtApps() {
  const metadata = JSON.parse(execFileSync(
    "cargo", ["metadata", "--no-deps", "--locked", "--format-version", "1", "--manifest-path", "src-tauri/Cargo.toml"],
    { encoding: "utf8" },
  ));
  const name = process.platform === "win32" ? "axio-capture.exe" : "axio-capture";
  // Tauri names the target even when `--target` was not given and the app is
  // in the plain folder, so look in both.
  return [process.env.TAURI_ENV_TARGET_TRIPLE ?? "", ""]
    .map((target) => join(metadata.target_directory, target, "release", name))
    .filter((path, index, all) => existsSync(path) && all.indexOf(path) === index);
}

if (process.env.TAURI_ENV_DEBUG === "true") process.exit();
const apps = process.argv.length > 2 ? process.argv.slice(2) : builtApps();
if (apps.length === 0) {
  console.error("There is no release build to check.");
  process.exit(1);
}
for (const app of apps) {
  const found = readFileSync(app, "latin1").match(HOME_FOLDER);
  if (!found) continue;
  // The names stay out of the message, because build logs are public.
  console.error(`${app.replace(homedir(), "~")} contains ${found.length} paths from a home folder.
Build it with \`pnpm app:build\`, which leaves them out.`);
  process.exitCode = 1;
}
if (!process.exitCode) console.log("The app contains no home folder paths.");

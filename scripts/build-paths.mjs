/** Which folder names of the building machine an app may not contain. */
import { homedir } from "node:os";
import { join, resolve } from "node:path";
import { parseArgs } from "node:util";

export const project = resolve(import.meta.dirname, "..");

/** The folders that compilers write into an app, with what to call them there. */
export function folders(env = process.env, home = homedir(), checkout = project) {
  const cargo = env.CARGO_HOME ? resolve(checkout, env.CARGO_HOME) : join(home, ".cargo");
  // Rust uses the last one that fits, so the folders inside others come last.
  return [[home, "~"], [cargo, "~/.cargo"], [checkout, "."]]
    // A build in a container can have `/` as its home.
    .filter(([folder]) => resolve(folder) !== resolve(folder, ".."));
}

/** The flags Cargo would have used, and the ones that rename the folders. */
export function rustflags(env, named) {
  // Cargo prefers the encoded form and ignores the plain one then. It also
  // allows spaces. Cargo's own `trim-paths` is not stable yet.
  const flags = env.CARGO_ENCODED_RUSTFLAGS?.split("\x1f") ?? env.RUSTFLAGS?.split(" ") ?? [];
  const renames = named.map(([folder, name]) => `--remap-path-prefix=${folder}=${name}`);
  return [...flags.filter(Boolean), ...renames].join("\x1f");
}

/** Whether a Tauri command makes packages. */
export const packs = (args) => args.some((arg) => arg === "build" || arg === "bundle");

/** The target asked for, or an empty string for the plain release folder. */
export function buildTarget(args, env) {
  const { values } = parseArgs({
    args, strict: false, options: { target: { type: "string", short: "t" } },
  });
  return typeof values.target === "string" ? values.target : env.CARGO_BUILD_TARGET ?? "";
}

/** Every path in `app` inside one of the folders, or in anybody's home folder. */
export function leaks(app, named) {
  const plain = (text) => text.replace(/[\\/]+/g, "/");
  const own = named.map(([folder]) => RegExp.escape(plain(folder)));
  const path = new RegExp(
    `(?:${[...own, "/(?:Users|home)/[\\p{L}\\p{N}._-]+", "/root/\\.(?:cargo|rustup)"].join("|")})/`, "giu",
  );
  // Windows also stores text two bytes at a time, from an even or odd place.
  const texts = [app.toString("utf8"), app.toString("utf16le"), app.subarray(1).toString("utf16le")];
  return texts.flatMap((text) => plain(text).match(path) ?? []);
}

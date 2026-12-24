/**
 * Run the Tauri CLI. Release builds keep this machine's folder names out, and
 * AppImages list what they copy from Ubuntu.
 */
import { execFileSync } from "node:child_process";
import { existsSync, readdirSync } from "node:fs";
import { join } from "node:path";
import cli from "@tauri-apps/cli";
import { check, prepare, stopped } from "./appimage.mjs";
import { buildTarget, folders, project, rustflags } from "./build-paths.mjs";

const args = process.argv.slice(2);

async function build() {
  process.env.CARGO_ENCODED_RUSTFLAGS = rustflags(process.env, folders());
  process.env.AXIO_BUILD_TARGET = buildTarget(args, process.env);
  if (process.platform !== "linux") return cli.run(args, "pnpm tauri");

  const { target_directory: target } = JSON.parse(execFileSync(
    "cargo", ["metadata", "--no-deps", "--locked", "--format-version", "1"], { cwd: join(project, "src-tauri"), encoding: "utf8" },
  ));
  const tools = join(target, ".tauri");
  await prepare(tools);
  await cli.run(args, "pnpm tauri").catch((error) => {
    throw new Error(`${error.message}\n${stopped(tools)}`.trim());
  });
  const folder = join(target, process.env.AXIO_BUILD_TARGET, "release/bundle/appimage");
  const built = existsSync(folder) ? readdirSync(folder).filter((name) => name.endsWith(".AppImage")) : [];
  for (const name of built) check(join(folder, name));
}

(args[0] === "build" ? build() : cli.run(args, "pnpm tauri")).catch((error) => {
  cli.logError(error.message);
  process.exit(1);
});

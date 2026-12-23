/** Run the Tauri CLI, keeping this machine's folder names out of release builds. */
import cli from "@tauri-apps/cli";
import { buildTarget, folders, rustflags } from "./build-paths.mjs";

const args = process.argv.slice(2);
if (args[0] === "build") {
  process.env.CARGO_ENCODED_RUSTFLAGS = rustflags(process.env, folders());
  process.env.AXIO_BUILD_TARGET = buildTarget(args, process.env);
}
cli.run(args, "pnpm tauri").catch((error) => {
  cli.logError(error.message);
  process.exit(1);
});

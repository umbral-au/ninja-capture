/** Run the Tauri CLI, keeping this machine's folder names out of release builds. */
import { homedir } from "node:os";
import cli from "@tauri-apps/cli";

const args = process.argv.slice(2);
if (args[0] === "build") {
  const flags = process.env.RUSTFLAGS?.split(" ").filter(Boolean) ?? [];
  // Cargo's own `trim-paths` is not stable yet. This form allows spaces.
  process.env.CARGO_ENCODED_RUSTFLAGS = [...flags, `--remap-path-prefix=${homedir()}=~`].join("\x1f");
}
cli.run(args, "pnpm tauri").catch((error) => {
  cli.logError(error.message);
  process.exit(1);
});

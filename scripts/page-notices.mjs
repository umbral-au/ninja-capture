/** Stop the build when a page uses a package that the notices do not name. */
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { FILE } from "./notices.mjs";

/** The package and version a module comes from. The innermost folder counts. */
function origin(module) {
  const folder = module.replaceAll("\\", "/").match(/^\0?(.*\/node_modules\/(?:@[^/]+\/)?[^/]+)\//)?.[1];
  if (!folder) return [];
  const { name, version } = JSON.parse(readFileSync(join(folder, "package.json"), "utf8"));
  return [`${name} ${version}`];
}

export const named = (notices = () => readFileSync(FILE, "utf8")) => ({
  name: "named-in-the-notices",
  apply: "build",
  generateBundle() {
    const lines = new Set(notices().split(/\r?\n/));
    const missing = new Set([...this.getModuleIds()].flatMap(origin).filter((name) => !lines.has(name)));
    if (missing.size > 0) this.error(`The app's pages use ${[...missing].join(", ")}, which THIRD-PARTY-NOTICES.txt does not name.`);
  },
});

// @vitest-environment node
import { mkdirSync, mkdtempSync, realpathSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { build } from "vite";
import { expect, test } from "vitest";
// @ts-expect-error A plain script.
import { named } from "../scripts/page-notices.mjs";

const bundle = (files: Record<string, string>, notices: string) => {
  const root = realpathSync(mkdtempSync(join(tmpdir(), "axio-")));
  for (const [path, text] of Object.entries(files)) {
    mkdirSync(dirname(join(root, path)), { recursive: true });
    writeFileSync(join(root, path), text);
  }
  return build({ configFile: false, logLevel: "silent", root, plugins: [named(() => notices)], build: { write: false, rollupOptions: { input: join(root, "main.js") } } });
};
const inside = (folder: string, name: string, version: string, code: string) => ({
  [`${folder}/package.json`]: JSON.stringify({ name, version, main: "index.js" }), [`${folder}/index.js`]: code,
});

test("a page cannot use a package, or a version of it, that the notices do not name", async () => {
  const files = {
    "main.js": 'import a from "@x/a"; console.log(a);',
    ...inside("node_modules/@x/a", "@x/a", "1.0.0", 'export { default } from "b";'),
    ...inside("node_modules/b", "b", "1.0.0", "export default 1;"),
    ...inside("node_modules/@x/a/node_modules/b", "b", "2.0.0", "export default 2;"),
  };
  await expect(bundle(files, "@x/a 1.0.0\nb 2.0.0\n")).resolves.toBeDefined();
  await expect(bundle(files, "@x/a 1.0.0\nb 1.0.0\n")).rejects.toThrow("b 2.0.0");
  await expect(bundle(files, "b 2.0.0\n")).rejects.toThrow("@x/a 1.0.0");
});

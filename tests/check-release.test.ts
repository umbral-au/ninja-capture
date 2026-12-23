import { spawnSync } from "node:child_process";
import { expect, test } from "vitest";

const script = "scripts/check-release.py";

test("the release check names the Python it needs", () => {
  // Pose as macOS's own Python, which has no tomllib.
  const pose = `import runpy, sys
sys.version_info = (3, 9, 6)
sys.modules["tomllib"] = None
runpy.run_path("${script}")`;
  const { status, stderr } = spawnSync("python3", ["-c", pose], { encoding: "utf8" });
  expect(stderr.trim()).toMatch(/^check-release\.py needs Python 3\.11 or newer, not 3\.9 at \S.*$/);
  expect(status).toBe(1);
});

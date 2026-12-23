"""Check package versions and supply the current changelog entry to the draft."""
import json
import os
from pathlib import Path
import re
import sys

if sys.version_info < (3, 11):
    found = "{}.{}".format(*sys.version_info)
    sys.exit(f"check-release.py needs Python 3.11 or newer, not {found} at {sys.executable}")

import tomllib

root = Path(__file__).resolve().parents[1]
rust = root / "src-tauri"
version = json.loads((root / "package.json").read_text(encoding="utf-8"))["version"]
config = json.loads((rust / "tauri.conf.json").read_text(encoding="utf-8"))
manifest = tomllib.loads((rust / "Cargo.toml").read_text(encoding="utf-8"))["package"]
locked = tomllib.loads((rust / "Cargo.lock").read_text(encoding="utf-8"))["package"]
versions = {
    "tauri.conf.json": config["version"],
    "Cargo.toml": manifest["version"],
    "Cargo.lock": next((p["version"] for p in locked if p["name"] == manifest["name"]), None),
}
for name, actual in versions.items():
    if actual != version:
        sys.exit(f"{name} version {actual} differs from package.json {version}")
if len(sys.argv) > 1 and sys.argv[1:] != [f"v{version}"]:
    sys.exit(f"Expected release tag v{version}, got {sys.argv[1:]}")

repository = manifest["repository"]
if slug := os.environ.get("RELEASE_REPOSITORY"):
    if repository != f"https://github.com/{slug}":
        sys.exit(f"Cargo.toml repository does not match the release repository {slug}")
if config["plugins"]["updater"]["endpoints"] != [f"{repository}/releases/latest/download/latest.json"]:
    sys.exit("The updater feed must point to the package repository")

changelog = (root / "CHANGELOG.md").read_text(encoding="utf-8")
sections = re.split(r"^## ", changelog, maxsplit=2, flags=re.MULTILINE)
heading, _, notes = (sections[1] if len(sections) > 1 else "").partition("\n")
if heading.split()[:1] != [version] or not notes.strip():
    sys.exit(f"Expected release notes for {version} at the top of CHANGELOG.md")

if output := os.environ.get("GITHUB_OUTPUT"):
    # Encode multi-line Markdown as one workflow output, decoded by fromJSON.
    with open(output, "a", encoding="utf-8") as stream:
        print("notes=" + json.dumps(notes.strip()), file=stream)
print("Release versions, updater feed and notes agree:", version)

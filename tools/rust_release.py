"""Turns a Python suite app's repository into the release repo of its Rust port (as done for Quire and Ligature):
writes scripts/build_deb.sh and .github/workflows/build.yml from Ligature's, for another app.

    python3 tools/rust_release.py facet Facet        (from suite-rs; ../facet must exist)
Keeps the .deb name and /opt/<app>/<App> layout and the installer's AppId, so Quay upgrades in place.
Then: suite-rs.ref, version in __init__.py, CHANGELOG + metainfo <release>, README line, tag."""
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
TEMPLATE = ROOT.parent / "ligature"


def main(app: str, App: str):
    repo = ROOT.parent / app
    for rel in ("scripts/build_deb.sh", ".github/workflows/build.yml"):
        text = (TEMPLATE / rel).read_text()
        text = text.replace("Ligature", App).replace("ligature", app)
        if rel.endswith(".yml"):
            text = text.replace("frozen at 0.22", "frozen at its last Python version")
        if rel.endswith(".sh"):
            text = text.replace("Section: graphics", "Section: graphics")
        (repo / rel).write_text(text)
    (repo / "scripts/build_deb.sh").chmod(0o755)
    print("wrote", repo / "scripts/build_deb.sh", repo / ".github/workflows/build.yml")


main(sys.argv[1], sys.argv[2])

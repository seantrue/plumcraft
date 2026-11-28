"""The NuGet packages a published .NET app carries, with their licence texts.

    nuget_notices.py ASSETS_JSON PUBLISH_DIR REPO_ROOT >> THIRD-PARTY.txt

ASSETS_JSON is the app project's `obj/project.assets.json` after a restore; PUBLISH_DIR the folder
`dotnet publish` wrote. A package counts when one of its files is in PUBLISH_DIR (so build tools,
reference packs and runtimes the app doesn't use are left out); that covers the .NET runtime pack of a
self-contained app, which the assets file names among its download dependencies. Each package's
licence and notice files are printed from the NuGet cache. A package that publishes none (Win2D names
a web page) gets the copy tracked in the repository if there is one (`OTHER`), and otherwise its
licence expression or URL, marked, so the gap is seen.
"""

import json
import sys
from pathlib import Path

# The files in a package's folder that are its licence or notices.
NAMES = ("LICENSE", "LICENCE", "NOTICE", "THIRD-PARTY-NOTICES", "THIRDPARTYNOTICES", "COPYING")
# Shipped files only: what a package puts beside the app.
SHIPPED = {".dll", ".exe", ".winmd", ".pri"}
# Licences a package names only by URL, kept in the repository (as the core's acknowledgements carry them).
OTHER = {"microsoft.graphics.win2d": "crates/editor-core/acknowledgements/other/win2d-license.txt"}


def packages(assets: dict) -> list[tuple[str, str]]:
    """(name, version) of every package the restore used, and every download dependency (runtime packs)."""
    found = {tuple(k.split("/", 1)) for k, v in assets["libraries"].items() if v.get("type") == "package"}
    for fw in assets["project"].get("frameworks", {}).values():
        for d in fw.get("downloadDependencies", []):
            found.add((d["name"], d["version"].strip("[]").split(",")[0].strip()))
    return sorted(found, key=lambda p: p[0].lower())


def shipped(folder: Path, published: set[str]) -> bool:
    """Whether any file the package holds is among the published files (by name)."""
    return any(p.suffix.lower() in SHIPPED and p.name.lower() in published for p in folder.rglob("*") if p.is_file())


def licence_files(folder: Path) -> list[Path]:
    files = [p for p in folder.iterdir() if p.is_file() and p.stem.upper().replace("_", "-").startswith(NAMES)]
    return sorted(files, key=lambda p: p.name.lower())


def nuspec_licence(folder: Path) -> str:
    """The nuspec's licence expression or URL, read as text (no XML parser for one field)."""
    for spec in folder.glob("*.nuspec"):
        text = spec.read_text("utf-8", "replace")
        for tag in ("license", "licenseUrl"):
            start = text.find(f"<{tag}")
            if start >= 0:
                start = text.find(">", start) + 1
                end = text.find(f"</{tag}>", start)
                if end > start:
                    return text[start:end].strip()
    return "no licence stated"


def main() -> int:
    sys.stdout.reconfigure(encoding="utf-8")
    assets_path, publish, root = Path(sys.argv[1]), Path(sys.argv[2]), Path(sys.argv[3])
    assets = json.loads(assets_path.read_text("utf-8-sig"))
    cache = Path(next(iter(assets["packageFolders"])))
    published = {p.name.lower() for p in publish.rglob("*") if p.is_file()}
    rows = []
    for name, version in packages(assets):
        folder = cache / name.lower() / version.lower()
        if folder.is_dir() and shipped(folder, published):
            rows.append((name, version, folder))
    print(f"NuGet packages in Plummer's folder: {len(rows)}.")
    print("Plummer uses them unmodified, as NuGet delivers them (nuget.org, under the name and version below).\n")
    unmarked = 0
    for name, version, folder in rows:
        print("=" * 78)
        print(f"{name} {version}: {nuspec_licence(folder)}")
        files = licence_files(folder)
        if not files and name.lower() in OTHER:
            files = [root / OTHER[name.lower()]]
        if not files:
            unmarked += 1
            print("(the package carries no licence text: it names the licence above)")
        for f in files:
            print(f"\n--- {f.name}\n")
            print(f.read_text("utf-8", "replace").replace("\r\n", "\n").rstrip())
        print()
    print(f"{len(rows)} NuGet packages, {unmarked} with no licence text.", file=sys.stderr)
    return 0


if __name__ == "__main__":
    sys.exit(main())

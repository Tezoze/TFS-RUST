"""Writes the licences of the crates in the Windows server: third_party.py <output file>."""

import json
import pathlib
import subprocess
import sys

TARGET = "x86_64-pc-windows-msvc"
NAMES = ("licen", "copying", "copyright", "notice", "unlicense")


def texts(folder: pathlib.Path) -> list[str]:
    files = sorted(f for f in folder.iterdir() if f.is_file() and f.name.lower().startswith(NAMES))
    return [f.read_text("utf-8", "replace").strip() for f in files]


def main() -> None:
    command = ["cargo", "metadata", "--format-version", "1", "--locked", "--filter-platform", TARGET]
    data = json.loads(subprocess.run(command, check=True, capture_output=True, encoding="utf-8").stdout)
    packages = {p["id"]: p for p in data["packages"]}
    nodes = {n["id"]: n for n in data["resolve"]["nodes"]}
    todo, seen = [data["resolve"]["root"]], set()
    while todo:
        node = todo.pop()
        if node in seen:
            continue
        seen.add(node)
        todo += [d["pkg"] for d in nodes[node]["deps"] if any(k["kind"] != "dev" for k in d["dep_kinds"])]

    # Each text once, under all the crates that have it.
    owners: dict[str, list[str]] = {}
    for package in sorted((packages[i] for i in seen), key=lambda p: (p["name"], p["version"])):
        if package["source"] is None:
            continue
        folder = pathlib.Path(package["manifest_path"]).parent
        found = texts(folder)
        if package["name"] == "luajit-src":
            found += texts(folder / "luajit2")
        name = f"{package['name']} {package['version']} ({package['license']})"
        for text in found or ["(The package has no licence file; its licence is the one named above.)"]:
            owners.setdefault(text, []).append(name)
    assert any("Mike Pall" in text for text in owners), "LuaJIT's licence was not found"

    line = "=" * 80
    parts = [f"{line}\n" + "\n".join(names) + f"\n{line}\n\n{text}\n" for text, names in owners.items()]
    pathlib.Path(sys.argv[1]).write_text("\n".join(parts), "utf-8")


main()

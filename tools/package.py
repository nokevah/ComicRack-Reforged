import hashlib
import sys
import tomllib
from pathlib import Path
from zipfile import ZipFile, ZIP_DEFLATED

version = tomllib.loads(Path("Cargo.toml").read_text())["package"]["version"]
prefix = f"ComicRack-Reforged-{version}"
out = Path("dist")
out.mkdir(exist_ok=True)

if sys.argv[1] == "dependencies":
    import subprocess
    import os

    tree = subprocess.check_output([
        "cargo", "tree", "--locked", "--target", "x86_64-pc-windows-msvc",
        "--edges", "normal,build", "--prefix", "none", "--format", "{p}"
    ], encoding="utf8")
    cache = Path(os.environ.get("CARGO_HOME", Path.home() / ".cargo")) / "registry/cache"
    hashes = {f"{p['name']}-{p['version']}": p["checksum"]
              for p in tomllib.loads(Path("Cargo.lock").read_text())["package"]
              if "checksum" in p}
    notices = Path("THIRD-PARTY-NOTICES.txt").read_text("utf8")
    packages = set()
    for line in tree.splitlines()[1:]:
        name, release = line.split()[:2]
        packages.add(name + "-" + release.removeprefix("v"))
    if not packages:
        raise ValueError("Empty dependency list")
    with ZipFile(out / f"{prefix}-dependencies.zip", "w") as z:
        for key in sorted(packages):
            crate = next(cache.glob(f"index.crates.io-*/{key}.crate"))
            if hashlib.sha256(crate.read_bytes()).hexdigest() != hashes[key]:
                raise ValueError(f"Checksum mismatch for {key}")
            if key + " | " not in notices:
                raise ValueError(f"Refresh licence notices for {key}")
            z.write(crate, crate.name)
elif sys.argv[1] == "package":
    folder = Path(sys.argv[2])
    binary = out / f"{prefix}-windows-x64.zip"
    sources = out / f"{prefix}-dependencies.zip"
    with ZipFile(binary, "w", ZIP_DEFLATED) as z:
        for name in ["reforged.exe", "reforged-cli.exe"]:
            z.write(folder / name, name)
        for name in ["README.md", "LICENSE", "ACKNOWLEDGEMENTS.md", "SECURITY.md",
                     "THIRD-PARTY-NOTICES.txt", "assets/Inter-LICENSE.txt", "assets/LICENSE-LUCIDE"]:
            z.write(name)
        for file in [*Path("docs").glob("*.md"), *Path("docs/art").glob("*.svg")]:
            z.write(file)
    with (out / "SHA256SUMS.txt").open("w", encoding="ascii", newline="\n") as sums:
        for archive in [binary, sources]:
            with ZipFile(archive) as z:
                if z.testzip() is not None:
                    raise ValueError("Archive validation failed")
            sums.write(hashlib.sha256(archive.read_bytes()).hexdigest() + "  " + archive.name + "\n")
else:
    raise ValueError("Expected dependencies or package")

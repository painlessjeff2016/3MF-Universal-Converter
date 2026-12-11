#!/usr/bin/env python3
"""Create and verify portable release archives using only the standard library."""
import argparse
import hashlib
import io
import json
import platform
import re
import shutil
import subprocess
import tarfile
import tempfile
import tomllib
import zipfile
from pathlib import Path, PurePosixPath

ROOT = Path(__file__).resolve().parents[1]
APP = "3MF-Universal-Converter"


def digest(data):
    return hashlib.sha256(data).hexdigest()


def build(kind, system, binaries, output, commit, root=ROOT):
    if system not in ("Linux", "Windows") or kind not in ("rust", "python"):
        raise ValueError("Only Linux/Windows Rust or Python packages are supported")
    if not re.fullmatch(r"[0-9a-f]{40}", commit):
        raise ValueError("A full source commit SHA is required")
    version = tomllib.loads((root / "Cargo.toml").read_text())["workspace"]["package"]["version"]
    if not re.fullmatch(r"\d+\.\d+\.\d+(?:-[A-Za-z0-9.-]+)?", version):
        raise ValueError("Invalid workspace release version")
    suffix = ".exe" if system == "Windows" else ""
    name = APP + ("-Python" if kind == "python" else "")
    folder = f"{name}-{version}-{system}-x86_64"
    executables = [name + suffix]
    source = ("3mf-universal-converter" if kind == "rust" else APP) + suffix
    files = {executables[0]: (binaries / source).read_bytes()}
    if kind == "rust":
        executables.append("3mf-convert" + suffix)
        files[executables[1]] = (binaries / executables[1]).read_bytes()
    for asset in ("universal-icon.png", "universal-icon.ico"):
        files["assets/" + asset] = (root / "assets" / asset).read_bytes()
    files["LICENSE"] = (root / "LICENSE").read_bytes()
    files["README.txt"] = (
        f"{APP} {version} — {'Rust (recommended)' if kind == 'rust' else 'Python fallback'}\n\n"
        f"Launch {executables[0]} from this folder. No installation is performed.\n"
        + ("The Python runtime is bundled; installing Python is not required.\n" if kind == "python"
           else "No Python runtime is required. The 3mf-convert CLI is included.\n")
        + "\nChoose a trusted OrcaSlicer reference for your printer, add source 3MF projects,\n"
        "then convert. Open results as projects in OrcaSlicer and reslice before printing.\n"
        "Original projects are never overwritten. Review conversion warnings.\n\n"
        "Linux: x86_64, glibc 2.35 or newer; a graphical desktop is required.\n"
        "The Rust GUI needs OpenGL 2.0+ and the X11/Wayland runtime libraries.\n"
        "KDE/GNOME file dialogs use the desktop's XDG portal.\n"
        "Windows: x86_64 Windows 10/11; the Rust GUI uses Direct3D 12.\n"
        "The Python fallback uses separate executable/package names and preferences.\n\n"
        "Project: https://github.com/painlessjeff2016/3MF-Universal-Converter\n"
    ).encode()
    metadata = dict(version=version, commit=commit, engine=kind, system=system,
                    architecture="x86_64", folder=folder, executables=executables,
                    files={p: digest(data) for p, data in files.items()})
    files["release.json"] = (json.dumps(metadata, indent=2) + "\n").encode()
    output.mkdir(parents=True, exist_ok=True)
    extension = ".zip" if system == "Windows" else ".tar.gz"
    archive = output / f"{name}-{system}-x86_64{extension}"
    # Exclusive creation protects an existing package from an accidental rebuild.
    with archive.open("xb") as stream:
        if system == "Windows":
            with zipfile.ZipFile(stream, "w", zipfile.ZIP_DEFLATED) as z:
                for path, data in sorted(files.items()):
                    z.writestr(f"{folder}/{path}", data)
        else:
            with tarfile.open(fileobj=stream, mode="w:gz") as t:
                for path, data in sorted(files.items()):
                    entry = tarfile.TarInfo(f"{folder}/{path}")
                    entry.size = len(data)
                    entry.mode = 0o755 if path in executables else 0o644
                    t.addfile(entry, io.BytesIO(data))
    verify(archive)
    (output / (archive.name + ".sha256")).write_text(
        f"{digest(archive.read_bytes())}  {archive.name}\n", encoding="utf-8")
    return archive


def verify(archive):
    files = {}
    def add(name, size, reader):
        path = PurePosixPath(name)
        if path.is_absolute() or ".." in path.parts or "\\" in name or ":" in name:
            raise ValueError("Unsafe archive path")
        if len(path.parts) < 2 or name in files or size > 512 * 1024 * 1024:
            raise ValueError("Invalid or duplicate archive member")
        files[name] = reader.read()
    if archive.suffix == ".zip":
        with zipfile.ZipFile(archive) as z:
            for entry in z.infolist():
                with z.open(entry) as stream:
                    add(entry.filename, entry.file_size, stream)
    else:
        with tarfile.open(archive, "r:gz") as t:
            for entry in t:
                if not entry.isfile():
                    raise ValueError("Release archives may contain only regular files")
                with t.extractfile(entry) as stream:
                    add(entry.name, entry.size, stream)
    manifests = [p for p in files if p.endswith("/release.json")]
    if len(manifests) != 1:
        raise ValueError("Expected one release manifest")
    meta = json.loads(files[manifests[0]])
    prefix = meta["folder"] + "/"
    if manifests[0] != prefix + "release.json":
        raise ValueError("Manifest folder does not match archive")
    expected = {prefix + p: sha for p, sha in meta["files"].items()}
    if set(files) != set(expected) | {manifests[0]}:
        raise ValueError("Archive members differ from the manifest")
    if any(digest(files[p]) != sha for p, sha in expected.items()):
        raise ValueError("Package member checksum mismatch")
    for executable in meta["executables"]:
        if prefix + executable not in expected or "/" in executable:
            raise ValueError("Invalid executable in manifest")
    return meta, files


def smoke(archive):
    meta, files = verify(archive)
    if meta["system"] != platform.system():
        raise ValueError("Smoke tests must run on the package's target OS")
    with tempfile.TemporaryDirectory() as directory:
        root = Path(directory)
        for name, data in files.items():
            path = root / name
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_bytes(data)
        folder = root / meta["folder"]
        for executable in meta["executables"]:
            (folder / executable).chmod(0o755)
        subprocess.run([str(folder / meta["executables"][0]), "--selftest"],
                       cwd=folder, check=True, timeout=150)
        if meta["engine"] == "rust":
            subprocess.run([str(folder / meta["executables"][1]), "--version"],
                           cwd=folder, check=True, timeout=15)


def collect(source, output, commit):
    archives = sorted(p for p in source.rglob("*") if p.name.endswith((".zip", ".tar.gz")))
    seen = set()
    names = set()
    versions = set()
    for archive in archives:
        meta, _ = verify(archive)
        checksum = archive.with_name(archive.name + ".sha256").read_text().strip()
        if checksum != f"{digest(archive.read_bytes())}  {archive.name}":
            raise ValueError("Archive checksum mismatch")
        key = (meta["engine"], meta["system"], meta["architecture"])
        if key in seen or archive.name in names or meta["commit"] != commit:
            raise ValueError("Duplicate package or unexpected source commit")
        seen.add(key)
        names.add(archive.name)
        versions.add(meta["version"])
    required = {(e, s, "x86_64") for e in ("rust", "python") for s in ("Linux", "Windows")}
    if seen != required or len(versions) != 1:
        raise ValueError("Expected matching Rust and Python packages for Linux and Windows")
    output.mkdir(parents=True, exist_ok=True)
    sums = []
    for archive in archives:
        destination = output / archive.name
        with destination.open("xb") as stream, archive.open("rb") as source_stream:
            shutil.copyfileobj(source_stream, stream)
        sums.append(f"{digest(destination.read_bytes())}  {destination.name}")
    with (output / "SHA256SUMS").open("x", encoding="utf-8", newline="\n") as stream:
        stream.write("\n".join(sums) + "\n")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    sub = parser.add_subparsers(dest="action", required=True)
    p = sub.add_parser("build")
    p.add_argument("--kind", choices=("rust", "python"), required=True)
    p.add_argument("--binaries", type=Path, required=True)
    p.add_argument("--output", type=Path, default=ROOT / "dist/release")
    p.add_argument("--commit", required=True)
    p = sub.add_parser("smoke")
    p.add_argument("archive", type=Path)
    p = sub.add_parser("collect")
    p.add_argument("--source", type=Path, required=True)
    p.add_argument("--output", type=Path, required=True)
    p.add_argument("--commit", required=True)
    args = parser.parse_args()
    if args.action == "build":
        if platform.machine().lower() not in ("amd64", "x86_64"):
            parser.error("Only x86_64 release builds are supported")
        print(build(args.kind, platform.system(), args.binaries, args.output, args.commit))
    elif args.action == "smoke":
        smoke(args.archive.resolve())
    else:
        collect(args.source, args.output, args.commit)


if __name__ == "__main__":
    main()

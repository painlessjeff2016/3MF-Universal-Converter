#!/usr/bin/env python3
"""Assemble a draft release from successful main CI artifacts; never publish."""
import argparse
import json
import os
from pathlib import Path
import subprocess
import tempfile
import tomllib

try:
    from tools import package_release
except ModuleNotFoundError:
    import package_release


def gh(*args):
    return subprocess.run(["gh", *args], check=True, capture_output=True, text=True).stdout


def successful_run(repo, workflow, commit):
    data = json.loads(gh("api", "-X", "GET", f"repos/{repo}/actions/workflows/{workflow}/runs",
                         "-f", f"head_sha={commit}", "-f", "event=push", "-f", "per_page=100"))
    runs = [r for r in data["workflow_runs"] if r["head_sha"] == commit and r["head_branch"] == "main"]
    if not runs or runs[0]["status"] != "completed" or runs[0]["conclusion"] != "success":
        raise ValueError(f"Latest {workflow} run for {commit} must have succeeded on main")
    return str(runs[0]["id"])


def prepare(repo, commit):
    version = tomllib.loads((package_release.ROOT / "Cargo.toml").read_text())["workspace"]["package"]["version"]
    tag = "v" + version
    notes = package_release.ROOT / "release-notes" / (tag + ".md")
    if not notes.is_file():
        raise ValueError(f"Missing reviewed release notes: {notes}")
    main = json.loads(gh("api", f"repos/{repo}/commits/main"))
    if main["sha"] != commit:
        raise ValueError("Only the current main commit can be prepared")
    runs = {
        "rust": successful_run(repo, "rust-engine.yml", commit),
        "python": successful_run(repo, "universal-build.yml", commit),
    }
    try:
        existing = json.loads(gh("release", "view", tag, "--repo", repo,
                                 "--json", "isDraft,targetCommitish,url"))
    except subprocess.CalledProcessError:
        existing = None
    if existing and (not existing["isDraft"] or existing["targetCommitish"] != commit):
        raise ValueError("Refusing to change a published release or a draft for another commit")
    with tempfile.TemporaryDirectory() as directory:
        root = Path(directory)
        for engine, run in runs.items():
            for system in ("Linux", "Windows"):
                fallback = "-Python" if engine == "python" else ""
                artifact = f"{package_release.APP}{fallback}-{system}-x86_64"
                gh("run", "download", run, "--repo", repo, "--name", artifact,
                   "--dir", str(root / "incoming" / f"{engine}-{system}"))
        output = root / "release"
        package_release.collect(root / "incoming", output, commit)
        assets = [str(p) for p in sorted(output.iterdir())]
        if existing:
            gh("release", "upload", tag, "--repo", repo, "--clobber", *assets)
            print(existing["url"])
        else:
            print(gh("release", "create", tag, "--repo", repo, "--draft", "--target", commit,
                     "--title", f"{tag} — Rust desktop for Linux and Windows",
                     "--notes-file", str(notes), *assets).strip())


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--commit", required=True)
    args = parser.parse_args()
    prepare(os.environ["GITHUB_REPOSITORY"], args.commit)

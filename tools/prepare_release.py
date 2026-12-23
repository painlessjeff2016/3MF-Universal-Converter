#!/usr/bin/env python3
"""Prepare or publish a release from verified successful main CI artifacts."""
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


def publish(repo, tag, commit, notes, assets, existing, *, draft_only=False):
    # Stage assets privately to avoid exposing an interrupted upload.
    if existing:
        gh("release", "upload", tag, "--repo", repo, "--clobber", *assets)
    else:
        gh("release", "create", tag, "--repo", repo, "--draft", "--target", commit,
           "--title", f"{tag} — Rust desktop for Linux and Windows",
           "--notes-file", str(notes), *assets)
    staged = json.loads(gh("release", "view", tag, "--repo", repo,
                           "--json", "isDraft,targetCommitish,assets"))
    if not staged["isDraft"] or staged["targetCommitish"] != commit:
        raise ValueError("Release staging target changed")
    if sorted(a["name"] for a in staged["assets"]) != sorted(Path(a).name for a in assets):
        raise ValueError("Staged release assets do not match the verified package set")
    if json.loads(gh("api", f"repos/{repo}/commits/main"))["sha"] != commit:
        raise ValueError("Main advanced during release preparation")
    if not draft_only:
        gh("release", "edit", tag, "--repo", repo, "--draft=false", "--prerelease=false", "--latest")
    print(gh("release", "view", tag, "--repo", repo, "--json", "url", "--jq", ".url").strip())


def prepare(repo, commit, *, draft_only=False):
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
    native_run = successful_run(repo, "native-linux-packages.yml", commit)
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
        import hashlib
        for kind, pattern in (
            ("deb", f"3mf-universal-converter_{version}_amd64.deb"),
            ("rpm", f"3mf-universal-converter-{version}-1*.x86_64.rpm"),
        ):
            folder = root / kind
            gh("run", "download", native_run, "--repo", repo, "--name",
               f"native-{kind}", "--dir", str(folder))
            packages = list(folder.glob(pattern))
            if len(packages) != 1:
                raise ValueError(f"Expected one native {kind} package for {version}")
            package = packages[0]
            sha = hashlib.sha256(package.read_bytes()).hexdigest()
            line = f"{sha}  {package.name}"
            if (folder / "packages.sha256").read_text().strip() != line:
                raise ValueError(f"Native {kind} checksum mismatch")
            (output / package.name).write_bytes(package.read_bytes())
            with (output / "SHA256SUMS").open("a", encoding="utf-8") as sums:
                sums.write(line + "\n")
        assets = [str(p) for p in sorted(output.iterdir())]
        publish(repo, tag, commit, notes, assets, existing, draft_only=draft_only)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--commit", required=True)
    parser.add_argument("--draft-only", action="store_true", help="Stage verified assets without publishing or changing latest")
    args = parser.parse_args()
    prepare(os.environ["GITHUB_REPOSITORY"], args.commit, draft_only=args.draft_only)

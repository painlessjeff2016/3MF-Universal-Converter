# Linux and Windows releases

Rust is the recommended download. The existing Python app remains a separately
named fallback. The manually triggered release workflow publishes an official release after verifying all packages.

## Packages

| Implementation | Linux x86_64 | Windows x86_64 |
| --- | --- | --- |
| Rust GUI + CLI (recommended) | `3MF-Universal-Converter-Linux-x86_64.tar.gz` | `3MF-Universal-Converter-Windows-x86_64.zip` |
| Python GUI fallback | `3MF-Universal-Converter-Python-Linux-x86_64.tar.gz` | `3MF-Universal-Converter-Python-Windows-x86_64.zip` |

Native Rust installers are also built on Debian 12 (amd64 DEB) and Fedora 43
(x86_64 RPM), with installation and GUI/CLI smoke tests. They include Dolphin
service menus, optional Nautilus integration and desktop launchers.

Each archive contains a versioned top-level directory, the executables, original
icons, project license, usage instructions, and a `release.json` manifest with
the workspace version, source commit and member checksums. The Python executable
has `-Python` in its name and bundles its runtime. Rust packages include
`3mf-convert`; neither packaged GUI requires a system Python installation.
The portable packages do not install launchers or change file associations.

Linux builds run on Ubuntu 22.04 (glibc 2.35 baseline). A desktop, graphics
runtime and XDG portal are needed for the Rust GUI. Windows builds target
x86_64 Windows 10/11 with Direct3D 12. No ARM/macOS release is produced.

## Publish an official release

1. Set the workspace version in `Cargo.toml`, update `Cargo.lock`, and review
   `release-notes/vVERSION.md`. The current patch release is `v0.3.1`.
2. Commit to `main` using the normal review/testing process. Wait for all three
   `rust-engine.yml`, `universal-build.yml` and `native-linux-packages.yml` push workflows to pass for that
   exact main commit. Rust validates parity and ZIP64, builds GUI and CLI,
   packages them, and runs the extracted release GUI/CLI. Python builds the
   original app, packages a separately named fallback, and tests that executable.
3. Run **Build and publish official release** from Actions on `main`:

   ```sh
   gh workflow run prepare-release.yml --ref main
   ```

The workflow requires the latest successful push runs for its exact current
main commit. It downloads the four portable and two native package artifacts, verifies every member and
archive checksum, checks that versions and commit IDs agree, and generates a
combined `SHA256SUMS`. It stages all seven verified assets privately, checks the asset list and current main commit again, then publishes the release as latest (not a prerelease). No second manual approval is needed. An interrupted upload can be retried for a draft targeting the same commit; published releases and drafts targeting another commit are rejected.
Packages are not code-signed; checksums detect damaged downloads, not publisher
identity.

To prepare a reviewable draft without publishing or changing the latest release,
run the same verified-artifact assembly locally instead of the publishing workflow:

```sh
GITHUB_REPOSITORY=painlessjeff2016/3MF-Universal-Converter python3 tools/prepare_release.py --commit FULL_MAIN_COMMIT_SHA --draft-only
```

This requires GitHub CLI authentication and the same three successful main CI
runs. The draft receives all six packages and `SHA256SUMS`, with the same source
commit and asset-list checks as publication. Publish it only when requested.

## Local packaging checks

Release tools require Python 3.11+ and use the standard library:

```sh
python3 -m unittest discover -s tools/tests -v
cargo build --release --locked --workspace
python3 tools/package_release.py build --kind rust --binaries target/release --commit FULL_COMMIT_SHA
```

The builder refuses to overwrite an existing archive. Use a fresh `--output`
directory for a rebuild. Run `tools/package_release.py smoke ARCHIVE` on the
target OS with an available graphical display; CI supplies a virtual X11
display on Linux. `build_universal.py` remains the Python fallback builder.

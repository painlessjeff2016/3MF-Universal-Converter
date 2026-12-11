#!/usr/bin/env bash
set -euo pipefail
cd -- "$(dirname -- "$0")/.."
cargo build --release --locked -p converter-cli -p converter-gui
version="$(./target/release/3mf-convert --version | awk '{print $NF}')"
[[ "$version" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]] || { echo "Expected stable workspace version" >&2; exit 1; }
root="$(mktemp -d)"
trap 'rm -rf -- "$root"' EXIT
mkdir -p "$root"/{BUILD,BUILDROOT,RPMS,SOURCES,SPECS,SRPMS} dist
install -m755 target/release/3mf-convert target/release/3mf-universal-converter integrations/dolphin/convert-3mf-universal "$root/SOURCES/"
install -m644 LICENSE assets/universal-icon.png integrations/dolphin/3mf-universal.desktop "$root/SOURCES/"
install -m644 integrations/nautilus/*.py "$root/SOURCES/"
rpmbuild -bb --define "_topdir $root" --define "app_version $version" packaging/3mf-universal-converter.spec
find "$root/RPMS" -name '3mf-universal-converter-*.rpm' -exec cp -v -- {} dist/ \;

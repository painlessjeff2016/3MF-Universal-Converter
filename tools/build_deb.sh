#!/usr/bin/env bash
set -euo pipefail
cd -- "$(dirname -- "$0")/.."
cargo build --release --locked -p converter-cli -p converter-gui
version="$(./target/release/3mf-convert --version | awk '{print $NF}')"
arch="$(dpkg --print-architecture)"
stage="$(mktemp -d)"
trap 'rm -rf -- "$stage"' EXIT
mkdir -p "$stage/DEBIAN" "$stage/usr/bin" "$stage/usr/share/doc/3mf-universal-converter" "$stage/usr/share/applications" "$stage/usr/share/pixmaps" "$stage/usr/share/kio/servicemenus" "$stage/usr/share/kservices5/ServiceMenus" dist
install -m755 target/release/3mf-convert target/release/3mf-universal-converter "$stage/usr/bin/"
install -m755 integrations/dolphin/convert-3mf-universal "$stage/usr/bin/"
install -Dm644 integrations/nautilus/3mf-universal.py "$stage/usr/share/nautilus-python/extensions/3mf-universal.py"
install -Dm644 integrations/nautilus/nautilus-helper.py "$stage/usr/share/3mf-universal-converter/nautilus-helper.py"
for menu in kio/servicemenus kservices5/ServiceMenus; do
    install -m755 integrations/dolphin/3mf-universal.desktop "$stage/usr/share/$menu/"
done
install -m644 LICENSE "$stage/usr/share/doc/3mf-universal-converter/copyright"
install -m644 assets/universal-icon.png "$stage/usr/share/pixmaps/3mf-universal-converter.png"
cat > "$stage/usr/share/applications/3mf-universal-converter.desktop" <<'EOF'
[Desktop Entry]
Type=Application
Name=3MF Universal Converter
Exec=3mf-universal-converter
Icon=3mf-universal-converter
Terminal=false
Categories=Graphics;Utility;
EOF
# Calculate linked-library dependencies using Debian's native tooling.
mkdir -p "$stage/debian"
printf 'Source: 3mf-universal-converter\n\nPackage: 3mf-universal-converter\nArchitecture: any\nDescription: Universal 3MF converter\n' > "$stage/debian/control"
deps="$(cd "$stage" && dpkg-shlibdeps -O -eusr/bin/3mf-convert -eusr/bin/3mf-universal-converter | sed -n 's/^shlibs:Depends=//p')"
rm -rf -- "$stage/debian"
cat > "$stage/DEBIAN/control" <<EOF
Package: 3mf-universal-converter
Version: $version
Architecture: $arch
Maintainer: 3MF Universal Converter contributors <painlessjeff2016@users.noreply.github.com>
Section: graphics
Priority: optional
Depends: ${deps:+$deps, }libgl1, libegl1, libxkbcommon0, libxkbcommon-x11-0, libwayland-client0, libgl1-mesa-dri
Recommends: kdialog, unzip, libglib2.0-bin, libnotify-bin, qdbus-qt6 | qdbus
Suggests: python3-nautilus, zenity
Description: Universal 3MF project converter
 Native Rust CLI and desktop application with optional KDE Dolphin and GNOME Nautilus actions.
EOF
dpkg-deb --root-owner-group --build "$stage" "dist/3mf-universal-converter_${version}_${arch}.deb"

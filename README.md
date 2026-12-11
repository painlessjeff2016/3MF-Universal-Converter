# 3MF Universal Converter

**Bring your own printer. Preserve the project.**

Convert Bambu Studio and OrcaSlicer 3MF projects using a trusted reference project from your own printer. No hardcoded printer profile is required.

## Quick start

**Recommended: the native Rust desktop.** Choose your platform on the
[Releases page](https://github.com/painlessjeff2016/3MF-Universal-Converter/releases).
The Rust packages include the GUI and CLI and do not require Python.

| Platform | Recommended package |
| --- | --- |
| Debian / Ubuntu x86_64 | `3mf-universal-converter_VERSION_amd64.deb` |
| Fedora x86_64 | `3mf-universal-converter-VERSION-1.fc43.x86_64.rpm` |
| Linux x86_64 | `3MF-Universal-Converter-Linux-x86_64.tar.gz` |
| Windows x86_64 | `3MF-Universal-Converter-Windows-x86_64.zip` |

For native packages, install with `sudo apt install ./FILE.deb` or `sudo dnf install ./FILE.rpm`. For portable packages, extract the archive, then launch `3MF-Universal-Converter` on Linux or
`3MF-Universal-Converter.exe` on Windows. Linux requires glibc 2.35+ and a
graphical desktop with OpenGL 2.0+ and X11/Wayland libraries; Windows requires
x86_64 Windows 10/11 with Direct3D 12. See the package's `README.txt` for details.
The archives are portable; the DEB and RPM install system launchers and Dolphin integration. `SHA256SUMS` accompanies published
packages. CI build artifacts are also available from
[Actions](https://github.com/painlessjeff2016/3MF-Universal-Converter/actions).

1. Save a normal OrcaSlicer project using your preferred printer, process and filament profiles.
2. Select that trusted reference in the converter.
3. Add and select source projects, then convert.
4. Open the resulting files with File > Open Project in OrcaSlicer, inspect the settings and reslice.

The reference may contain multiple filament profiles. The converter matches material and colour where possible and reports fallback calibration choices. Only use references you trust: their machine macros and post-processing integrations can be retained.

## Features

- Preserve source colours, painted regions, plate assignments and supported HueForge layer transitions.
- Apply target printer settings, calibration and preset inheritance.
- Centre combined geometry independently on each plate, without scaling.
- Batch conversion, progress, light/dark themes and optional reports.
- Non-destructive output; optional explicit monochrome conversion.

## CLI

The recommended packages include `3mf-convert` (`3mf-convert.exe` on Windows):

```sh
./3mf-convert "source.3mf" --reference "my-printer.3mf" --output "converted.3mf" --progress
```

If `--output` is omitted, the native CLI names the output using the reference printer model. Use `3mf-convert --reference my-printer.3mf --printer-suffix` to inspect the suffix.

## Python fallback

Choose `3MF-Universal-Converter-Python-Linux-x86_64.tar.gz` or
`3MF-Universal-Converter-Python-Windows-x86_64.zip` from the same release.
Launch the executable with `-Python` in its name. Its Python runtime is bundled;
you do not need to install Python. Package folders and Rust preferences are
separate so both implementations can coexist.

The original Python app also remains runnable from source. It requires Python
3 and Tkinter (`python3-tk` on Debian); Pillow and tkinterdnd2 enable previews
and drag/drop:

```sh
python3 universal_gui.py
python3 universal_converter.py "source.3mf" --reference "my-printer.3mf" --output "converted.3mf" --progress
```

## Validation and scope

Regular multicolour projects and HueForge slicing have been validated in OrcaSlicer on Flashforge Adventurer 5M (Forge-X) and Adventurer 5X (KilnOS). Four-colour HueForge slicing on AD5X is confirmed. Physical printing, five-colour AD5X mapping and independent toolheads are not yet validated.

Current scope is single-nozzle targets, compatible nozzle diameters, matching reference material calibration, and supported Orca/Bambu project metadata. Arbitrary executable layer commands are rejected. Review warnings, purge volumes, filament mappings and generated G-code before printing. Connection credentials are stripped.

## Development

```bash
cargo test --workspace --locked
python3 -m unittest discover -s tests -v
python3 -m unittest discover -s tools/tests -v
python3 universal_gui.py --selftest
```

The universal GUI uses dedicated artwork at `assets/universal-icon.png` and `assets/universal-icon.ico`. The original application assets remain separate. Existing legacy packaging scripts are not universal release builds.

## Attribution

Derived from [3MF-to-AD5X by iChristGit](https://github.com/iChristGit/3MF-to-AD5X), with subsequent contributions retained in the Git history. The project retains the original MIT license; see [LICENSE](LICENSE).

## Native Rust desktop and CLI

The native egui/eframe GUI and Rust CLI are available alongside the Python
application. Both use the universal conversion policy; the Rust executables
run without Python. The Python application, its source build path, and original
icon assets remain available.

```sh
cargo run --release -p converter-gui
cargo run --release -p converter-cli -- 'source.3mf' --reference 'trusted reference.3mf' -o 'converted.3mf'
```

See [native GUI features and validation](rust/GUI_PARITY.md) and
[engine compatibility and parity checks](rust/README.md). Linux and Windows CI
provide portable native packages separately from the Python fallback packages.
See [release preparation](RELEASING.md) for checksums and the official release workflow.
The Rust GUI has been
tested interactively on Debian/KDE, and Rust-converted projects have been
confirmed to open and slice in OrcaSlicer. Physical printing remains unvalidated.

## Linux source builds and Debian package

Install current stable Rust with [rustup](https://rustup.rs/) (older distribution
Rust packages may not support the locked GUI dependencies).

### Debian / Ubuntu

```sh
sudo apt update
sudo apt install build-essential git pkg-config libxkbcommon-dev libxkbcommon-x11-0 libwayland-dev libegl-dev libgl-dev libgl1-mesa-dri
```

### Fedora

```sh
sudo dnf install gcc gcc-c++ make git pkgconf-pkg-config libxkbcommon-devel libxkbcommon-x11 wayland-devel mesa-libEGL-devel mesa-libGL-devel
```

### Build on either distribution

From the repository root, with Rust stable on PATH:

```sh
cargo test --workspace --locked
cargo build --release --locked -p converter-cli -p converter-gui
install -Dm755 target/release/3mf-convert ~/.local/bin/3mf-convert
install -Dm755 target/release/3mf-universal-converter ~/.local/bin/3mf-universal-converter
```

For a CLI-only build, use `cargo build --release --locked -p converter-cli`.
Ensure ~/.local/bin is on your PATH.

### KDE Dolphin integration

Install optional desktop dependencies:

```sh
# Debian Plasma 5
sudo apt install kdialog qdbus unzip libglib2.0-bin libnotify-bin
# Debian Plasma 6: use qdbus-qt6 instead of qdbus, where available.
# Fedora KDE
sudo dnf install kdialog qt6-qttools unzip glib2 libnotify
```

Install the service menu (no root needed):

```sh
bash integrations/dolphin/install.sh --reference "$HOME/my-printer.3mf"
```

Add `--trash-original` to opt into moving originals to the desktop Trash
after a successful conversion and archive check. Otherwise originals stay.
Use Dolphin's **3MF Conversion Preferences** action to choose whether to keep originals or move them to Trash after successful conversion. The current choice is preselected; cancelling leaves it unchanged. The default is to keep originals.

The reference may also be chosen from Dolphin's **Choose 3MF Printer Reference**
action. Restart Dolphin if necessary and enable the service in its settings
if disabled. The menu uses the registered 3MF MIME types; check your file
association if it does not appear.

Right-click one or more local 3MF projects and select **Convert 3MF to My
Printer**. A KDE progress dialog follows the native CLI's progress, and
outputs are saved alongside the input as `*_<printer>.3mf` (for example `*_AD5X.3mf`, `*_AD5M.3mf`, or `*_C5P.3mf`). Existing
outputs and the reference itself are skipped. Logs are stored under
`$XDG_CACHE_HOME/3mf-universal-converter` (default ~/.cache).
Archive validation is not a guarantee of printability; inspect and reslice.
The progress window is informational; closing it is not a cancellation command.

Uninstall the user integration with
`bash integrations/dolphin/uninstall.sh`.

### Build and install a .deb

On Debian/Ubuntu, after installing the build dependencies above:

```sh
sudo apt install dpkg-dev
bash tools/build_deb.sh
sudo apt install ./dist/3mf-universal-converter_*.deb
```

The package includes the GUI, CLI, launcher, icon and system-wide Plasma
5/6 menus. It derives its version from the CLI and architecture from dpkg,
and calculates linked-library dependencies on the build host. Build on
the oldest Debian release you intend to support; a package built on newer
glibc may not work on older systems. This is a native binary package,
not an official Debian source package.

Use the menu to choose a reference after installation. To enable automatic
trashing for the system-wide menu:

```sh
mkdir -p "${XDG_CONFIG_HOME:-$HOME/.config}/3mf-universal-converter/dolphin"
touch "${XDG_CONFIG_HOME:-$HOME/.config}/3mf-universal-converter/dolphin/trash-original"
```

Remove that marker to disable trashing. If you already installed the
per-user menu, uninstall it before switching to the system package.
Remove the package with `sudo apt remove 3mf-universal-converter`.

### Build and install a Fedora RPM

After installing the Fedora source-build dependencies above:

```sh
sudo dnf install rpm-build
bash tools/build_rpm.sh
sudo dnf install ./dist/3mf-universal-converter-*.rpm
```

The RPM includes the same GUI, CLI, icon and KDE menus as the DEB. CI builds
on Fedora 43 x86_64 and Debian 12 amd64. Compatibility with older Fedora releases
is not guaranteed. Remove with `sudo dnf remove 3mf-universal-converter`.

### Troubleshooting an old desktop launcher

If the installed GUI starts from `/usr/bin/3mf-universal-converter` but not
from the KDE menu, an older per-user desktop entry may override the package's
launcher. Inspect it first; if obsolete, back it up and rebuild the KDE cache:

```sh
mv ~/.local/share/applications/3mf-universal-converter.desktop ~/.local/share/applications/3mf-universal-converter.desktop.bak
kbuildsycoca5 --noincremental # Plasma 5; use kbuildsycoca6 on Plasma 6
```

Re-pin any obsolete taskbar shortcut if necessary. The package does not modify
or remove user-owned launchers.

### Optional GNOME Files (Nautilus 43+) integration

The native DEB and RPM include a Nautilus menu provider. Install its optional runtime dependencies:

- Debian/Ubuntu: `sudo apt install python3-nautilus zenity python3 libglib2.0-bin`
- Fedora: `sudo dnf install nautilus-python zenity python3 glib2`

Restart Files (`nautilus -q`, then reopen it). Select one or more local 3MF files and right-click for **3MF Universal Converter**. Choose a trusted reference, convert, or enable optional trashing of originals in Conversion preferences. By default originals remain untouched. Existing output is never overwritten. Symlink sources are skipped. This integration uses the system-installed native Rust CLI; Python only provides the menu and dialog bridge. Fedora 45 (Nautilus 51, Python 3.15) hands-on testing confirmed context-menu loading, conversion and successful OrcaSlicer slicing of a four-colour HueForge project. Batch conversion, overwrite protection and optional trashing still need hands-on GNOME testing.

### Explicit material substitutions (native Rust)

Use `3mf-convert source.3mf --reference printer.3mf --map-material PLA-CF=PLA` or enter `PLA-CF=PLA` in the GUI material substitutions field. Multiple mappings are comma-separated. Only target-reference calibration is used; colours and slot assignments remain unchanged. Missing calibration now uses the first reference filament by default and reports a warning. Use `--strict-materials` or the GUI/desktop material preference to require a matching calibration. Explicit mappings take precedence. Review material choices in OrcaSlicer before printing. The Python fallback retains its original strict behavior. Review print settings before slicing. Not available in the Python fallback.

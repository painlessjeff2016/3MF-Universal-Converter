# 3MF Universal Converter

**Bring your own printer. Preserve the project.**

Convert Bambu Studio and OrcaSlicer 3MF projects using a trusted reference project from your own printer. No hardcoded printer profile is required.

## Quick start

Requires Python 3 and Tkinter for the desktop GUI. On Debian, install `python3-tk` if necessary. Pillow and tkinterdnd2 are optional extras for previews and drag-and-drop.

```bash
python3 universal_gui.py
```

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

```bash
python3 universal_converter.py "source.3mf" --reference "my-printer.3mf" --output "converted.3mf" --progress
```

## Validation and scope

Regular multicolour projects and HueForge slicing have been validated in OrcaSlicer on Flashforge Adventurer 5M (Forge-X) and Adventurer 5X (KilnOS). Four-colour HueForge slicing on AD5X is confirmed. Physical printing, five-colour AD5X mapping and independent toolheads are not yet validated.

Current scope is single-nozzle targets, compatible nozzle diameters, matching reference material calibration, and supported Orca/Bambu project metadata. Arbitrary executable layer commands are rejected. Review warnings, purge volumes, filament mappings and generated G-code before printing. Connection credentials are stripped.

## Development

```bash
python3 -m unittest discover -s tests -v
python3 universal_gui.py --selftest
```

The universal GUI uses dedicated artwork at `assets/universal-icon.png` and `assets/universal-icon.ico`. The original application assets remain separate. Existing legacy packaging scripts are not universal release builds.

## Attribution

Derived from [3MF-to-AD5X by iChristGit](https://github.com/iChristGit/3MF-to-AD5X), with subsequent contributions retained in the Git history. The project retains the original MIT license; see [LICENSE](LICENSE).

## Native Rust desktop and CLI

The native egui/eframe GUI and Rust CLI are available alongside the Python
application. Both use the universal conversion policy; the Rust executables
run without Python. The Python app, its build workflow, and original icon
assets remain intact.

```sh
cargo run --release -p converter-gui
cargo run --release -p converter-cli -- 'source.3mf' --reference 'trusted reference.3mf' -o 'converted.3mf'
```

See [native GUI features and validation](rust/GUI_PARITY.md) and
[engine compatibility and parity checks](rust/README.md). Linux and Windows CI
provide native desktop build artifacts separately from the Python builds;
these are not installers or a published Rust release. The Rust GUI has been
tested interactively on Debian/KDE, and Rust-converted projects have been
confirmed to open and slice in OrcaSlicer. Physical printing remains unvalidated.

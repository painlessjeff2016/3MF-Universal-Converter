# Native desktop GUI

The `converter-gui` crate is an egui/eframe desktop frontend to the native
conversion library. It does not execute Python, a CLI subprocess, or scripts
from a project. The original Python application and PyInstaller builder remain
available as a fallback.

```sh
cargo run --release -p converter-gui
```

Optional startup inputs:

```sh
cargo run --release -p converter-gui -- 'project.3mf' 'source folder' --reference 'trusted printer.3mf'
```

The binary is `target/release/3mf-universal-converter` on Linux and
`target/release/3mf-universal-converter.exe` on Windows. CI attaches these as
portable build artifacts with the CLI, icons, license and usage notes. The
[release workflow](../RELEASING.md) assembles validated archives into a draft.
These packages are not installers.

## Feature map against universal_gui.py

| Python GUI feature | Native implementation |
| --- | --- |
| Source folder, Browse, Rescan, subfolders | Background inspection; newest 400 files, three nested subfolder levels; hidden directories excluded |
| Add files, files/folders dropped on the window | Native multi-file picker and egui/winit file-drop events; canonical-path deduplication |
| File type, original printer, layer, filament count, status | Virtualized, resizable table with ascending/descending/original-order sorting |
| Search and status filters | Filename/printer search; All, Ready, Converted, Can't convert |
| Check all, None, Invert | Affect visible eligible rows; skip-existing preference respected; hidden checked jobs remain selected for conversion |
| Multi-selection and context actions | Ctrl/Cmd-click, Shift-click, Space, Delete; tick/untick, copy paths, show source/output, remove from list |
| Double-click | Opens the directory containing the actual converted result, or the source if no result exists |
| Thumbnail and details | Bounded PNG/JPEG/WebP decoding, colour swatches, source/target route, layer/material information, warnings and actual output path |
| Trusted reference | Background profile validation; printer/bed/nozzle/calibration summary; explicit trust confirmation for picker selections |
| Next to source / output folder | Printer suffix naming, Unicode filenames, per-batch reserved names and numbered collision avoidance |
| Report option | Exclusive-create `.report.txt`; report failures become warnings without losing a successful conversion |
| Force monochrome | Reset on launch; explicit confirmation; native engine enforces single-filament references and rejects layer-change projects |
| Progress and log | Worker events update aggregate batch progress; per-file failures do not abort later jobs; copy/clear log |
| Open output folder | Completion button and optional automatic opening; actual output directories retained |
| Theme and geometry | Light/dark/system theme, native DPI handling, resizable panels; normal window size and supported position/maximized state saved |
| Help, About, shortcuts | Ctrl/Cmd+O/A/F/L/Enter, F5, Space, Delete; text-edit shortcuts retain their normal behavior |
| Window icon / KDE identity | Original `universal-icon.png` embedded in the binary, matching app ID; original `.ico` embedded into Windows executables |
| Persistent preferences | Separate Rust settings file; read-only first-launch import from Python, including legacy geometry and folder mode |
| Safe shutdown | Window close blocked during ordinary conversion; mutable project/output controls disabled while busy |

PrusaSlicer, model-only and unreadable files remain visible with explanatory
statuses and cannot be checked for universal conversion. This matches the
universal Python GUI's supported formats; the older AD5X-only GUI is not the
feature baseline for this port.

## Preferences and platform integration

Rust settings use `3MF Universal Converter Rust/settings.json` under
`$XDG_CONFIG_HOME` (or `~/.config`) on Linux, `%APPDATA%` on Windows, and
`~/Library/Application Support` on macOS. `--config path.json` selects an
isolated settings file for tests or portable use. The Python settings file is
never rewritten. Monochrome mode is deliberately not persisted.

Linux supports Wayland and X11, uses the desktop's XDG portal for file dialogs,
and opens output folders through `xdg-open`. KDE's usual portal backend and
file manager work without changing file associations. Wayland compositors
control window placement; restoring absolute coordinates is not supported by
that protocol. Windows uses its native file picker, Explorer, and the wgpu
Direct3D 12 renderer so that a legacy OpenGL driver does not prevent startup.
Linux uses the Glow/OpenGL renderer. macOS builds have not been validated.

On Debian, building requires the usual Rust toolchain and development packages
for X11/Wayland/OpenGL. CI installs `libxkbcommon-dev`, `libwayland-dev`,
`libxkbcommon-x11-0`, `libegl1-mesa-dev`, and `libgl1-mesa-dev`. GPU drivers and
desktop portals are system components; no NVIDIA-specific assumption is made.

## Verification

```sh
cargo test --workspace --locked
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo run -p converter-gui -- --selftest --screenshot gui-smoke.png
```

The native smoke test creates isolated project/preferences/output files,
inspects an archive, renders a thumbnail, uses the same batch action/worker as
the Convert button, verifies the report and unchanged input, captures dark and
light frames when requested, then closes the window. It does not open folders
or show file-picker dialogs. `--selftest` can also take a private project and
`--reference` for local real-project validation; samples for that test mode
are limited to 64 MiB of compressed input to keep the source-preservation check
bounded. Ordinary GUI conversion has no such compressed-size limit.

Unit/integration tests cover output collisions, hidden checked jobs, sorting,
scanning limits, unsupported files, read-only preference migration, stale scan
events, trust confirmation, keyboard text-edit guards and worker/report errors.
Headless egui layout tests cover both themes at minimum and large widths. CI
builds and tests on Linux and Windows, renders native smoke-test frames, retains
the engine's Python parity and ZIP64 checks, and uploads desktop executables.

On 2026-12-11, the project owner tested the native GUI on Debian/KDE with a real
HueForge project and confirmed that file pickers and drag/drop work. They also
confirmed that Rust-converted files open and slice in OrcaSlicer. These are
hands-on user validation results; the automated smoke test still bypasses
OS-owned picker dialogs. Windows has automated native GUI validation, without
a corresponding claim of hands-on picker or drag/drop testing. Physical prints
have not been validated.

Installers, Dolphin service-menu and Pretty Please Print integration remain
separate work. The Python app and its packaging continue alongside Rust.

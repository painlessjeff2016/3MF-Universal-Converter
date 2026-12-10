# Experimental Rust engine and CLI

This branch ports the **universal** conversion path from Python baseline
`38da32f`. The Python application and icon assets remain intact. This is an
engine/CLI milestone, not a replacement desktop release. The legacy
`bambu2ad5x.py` conversion modes (including Prusa conversion and unused-filament
pruning) are outside this milestone; its universal-engine helpers are mirrored.

## Build and use

Install stable Rust, then from the repository root:

```sh
cargo build --release --locked -p converter-cli
./target/release/3mf-convert 'source project.3mf' --reference 'trusted reference.3mf' -o 'converted.3mf'
```

Windows uses `target/release/3mf-convert.exe`. A trusted `.json` configuration
can also be the reference. Omit `-o` to use `<source>_Universal.3mf` beside the
source. `--progress` writes Python-compatible progress records to stderr;
`--json` writes the complete audit report to stdout. `--force-monochrome`
requires a one-filament reference and rejects layer-change projects.

The engine imports process settings according to the Python policy, expands
trusted material/colour calibrations including variant rows, rebuilds preset
inheritance, retains source palettes and filament assignments, and centers
combined mesh bounds separately on each plate. It follows nested component
transforms and production-extension sub-model paths, without scaling meshes.
Single-nozzle targets with matching diameters are required. Known declarative
HueForge transitions retain their original bytes; executable layer commands
are rejected. Source scripts are never imported into settings; reference host
credentials are cleared. Unknown source archive payloads are preserved, while
stale slice caches are omitted.

The core crate exposes `convert`, `Options`, a serializable `Report`, and a
progress callback for a future GUI. It has no Python runtime dependency.

## Validation

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
cargo build --workspace --locked
python3 -m unittest discover -s tests -v
python3 -m unittest discover -s rust/tests -v
```

`rust/fixtures` contains small, synthetic, inspectable project members. Tests
assemble them into temporary 3MF archives and run the unchanged Python oracle
and native binary independently. They compare complete settings, report
membership (ordering is not contractual), semantic XML including numeric
transforms, unchanged binary payloads, timestamps, permissions, entry comments,
and archive comments. Tests also verify that inputs stay unchanged and errors
publish no output. The native suite exercises component cycles and concurrent
output creation. CI runs on Linux and Windows and builds a release CLI, without
publishing a release or changing the Python packaging workflow.

`policy_keys.json` is a sorted snapshot of Python's option sets; the parity
suite checks it against the live baseline so drift fails visibly.

## Remaining parity and validation work

- Real user projects and physical prints have not been validated by this port.
  The existing `HUEFORGE_SAMPLE` test is optional and needs a local real sample.
  Synthetic parity is not a claim of complete slicer/firmware compatibility.
- Stored and deflated ZIP entries are supported. Other compression/encryption
  methods fail rather than silently replacing the original project.
- Standard ZIP comments, timestamps and external attributes are preserved.
  Arbitrary extra fields (for example extended filesystem timestamps), archive
  signatures and nonstandard end records are not fully preserved. ZIP64 uses
  the ZIP crate's size/offset records; large real ZIP64 projects need validation.
- Projects and XML trees are currently read into memory; large mesh performance
  and memory use need benchmarking before making any speed claims. Component
  cycles and nesting beyond 128 active components fail explicitly. Invalid or
  non-finite geometry can fail more strictly than the Python reference. ZIP
  absolute-name rejection is platform-independent, including Windows rooted
  paths that the Python baseline's `Path.is_absolute` does not classify as absolute.
- GUI (`egui`/`eframe`), desktop integration, installers and release packaging
  are deferred until the remaining parity and real-project checks are resolved.

Inspect and reslice converted projects in OrcaSlicer before printing. Automatic
switching and bed-fit warnings have the same conservative intent as Python;
this engine does not validate irregular bed polygons or firmware macros.

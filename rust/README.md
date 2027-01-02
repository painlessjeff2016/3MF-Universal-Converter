# Rust engine and CLI

The Rust workspace ports the **universal** conversion path from Python baseline
`38da32f` and includes a [native desktop GUI](GUI_PARITY.md). It coexists with
the Python application; Python sources, its PyInstaller builder, and icon
assets remain intact. The legacy `bambu2ad5x.py` conversion modes (including Prusa conversion
and unused-filament pruning) are outside the Rust port's scope; its
universal-engine helpers are mirrored.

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
progress callback used by the native GUI. It has no Python runtime dependency.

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
and archive comments. The real-project checker permits Python's ZIP writer to
supply its default 0600 attributes only when the source left them unspecified
and Rust retains that original zero value. Tests also verify that inputs stay
unchanged and errors publish no output. The native suite exercises component cycles, malformed XML
and concurrent output creation. CI runs on Linux and Windows, builds release
CLI and GUI executables, and tests generated ZIP64 projects with over 65,535
entries and a member larger than
4 GiB. The large payload is compressed zero data and occupies only a few MiB
on disk. CI also builds and smoke-tests portable release packages; the Python
fallback uses the existing PyInstaller builder with distinct archive names.
[Release preparation](../RELEASING.md) assembles a draft without publishing it.

`policy_keys.json` is a sorted snapshot of Python's option sets; the parity
suite checks it against the live baseline so drift fails visibly.

## Real projects and large archives

Compare any local project against the Python oracle, without copying private
project contents into source control:

```sh
python3 rust/check_project.py 'project.3mf' --reference 'trusted reference.3mf'
```

The checker runs the engines separately, compares all settings and reports,
checks payloads with streaming SHA-256 reads, compares changed XML semantically,
and verifies that inputs remain unchanged. It uses temporary outputs that are
removed afterward. Set `CONVERTER_SAMPLE` and optionally `CONVERTER_REFERENCE`
to include a private project in the unittest suite. `RUST_CONVERTER` can select
a release binary for these tests. With no real sample, only that test is skipped.

To run the generated large-archive checks locally after the release build:

```sh
CONVERTER_LARGE_TESTS=1 python3 -m unittest discover -s rust/tests -p test_large_archive.py -v
```

The engine checks both CRCs and expected uncompressed sizes before publishing
output. Entries requiring ZIP64 are re-encoded to avoid a ZIP-library raw-copy
placeholder-size bug. Source ZIP64 size/offset extra fields are regenerated;
opaque extra fields, extended timestamps, NTFS metadata, comments and attributes
are retained. Input data-descriptor flags and compression streams need not be
byte-identical to Python's output.

## Compatibility boundaries

- The supported universal conversion path is tested against Python `38da32f`,
  including every classified process key across JSON scalar/vector shapes,
  numeric assignments, palette variants, painted meshes, nested transforms,
  multiple plates, declarative layer changes and explicit monochrome output.
- Empty layer-metadata entries for plates absent from the layout are preserved.
  Plate IDs must still be positive and unique, metadata must remain valid, and
  retained layer transitions must reference an existing plate. Both Python and
  Rust apply this rule.
- Split exports with trailing orphan layer schedules can be cleaned up only
  when the layer records have consecutive IDs, cover every actual plate, and
  contain retained transitions. All commands, including those removed, are
  validated first. Only absent trailing plate records are removed, with an
  explicit warning and adapted-file audit entry. Surviving XML bytes, IDs,
  heights and slots stay unchanged. Incomplete or wholly orphaned schedules
  still fail; the converter does not infer a new mapping for renumbered plates.
- Unassigned workspace objects are preserved at their original positions only
  when their transformed mesh bounds lie outside every source and target plate.
  They do not affect centering, and zero-shift build tags retain their exact
  bytes. Missing bounds or overlap with any plate fails with an assignment
  diagnostic instead of guessing a plate or moving spare geometry onto it.
- Stored, Deflate, BZIP2 and LZMA input archives are supported. Unchanged LZMA
  payloads can remain raw; rewritten LZMA members use Deflate because the ZIP
  writer does not encode LZMA. Decompressed content and project semantics match.
  Encryption is not supported; no password workflow exists in the Python CLI.
- Model XML is scanned as events, retaining vertices and component indices rather
  than full triangle trees. Only conversion-relevant members are loaded; opaque
  payloads and final CRC checks stream through the archive. Mesh XML bytes and
  vertex indices still require memory proportional to the model's size; there
  is no claim of constant-memory geometry conversion.
- Malformed XML, non-finite coordinates, cyclic components and nesting beyond
  128 active components fail explicitly. ZIP path validation is consistent on
  Linux and Windows and rejects drive-prefixed or rooted names. XML edits use
  parsed attribute spans, so comments, extension attributes and lookalike text
  remain intact. These are deliberate stricter behaviors than baseline quirks.
- Archive prefixes, obsolete digital signatures and trailing data are omitted
  when rewriting, as with Python's ZIP rewrite. They cannot authenticate a
  changed archive. Ordinary ZIP64 archives remain independently readable.
- Real-file validation includes a private four-colour P1S HueForge project
  converted against the bundled AD5X reference. Its 18 retained members,
  settings and audit report match the Python result. On 2026-12-11, the project
  owner confirmed that Rust-converted files open and slice in OrcaSlicer.
  Physical prints and every slicer/firmware combination have not been validated.
  More private painted and multi-plate samples can be checked with the same
  local checker.
- The native egui/eframe frontend is described in [GUI_PARITY.md](GUI_PARITY.md).
  Portable Linux/Windows release packages include the GUI and CLI. Desktop
  installers and legacy Prusa conversion remain outside this implementation.

Inspect and reslice converted projects in OrcaSlicer before printing. Automatic
switching and bed-fit warnings have the same conservative intent as Python;
this engine does not validate irregular bed polygons or firmware macros.

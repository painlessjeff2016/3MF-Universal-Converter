//! Experimental native universal 3MF conversion engine.
//! Python remains the reference implementation; see rust/README.md for validation scope.
mod archive;
pub mod filament;
pub mod geometry;
pub mod project;
pub mod settings;
use anyhow::{ensure, Context, Result};
use project::{get, Profile, LAYERS, MODEL, MODEL_SETTINGS, SETTINGS};
use settings::{enabled, Report};
use std::{fs::File, io::Write, path::Path, sync::LazyLock};
#[derive(Default, Debug, Clone, Copy)]
pub struct Options {
    pub force_monochrome: bool,
}
fn cache(name: &str) -> bool {
    static RE: LazyLock<regex::Regex> = LazyLock::new(|| {
        regex::Regex::new(r"(?i)^Metadata/plate_\d+\.(json|gcode)(\.md5)?$").unwrap()
    });
    RE.is_match(name)
        || [
            "Metadata/slice_info.config",
            "Metadata/filament_sequence.json",
        ]
        .contains(&name)
}
/// Convert and atomically publish without replacing an existing output.
/// Progress callbacks use the same percentages/messages as the Python CLI.
pub fn convert(
    source: &Path,
    reference: &Path,
    output: &Path,
    options: Options,
    mut progress: impl FnMut(u8, &str),
) -> Result<Report> {
    ensure!(
        !output.exists(),
        "Output already exists: {}",
        output.display()
    );
    progress(2, "Loading printer profiles");
    let source = Profile::load(source)?;
    let target = Profile::load(reference)?;
    let parent = output
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let output = parent
        .canonicalize()?
        .join(output.file_name().context("Invalid output filename")?);
    ensure!(output != target.source, "Cannot overwrite reference");
    ensure!(
        target.nozzles.len() == 1,
        "Only single-nozzle targets are supported"
    );
    let count = settings::array(&source.settings, "filament_colour")?.len();
    let ref_count = settings::array(&target.settings, "filament_colour")?.len();
    ensure!(count > 0, "Missing source filament colours");
    ensure!(ref_count > 0, "Target reference has no filaments");
    ensure!(
        !options.force_monochrome || ref_count == 1,
        "Explicit monochrome conversion requires a one-filament reference"
    );
    ensure!(
        !source.nozzles.is_empty()
            && source
                .nozzles
                .iter()
                .all(|&n| (n - target.nozzles[0]).abs() <= 0.000001),
        "Incompatible nozzle diameters"
    );
    let automatic = if enabled(
        target
            .settings
            .get("has_filament_switcher")
            .unwrap_or(&serde_json::Value::Null),
    ) {
        Some(true)
    } else if enabled(
        target
            .settings
            .get("single_extruder_multi_material")
            .unwrap_or(&serde_json::Value::Null),
    ) {
        None
    } else {
        Some(false)
    };
    let mapping = settings::palette_mapping(&source.settings, &target.settings)?;
    progress(10, "Validating source project");
    let members = project::read_members(&source.source)?;
    get(&members, MODEL)?;
    let config = get(&members, MODEL_SETTINGS)?;
    let plates = geometry::layout(config)?;
    if !options.force_monochrome {
        for n in project::xml(config)?
            .descendants()
            .filter(|n| n.has_tag_name("metadata") && n.attribute("key") == Some("extruder"))
        {
            if let Some(v) = n.attribute("value") {
                let i = v.parse::<i64>()?;
                ensure!(
                    i >= 0 && i <= count as i64,
                    "Filament assignment outside source palette"
                );
            }
        }
    }
    let mut layer_count = 0;
    if let Some(data) = members.get(LAYERS) {
        ensure!(
            !options.force_monochrome,
            "Explicit monochrome conversion of layer-change projects is not supported"
        );
        layer_count = project::validate_layers(data, count, &plates)?;
    }
    let (shifts, mut warnings) = geometry::shifts(&members, &plates, source.bed, target.bed)?;
    if !options.force_monochrome {
        warnings.extend(filament::warnings(
            &members,
            &source.settings,
            &plates,
            automatic,
            enabled(
                target
                    .settings
                    .get("manual_filament_change")
                    .unwrap_or(&serde_json::Value::Null),
            ),
        )?);
    }
    if layer_count > 0 {
        warnings.push(format!("Preserved {layer_count} layer colour transitions. Verify layer heights and target filament-change behavior in OrcaSlicer."));
        if automatic == Some(false) {
            warnings.push("Manual filament changes required; verify target-compatible pauses before printing.".into());
        } else if automatic.is_none() {
            warnings.push(
                "Automatic switching is unconfirmed; verify target tool changes before printing."
                    .into(),
            );
        }
    }
    progress(20, "Merging process settings");
    let (mut result, mut report) = settings::merge(&source.settings, &target.settings);
    report.warnings.extend(warnings);
    if options.force_monochrome {
        settings::monochrome(&mut result, &target.settings);
        report.warnings.push(
            "Explicit monochrome conversion: original filament assignments discarded.".into(),
        );
    } else {
        settings::expand(
            &mut result,
            &source.settings,
            &target.settings,
            &mut report,
            &mapping,
        )?;
    }
    if options.force_monochrome || automatic == Some(false) {
        result.insert("enable_prime_tower".into(), serde_json::json!("0"));
        if !report.adapted.iter().any(|k| k == "enable_prime_tower") {
            report.adapted.push("enable_prime_tower".into());
        }
    }
    settings::rebuild(
        &mut result,
        &target.settings,
        &report,
        if options.force_monochrome {
            &[0]
        } else {
            &mapping
        },
    )?;
    for k in [
        "print_host",
        "print_host_webui",
        "printhost_apikey",
        "printhost_password",
        "printhost_user",
        "printhost_cafile",
    ] {
        if result.contains_key(k) {
            result.insert(k.into(), serde_json::json!(""));
        }
    }
    if ["post_process", "plugins", "slicing_pipeline_plugin"]
        .iter()
        .any(|k| {
            target.settings.get(*k).is_some_and(|v| match v {
                serde_json::Value::Null => false,
                serde_json::Value::String(s) => !s.is_empty(),
                serde_json::Value::Array(a) => !a.is_empty(),
                serde_json::Value::Bool(b) => *b,
                _ => true,
            })
        })
    {
        report.warnings.push("Trusted reference integrations retained; verify local scripts and plugins before slicing.".into());
    }
    if automatic.is_none() {
        report.warnings.push("Reference switching flags are ambiguous; target prime tower and switching configuration retained.".into());
    }
    progress(35, "Translating geometry");
    let mut model = geometry::translate(get(&members, MODEL)?, &shifts)?;
    if options.force_monochrome {
        model = geometry::remove_paint(&model)?;
    }
    let temporary = tempfile::Builder::new()
        .prefix(".universal-")
        .suffix(".3mf")
        .tempfile_in(parent)?;
    let mut src = zip::ZipArchive::new(File::open(&source.source)?)?;
    let mut dst = zip::ZipWriter::new(temporary.reopen()?);
    dst.set_raw_comment(src.comment().to_vec().into());
    let total = (0..src.len())
        .map(|i| src.by_index(i).map(|f| f.size()))
        .collect::<std::result::Result<Vec<_>, _>>()?
        .into_iter()
        .sum::<u64>()
        .max(1);
    let mut processed = 0;
    for i in 0..src.len() {
        let entry = src.by_index(i)?;
        let name = entry.name().to_owned();
        progress(
            (40 + 50 * processed / total) as u8,
            &format!("Processing {name}"),
        );
        processed += entry.size();
        if cache(&name) {
            continue;
        }
        let data = if name == SETTINGS {
            serde_json::to_vec_pretty(&result)?
        } else if name == MODEL {
            model.clone()
        } else if options.force_monochrome && name == MODEL_SETTINGS {
            geometry::remap_settings(get(&members, &name)?)?
        } else if options.force_monochrome && name.ends_with(".model") {
            geometry::remove_paint(get(&members, &name)?)?
        } else {
            get(&members, &name)?.to_vec()
        };
        // Raw-copy unchanged compressed payloads; preserve timestamps and permission bits.
        // Restore comments and external attributes from the original central directory
        // after finishing, since zip 2.x does not expose them in FileOptions.
        if data == get(&members, &name)? {
            dst.raw_copy_file(entry)?;
        } else {
            let mut opts =
                zip::write::SimpleFileOptions::default().compression_method(entry.compression());
            if let Some(t) = entry.last_modified() {
                opts = opts.last_modified_time(t);
            }
            if let Some(mode) = entry.unix_mode() {
                opts = opts.unix_permissions(mode);
            }
            dst.start_file(name, opts)?;
            dst.write_all(&data)?;
        }
    }
    dst.finish()?.sync_all()?;
    archive::restore(temporary.path(), &archive::metadata(&source.source)?)?;
    progress(92, "Validating output archive");
    let validated = project::read_members(temporary.path())?;
    let settings = project::parse_settings(get(&validated, SETTINGS)?)?;
    ensure!(
        settings["printer_model"] == target.settings["printer_model"],
        "Target printer mismatch"
    );
    project::xml(get(&validated, MODEL)?)?;
    // Hard-link publication fails if a concurrent process created the destination.
    std::fs::hard_link(temporary.path(), &output)?;
    progress(100, "Conversion complete");
    Ok(report)
}

//! Experimental native universal 3MF conversion engine.
//! Python remains the reference implementation; see rust/README.md for validation scope.
mod archive;
pub mod filament;
pub mod geometry;
mod model;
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
    progress: impl FnMut(u8, &str),
) -> Result<Report> {
    convert_with_materials(
        source,
        reference,
        output,
        options,
        &settings::MaterialMap::new(),
        progress,
    )
}

/// Convert with explicit material substitutions using target calibration only.
pub fn convert_with_materials(
    source: &Path,
    reference: &Path,
    output: &Path,
    options: Options,
    materials: &settings::MaterialMap,
    progress: impl FnMut(u8, &str),
) -> Result<Report> {
    convert_with_material_policy(
        source, reference, output, options, materials, false, progress,
    )
}

/// Convert using explicit mappings, optionally requiring strict material matching.
pub fn convert_with_material_policy(
    source: &Path,
    reference: &Path,
    output: &Path,
    options: Options,
    materials: &settings::MaterialMap,
    strict: bool,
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
    ensure!(
        !options.force_monochrome || materials.is_empty(),
        "Material substitution cannot be combined with monochrome conversion"
    );
    let mapping = settings::palette_mapping_with_materials(
        &source.settings,
        &target.settings,
        materials,
        strict,
    )?;
    progress(10, "Validating source project");
    let members = project::read_conversion_members(&source.source)?;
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
    let mut prepared_layers = None;
    if let Some(data) = members.get(LAYERS) {
        ensure!(
            !options.force_monochrome,
            "Explicit monochrome conversion of layer-change projects is not supported"
        );
        let prepared = project::prepare_layers(data, count, &plates)?;
        layer_count = prepared.count;
        prepared_layers = Some(prepared);
    }
    let (shifts, mut warnings) = geometry::shifts(&members, &plates, source.bed, target.bed)?;
    if let Some(warning) = prepared_layers.as_ref().and_then(|p| p.warning()) {
        warnings.push(warning);
    }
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
    if prepared_layers
        .as_ref()
        .is_some_and(|p| !p.removed_plates.is_empty())
    {
        report.adapted.push(LAYERS.into());
    }
    report.warnings.extend(warnings);
    if !options.force_monochrome {
        let target_types = settings::array(&target.settings, "filament_type")?;
        for (material, &slot) in settings::array(&source.settings, "filament_type")?
            .iter()
            .zip(&mapping)
        {
            let from = settings::string(material);
            let to = settings::string(&target_types[slot]);
            if from != to {
                let mode = if materials.contains_key(&from) {
                    "Explicit"
                } else {
                    "Automatic"
                };
                let warning =
                    format!("{mode} material substitution: {from} -> {to}; review print settings.");
                if !report.warnings.contains(&warning) {
                    report.warnings.push(warning);
                }
            }
        }
    }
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
        .any(|k| target.settings.get(*k).is_some_and(settings::truthy))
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
    let mut expected_sizes = Vec::new();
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
        } else if name == LAYERS {
            prepared_layers
                .as_ref()
                .context("Missing validated layer metadata")?
                .data
                .clone()
        } else if options.force_monochrome && name == MODEL_SETTINGS {
            geometry::remap_settings(get(&members, &name)?)?
        } else if options.force_monochrome && name.ends_with(".model") {
            geometry::remove_paint(get(&members, &name)?)?
        } else {
            Vec::new()
        };
        // Recompress only modified payloads or entries whose extra fields need
        // carrying into the new local header. Opaque payloads otherwise stay raw.
        let unchanged =
            data.is_empty() || members.get(&name).is_some_and(|original| original == &data);
        expected_sizes.push((
            name.clone(),
            if unchanged {
                entry.size()
            } else {
                data.len() as u64
            },
        ));
        // The ZIP library's raw-copy path leaves placeholder ZIP64 size fields.
        // Re-encode large entries so finish_file fills in both size records.
        if unchanged
            && entry.size().max(entry.compressed_size()) < u32::MAX as u64
            && entry.extra_data().is_none_or(|e| e.is_empty())
        {
            dst.raw_copy_file(entry)?;
        } else {
            let options = archive::options(&entry)?;
            dst.start_file(name, options)?;
            if unchanged {
                let mut entry = entry;
                std::io::copy(&mut entry, &mut dst)?;
            } else {
                dst.write_all(&data)?;
            }
        }
    }
    dst.finish()?.sync_all()?;
    archive::restore(temporary.path(), &archive::metadata(&source.source)?)?;
    progress(92, "Validating output archive");
    project::validate_archive(temporary.path(), &expected_sizes)?;
    let validated = Profile::load(temporary.path())?;
    let settings = validated.settings;
    ensure!(
        settings["printer_model"] == target.settings["printer_model"],
        "Target printer mismatch"
    );
    // Modified XML was validated before writing; every stored byte has now passed CRC validation.
    // Hard-link publication fails if a concurrent process created the destination.
    std::fs::hard_link(temporary.path(), &output)?;
    progress(100, "Conversion complete");
    Ok(report)
}

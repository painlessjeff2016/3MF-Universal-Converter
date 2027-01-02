//! Profile loading and archive validation. Archive entries are never extracted.
use crate::settings::{first, string, Settings};
use anyhow::{bail, ensure, Context, Result};
use serde_json::Value;
use std::{
    collections::{HashMap, HashSet},
    fs::File,
    io::Read,
    path::{Path, PathBuf},
};
pub const SETTINGS: &str = "Metadata/project_settings.config";
pub const MODEL: &str = "3D/3dmodel.model";
pub const MODEL_SETTINGS: &str = "Metadata/model_settings.config";
pub const LAYERS: &str = "Metadata/custom_gcode_per_layer.xml";
pub type Members = HashMap<String, Vec<u8>>;
#[derive(Debug, Clone, Copy)]
pub struct Bed {
    pub min_x: f64,
    pub min_y: f64,
    pub max_x: f64,
    pub max_y: f64,
}
impl Bed {
    pub fn width(self) -> f64 {
        self.max_x - self.min_x
    }
    pub fn depth(self) -> f64 {
        self.max_y - self.min_y
    }
    pub fn center(self) -> (f64, f64) {
        (
            (self.min_x + self.max_x) / 2.,
            (self.min_y + self.max_y) / 2.,
        )
    }
}
pub struct Profile {
    pub source: PathBuf,
    pub settings: Settings,
    pub bed: Bed,
    pub nozzles: Vec<f64>,
}
pub fn number(v: &Value) -> Result<f64> {
    let x = string(v).parse::<f64>()?;
    ensure!(x.is_finite(), "Non-finite coordinate or diameter");
    Ok(x)
}
pub fn parse_settings(bytes: &[u8]) -> Result<Settings> {
    Ok(serde_json::from_str(
        std::str::from_utf8(bytes)?.trim_start_matches('\u{feff}'),
    )?)
}
pub fn read_members(path: &Path) -> Result<Members> {
    read_selected(path, |_| true)
}
pub(crate) fn read_conversion_members(path: &Path) -> Result<Members> {
    read_selected(path, |n| {
        n.to_lowercase().ends_with(".model") || [SETTINGS, MODEL_SETTINGS, LAYERS].contains(&n)
    })
}
fn read_selected(path: &Path, select: impl Fn(&str) -> bool) -> Result<Members> {
    crate::archive::metadata(path)?;
    let mut archive = zip::ZipArchive::new(File::open(path)?)?;
    let mut entries = HashMap::new();
    for i in 0..archive.len() {
        let mut f = archive.by_index(i)?;
        let name = f.name().to_owned();
        ensure!(
            !name.starts_with('/')
                && !name.contains('\\')
                && !(name.as_bytes().get(1) == Some(&b':')
                    && name.as_bytes()[0].is_ascii_alphabetic())
                && !name.split('/').any(|p| p == ".."),
            "Unsafe archive member: {name}"
        );
        ensure!(!entries.contains_key(&name), "Duplicate archive members");
        if !select(&name) {
            continue;
        }
        let expected = f.size();
        let mut data = Vec::new();
        data.try_reserve_exact(
            usize::try_from(expected).context("Archive member exceeds addressable memory")?,
        )?;
        f.read_to_end(&mut data)
            .with_context(|| format!("Reading {name}"))?;
        ensure!(
            data.len() as u64 == expected,
            "Truncated archive member: {name}"
        );
        entries.insert(name, data);
    }
    Ok(entries)
}
pub fn get<'a>(members: &'a Members, name: &str) -> Result<&'a [u8]> {
    members
        .get(name)
        .map(Vec::as_slice)
        .ok_or_else(|| anyhow::anyhow!("Missing archive member: {name}"))
}
impl Profile {
    pub fn load(path: &Path) -> Result<Self> {
        let source = path.canonicalize()?;
        let ext = path
            .extension()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_lowercase();
        let settings = match ext.as_str() {
            "json" => parse_settings(&std::fs::read(path)?)?,
            "3mf" => {
                crate::archive::metadata(path)?;
                let mut archive = zip::ZipArchive::new(File::open(path)?)?;
                let mut data = Vec::new();
                archive.by_name(SETTINGS)?.read_to_end(&mut data)?;
                parse_settings(&data)?
            }
            _ => bail!("Reference must be a .3mf or .json file"),
        };
        ensure!(
            settings
                .get("printer_model")
                .is_some_and(|v| crate::settings::truthy(first(v))),
            "Reference has no printer_model"
        );
        let area = crate::settings::array(&settings, "printable_area")?;
        let mut pts = Vec::new();
        for v in area {
            let pair = if let Some(s) = v.as_str() {
                let coords: Vec<_> = s.to_lowercase().split('x').map(str::to_owned).collect();
                ensure!(coords.len() == 2, "Invalid bed coordinate");
                (coords[0].parse::<f64>()?, coords[1].parse::<f64>()?)
            } else {
                let a = v
                    .as_array()
                    .filter(|a| a.len() == 2)
                    .context("Invalid bed coordinate")?;
                (number(&a[0])?, number(&a[1])?)
            };
            ensure!(
                pair.0.is_finite() && pair.1.is_finite(),
                "Non-finite bed coordinate"
            );
            if !pts.contains(&pair) {
                pts.push(pair);
            }
        }
        ensure!(pts.len() >= 3, "Invalid printable area polygon");
        let bed = Bed {
            min_x: pts.iter().map(|p| p.0).fold(f64::INFINITY, f64::min),
            max_x: pts.iter().map(|p| p.0).fold(f64::NEG_INFINITY, f64::max),
            min_y: pts.iter().map(|p| p.1).fold(f64::INFINITY, f64::min),
            max_y: pts.iter().map(|p| p.1).fold(f64::NEG_INFINITY, f64::max),
        };
        ensure!(
            bed.width() > 0. && bed.depth() > 0.,
            "Invalid bed dimensions"
        );
        let nozzle = settings
            .get("nozzle_diameter")
            .cloned()
            .unwrap_or(Value::Array(vec![]));
        let nozzles = nozzle
            .as_array()
            .cloned()
            .unwrap_or_else(|| vec![nozzle])
            .iter()
            .map(number)
            .collect::<Result<_>>()?;
        Ok(Self {
            source,
            settings,
            bed,
            nozzles,
        })
    }
}
pub fn xml(data: &[u8]) -> Result<roxmltree::Document<'_>> {
    Ok(roxmltree::Document::parse(std::str::from_utf8(data)?)?)
}
pub fn metadata(n: roxmltree::Node<'_, '_>) -> HashMap<String, String> {
    n.children()
        .filter(|n| n.has_tag_name("metadata"))
        .filter_map(|n| Some((n.attribute("key")?.into(), n.attribute("value")?.into())))
        .collect()
}
pub fn validate_layers(
    data: &[u8],
    count: usize,
    plates: &std::collections::BTreeMap<usize, Vec<String>>,
) -> Result<usize> {
    let doc = xml(data)?;
    let root = doc.root_element();
    ensure!(
        root.has_tag_name("custom_gcodes_per_layer"),
        "Unsupported layer metadata root"
    );
    fn attrs(n: roxmltree::Node<'_, '_>, allowed: &[&str]) -> Result<()> {
        ensure!(
            n.attributes().all(|a| allowed.contains(&a.name())),
            "Unsupported layer metadata attributes"
        );
        ensure!(
            n.children()
                .filter(|c| c.is_text())
                .all(|c| c.text().unwrap_or("").trim().is_empty()),
            "Unexpected text in layer metadata"
        );
        Ok(())
    }
    attrs(root, &[])?;
    let mut seen = HashSet::new();
    let mut events = 0;
    for plate in root.children().filter(|n| n.is_element()) {
        ensure!(
            plate.has_tag_name("plate"),
            "Unsupported layer metadata structure"
        );
        attrs(plate, &[])?;
        let info: Vec<_> = plate
            .children()
            .filter(|n| n.has_tag_name("plate_info"))
            .collect();
        ensure!(
            info.len() == 1,
            "Expected one plate_info per layer-change plate"
        );
        let pid = info[0].attribute("id").unwrap_or("0").parse::<usize>()?;
        ensure!(
            pid > 0 && seen.insert(pid),
            "Invalid or duplicate layer-change plate"
        );
        let mut previous = -1.;
        for n in plate.children().filter(|n| n.is_element()) {
            ensure!(
                !n.children().any(|n| n.is_element()),
                "Nested layer commands are unsupported"
            );
            match n.tag_name().name() {
                "plate_info" => attrs(n, &["id"])?,
                "mode" => {
                    attrs(n, &["value"])?;
                    ensure!(
                        ["MultiAsSingle", "SingleExtruder", "MultiExtruder"]
                            .contains(&n.attribute("value").unwrap_or("")),
                        "Unsupported layer-change mode"
                    );
                }
                "layer" => {
                    // Bambu can retain empty entries for deleted plates, but
                    // colour transitions must refer to an existing plate.
                    ensure!(
                        plates.contains_key(&pid),
                        "Layer colour transition references a missing plate"
                    );
                    attrs(n, &["top_z", "type", "extruder", "color", "gcode", "extra"])?;
                    ensure!(
                        ["tool_change", "color_change", "colour_change"]
                            .contains(&n.attribute("gcode").unwrap_or(""))
                            && n.attribute("type") == Some("2")
                            && n.attribute("extra").unwrap_or("").is_empty(),
                        "Unsupported or executable custom layer G-code"
                    );
                    let z = n.attribute("top_z").unwrap_or("nan").parse::<f64>()?;
                    let slot = n.attribute("extruder").unwrap_or("0").parse::<usize>()?;
                    ensure!(
                        z.is_finite() && z > 0. && z > previous && slot >= 1 && slot <= count,
                        "Invalid layer height or filament slot"
                    );
                    let c = n.attribute("color").unwrap_or("");
                    ensure!(
                        c.is_empty()
                            || ((c.len() == 7 || c.len() == 9)
                                && c.starts_with('#')
                                && c[1..].bytes().all(|b| b.is_ascii_hexdigit())),
                        "Invalid layer colour"
                    );
                    previous = z;
                    events += 1;
                }
                _ => bail!("Unsupported custom layer command"),
            }
        }
    }
    Ok(events)
}

pub struct PreparedLayers {
    pub data: Vec<u8>,
    pub count: usize,
    pub removed_plates: Vec<usize>,
    pub removed_events: usize,
}
impl PreparedLayers {
    pub fn warning(&self) -> Option<String> {
        if self.removed_plates.is_empty() {
            return None;
        }
        let ids = self
            .removed_plates
            .iter()
            .map(usize::to_string)
            .collect::<Vec<_>>()
            .join(", ");
        Some(format!("Removed layer metadata for absent trailing plates {ids} ({} colour transitions); preserved {} transitions on existing plates.", self.removed_events, self.count))
    }
}
/// Trim only complete trailing split-export records after validating every command.
/// Existing plate IDs, transition bytes, comments and numeric precision are retained.
pub fn prepare_layers(
    data: &[u8],
    count: usize,
    plates: &std::collections::BTreeMap<usize, Vec<String>>,
) -> Result<PreparedLayers> {
    let doc = xml(data)?;
    let records = doc
        .root_element()
        .children()
        .filter(|n| n.is_element())
        .map(|n| {
            let info = n.children().find(|n| n.has_tag_name("plate_info"));
            let id = info
                .and_then(|n| n.attribute("id"))
                .unwrap_or("0")
                .parse::<usize>()?;
            let events = n.children().filter(|n| n.has_tag_name("layer")).count();
            Ok((n, id, events))
        })
        .collect::<Result<Vec<_>>>()?;
    let all: std::collections::BTreeMap<_, Vec<String>> =
        records.iter().map(|(_, id, _)| (*id, vec![])).collect();
    // Discarding a record must never hide malformed or executable commands.
    let total = validate_layers(data, count, &all)?;
    let removed_events = records
        .iter()
        .filter(|(_, id, _)| !plates.contains_key(id))
        .map(|(_, _, events)| events)
        .sum::<usize>();
    if removed_events == 0 {
        return Ok(PreparedLayers {
            data: data.to_vec(),
            count: validate_layers(data, count, plates)?,
            removed_plates: vec![],
            removed_events: 0,
        });
    }
    ensure!(
        total > removed_events
            && plates.keys().all(|id| all.contains_key(id))
            && plates.keys().copied().eq(1..=plates.len())
            && all.keys().copied().eq(1..=all.len()),
        "Layer colour transition references a missing plate"
    );
    let removed_plates = all
        .keys()
        .filter(|id| !plates.contains_key(id))
        .copied()
        .collect();
    let edits = records
        .iter()
        .filter(|(_, id, _)| !plates.contains_key(id))
        .map(|(node, _, _)| (node.range(), String::new()))
        .collect();
    let prepared = crate::geometry::edit(data, edits)?;
    let count = validate_layers(&prepared, count, plates)?;
    ensure!(
        count + removed_events == total,
        "Layer transition count changed unexpectedly"
    );
    Ok(PreparedLayers {
        data: prepared,
        count,
        removed_plates,
        removed_events,
    })
}

/// Verify CRCs of all output entries without accumulating their uncompressed payloads.
pub(crate) fn validate_archive(path: &Path, expected: &[(String, u64)]) -> Result<()> {
    crate::archive::metadata(path)?;
    let mut archive = zip::ZipArchive::new(File::open(path)?)?;
    ensure!(
        archive.len() == expected.len(),
        "Output archive membership changed"
    );
    for (name, size) in expected {
        let mut entry = archive.by_name(name)?;
        ensure!(entry.size() == *size, "Output size mismatch: {name}");
        let actual = std::io::copy(&mut entry, &mut std::io::sink())?;
        ensure!(actual == *size, "Truncated output member: {name}");
    }
    Ok(())
}

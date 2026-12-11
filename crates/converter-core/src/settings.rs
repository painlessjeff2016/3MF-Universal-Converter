//! Conservative settings policy, mirrored from the Python baseline at 38da32f.
use anyhow::{bail, ensure, Result};
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use std::{
    collections::{BTreeSet, HashMap, HashSet},
    sync::LazyLock,
};
pub type Settings = Map<String, Value>;
static KEYS: LazyLock<HashMap<String, HashSet<String>>> = LazyLock::new(|| {
    serde_json::from_str(include_str!("policy_keys.json")).expect("bundled option sets")
});
pub fn member(group: &str, key: &str) -> bool {
    KEYS[group].contains(key)
}
pub fn classify(k: &str) -> &'static str {
    if member("trusted", k)
        || k.contains("gcode")
        || k.contains("plugin")
        || k.starts_with("printhost_")
    {
        "trusted"
    } else if member("printer", k) || ["print_extruder_id", "print_extruder_variant"].contains(&k) {
        "machine"
    } else if member("multimaterial", k)
        || ["prime_tower_", "wipe_tower_", "toolchange_"]
            .iter()
            .any(|p| k.starts_with(p))
    {
        "multimaterial"
    } else if member("filament", k) {
        "filament"
    } else if k == "travel_speed_z"
        || ["_speed", "_acceleration", "_jerk", "_junction_deviation"]
            .iter()
            .any(|s| k.ends_with(s))
        || k.starts_with("accel_to_decel")
    {
        "motion"
    } else if member("print", k) {
        "process"
    } else {
        "unknown"
    }
}
#[derive(Debug, Default, Clone, Serialize, Deserialize)]
pub struct Report {
    pub preserved: Vec<String>,
    pub adapted: Vec<String>,
    pub target_retained: Vec<String>,
    pub unsupported: Vec<String>,
    pub warnings: Vec<String>,
}
pub fn first(v: &Value) -> &Value {
    if let Some(a) = v.as_array() {
        a.first().unwrap_or(&Value::Null)
    } else {
        v
    }
}
pub fn string(v: &Value) -> String {
    v.as_str()
        .map(str::to_owned)
        .unwrap_or_else(|| v.to_string())
}
pub fn array<'a>(s: &'a Settings, k: &str) -> Result<&'a Vec<Value>> {
    s.get(k)
        .and_then(Value::as_array)
        .ok_or_else(|| anyhow::anyhow!("Missing or invalid {k}"))
}
pub fn enabled(v: &Value) -> bool {
    ["1", "true", "yes", "enabled"].contains(&string(first(v)).trim().to_lowercase().as_str())
}
/// Python equality treats booleans, integers and equal floats as equivalent in containers.
fn python_equal(a: &Value, b: &Value) -> bool {
    fn integer(v: &Value) -> Option<i128> {
        match v {
            Value::Bool(v) => Some(i128::from(*v)),
            Value::Number(n) if !n.is_f64() => n
                .as_i64()
                .map(i128::from)
                .or_else(|| n.as_u64().map(i128::from)),
            _ => None,
        }
    }
    match (a, b) {
        (Value::Array(a), Value::Array(b)) => {
            a.len() == b.len() && a.iter().zip(b).all(|(a, b)| python_equal(a, b))
        }
        (Value::Object(a), Value::Object(b)) => {
            a.len() == b.len()
                && a.iter()
                    .all(|(k, a)| b.get(k).is_some_and(|b| python_equal(a, b)))
        }
        _ if (a.is_number() || a.is_boolean()) && (b.is_number() || b.is_boolean()) => {
            match (integer(a), integer(b)) {
                (Some(a), Some(b)) => a == b,
                (Some(i), None) => b
                    .as_f64()
                    .is_some_and(|f| f.fract() == 0. && f as i128 == i),
                (None, Some(i)) => a
                    .as_f64()
                    .is_some_and(|f| f.fract() == 0. && f as i128 == i),
                (None, None) => a.as_f64() == b.as_f64(),
            }
        }
        _ => a == b,
    }
}
/// Slicer indices use Python int(): numeric values truncate, strings are base-ten integers.
fn integer(v: &Value) -> Result<i128> {
    match v {
        Value::Bool(v) => Ok(i128::from(*v)),
        Value::Number(n) => {
            if let Some(i) = n.as_i64() {
                Ok(i128::from(i))
            } else if let Some(i) = n.as_u64() {
                Ok(i128::from(i))
            } else {
                let f = n
                    .as_f64()
                    .ok_or_else(|| anyhow::anyhow!("Invalid filament index"))?;
                ensure!(f.is_finite(), "Invalid filament index");
                Ok(f as i128)
            }
        }
        Value::String(s) => {
            let s = s.trim();
            let digits = s.trim_start_matches(['+', '-']);
            ensure!(!digits.is_empty()&&digits.split('_').all(|group|!group.is_empty()&&group.bytes().all(|b|b.is_ascii_digit())),"Invalid filament index");
            Ok(s.replace('_', "").parse()?)
        }
        _ => bail!("Invalid filament index"),
    }
}
pub fn truthy(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::String(s) => !s.is_empty(),
        Value::Array(a) => !a.is_empty(),
        Value::Object(o) => !o.is_empty(),
        Value::Number(n) => n.as_f64().is_some_and(|n| n != 0.),
    }
}
pub fn adapt_shape(v: &Value, t: &Value) -> Result<Value> {
    if let Some(ta) = t.as_array() {
        if let Some(va) = v.as_array() {
            if va.len() != ta.len() {
                if ta.len() == 1 && !va.is_empty() && va.iter().all(|x| python_equal(x, &va[0])) {
                    return Ok(json!([va[0]]));
                }
                bail!("Incompatible vector length");
            }
            return Ok(v.clone());
        }
        ensure!(ta.len() == 1, "Ambiguous target vector");
        return Ok(json!([v]));
    }
    let v = if let Some(a) = v.as_array() {
        ensure!(a.len() == 1, "Cannot collapse multiple values");
        &a[0]
    } else {
        v
    };
    ensure!(
        std::mem::discriminant(v) == std::mem::discriminant(t)
            && (!v.is_number() || v.is_f64() == t.is_f64()),
        "Incompatible scalar types"
    );
    Ok(v.clone())
}
fn normalize(k: &str, v: Value) -> Value {
    match v {
        Value::Array(a) => Value::Array(a.into_iter().map(|v| normalize(k, v)).collect()),
        Value::String(s) if k == "ensure_vertical_shell_thickness" && s == "enabled" => {
            json!("ensure_all")
        }
        v => v,
    }
}
pub fn merge(source: &Settings, target: &Settings) -> (Settings, Report) {
    let mut result = target.clone();
    let mut report = Report::default();
    for (k, v) in source {
        if classify(k) != "process" {
            report.target_retained.push(k.clone());
            continue;
        }
        let Some(t) = target.get(k) else {
            report.unsupported.push(k.clone());
            if member("protected", k) {
                report
                    .warnings
                    .push(format!("Protected author setting unsupported: {k}"));
            }
            continue;
        };
        match adapt_shape(v, t) {
            Ok(mut a) => {
                if k == "fuzzy_skin"
                    && ((v == "none" && t == "disabled_fuzzy")
                        || (v == "disabled_fuzzy" && t == "none"))
                {
                    a = t.clone();
                }
                a = normalize(k, a);
                if python_equal(&a, v) {
                    report.preserved.push(k.clone());
                } else {
                    report.adapted.push(k.clone());
                }
                result.insert(k.clone(), a);
            }
            Err(e) => {
                report.warnings.push(format!("{k}: {e}"));
                report.target_retained.push(k.clone());
            }
        }
    }
    (result, report)
}
pub type MaterialMap = std::collections::BTreeMap<String, String>;

/// Parse explicit, case-sensitive FROM=TO pairs; no implicit substitutions.
pub fn parse_material_map(input: &str) -> Result<MaterialMap> {
    let mut map = MaterialMap::new();
    for pair in input.split(',').filter(|p| !p.trim().is_empty()) {
        let (from, to) = pair
            .split_once('=')
            .ok_or_else(|| anyhow::anyhow!("Expected material mapping FROM=TO"))?;
        let (from, to) = (from.trim(), to.trim());
        ensure!(
            !from.is_empty() && !to.is_empty() && !to.contains('='),
            "Invalid material mapping"
        );
        ensure!(
            map.insert(from.into(), to.into()).is_none(),
            "Duplicate material mapping for {from}"
        );
    }
    Ok(map)
}

pub fn palette_mapping(s: &Settings, t: &Settings) -> Result<Vec<usize>> {
    palette_mapping_with_materials(s, t, &MaterialMap::new(), true)
}

pub fn palette_mapping_with_materials(
    s: &Settings,
    t: &Settings,
    materials: &MaterialMap,
    strict: bool,
) -> Result<Vec<usize>> {
    let colours = array(s, "filament_colour")?;
    let refs = array(t, "filament_colour")?;
    let types = array(s, "filament_type")?;
    let rt = array(t, "filament_type")?;
    ensure!(
        !colours.is_empty()
            && !refs.is_empty()
            && types.len() == colours.len()
            && rt.len() == refs.len(),
        "Invalid source or reference filament palette"
    );
    for to in materials.values() {
        ensure!(
            rt.iter().any(|v| string(v) == *to),
            "No reference calibration for replacement material {to}"
        );
    }
    colours
        .iter()
        .zip(types)
        .map(|(c, m)| {
            let candidates: Vec<_> = rt
                .iter()
                .enumerate()
                .filter(|(_, v)| {
                    if let Some(to) = materials.get(&string(m)) {
                        string(v) == *to
                    } else {
                        python_equal(v, m)
                    }
                })
                .map(|(i, _)| i)
                .collect();
            if candidates.is_empty() && !strict {
                return Ok(0);
            }
            let fallback = *candidates.first().ok_or_else(|| {
                anyhow::anyhow!("No reference calibration for material {}", string(m))
            })?;
            Ok(candidates
                .into_iter()
                .find(|&i| string(&refs[i]).eq_ignore_ascii_case(&string(c)))
                .unwrap_or(fallback))
        })
        .collect()
}
pub fn expand(
    r: &mut Settings,
    s: &Settings,
    t: &Settings,
    report: &mut Report,
    mapping: &[usize],
) -> Result<()> {
    let colours = array(s, "filament_colour")?;
    let refs = array(t, "filament_colour")?;
    let n = colours.len();
    let nr = refs.len();
    let indices = t
        .get("filament_self_index")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let variants = t
        .get("filament_extruder_variant")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let mut rows = Vec::new();
    let mut new_indices = Vec::new();
    if indices.len() > nr {
        ensure!(
            variants.len() == indices.len(),
            "Inconsistent reference calibration variant metadata"
        );
        let owners = indices.iter().map(integer).collect::<Result<Vec<_>>>()?;
        ensure!(
            owners.iter().all(|&i| i >= 1 && i <= nr as i128),
            "Invalid reference calibration self-index"
        );
        let groups: Vec<Vec<usize>> = (1..=nr)
            .map(|i| {
                owners
                    .iter()
                    .enumerate()
                    .filter(|(_, o)| **o == i as i128)
                    .map(|(j, _)| j)
                    .collect()
            })
            .collect();
        ensure!(
            groups.iter().all(|g| !g.is_empty()),
            "Missing reference calibration variant rows"
        );
        for (slot, &i) in mapping.iter().enumerate() {
            for &j in &groups[i] {
                rows.push(j);
                new_indices.push(json!((slot + 1).to_string()));
            }
        }
    }
    for (k, v) in t {
        let Some(a) = v.as_array() else { continue };
        let bed = ["cool", "hot", "textured", "textured_cool"]
            .iter()
            .any(|p| {
                k == &format!("{p}_plate_temp") || k == &format!("{p}_plate_temp_initial_layer")
            });
        if member("extra", k)
            || [
                "filament_nozzle_map",
                "filament_volume_map",
                "filament_is_mixed",
                "filament_mixed_components",
                "filament_mixed_gradient",
                "filament_mixed_gradient_curve",
                "filament_mixed_gradient_per_part",
                "filament_mixed_gradient_range",
                "filament_mixed_sublayer_ratios",
            ]
            .contains(&k.as_str())
            || (member("filament", k) && !member("printer", k))
            || bed
        {
            let expanded = if !rows.is_empty() && a.len() == indices.len() {
                Some(rows.iter().map(|&j| a[j].clone()).collect())
            } else if a.len() == nr {
                Some(mapping.iter().map(|&i| a[i].clone()).collect())
            } else if a.len() == 1 {
                Some(vec![a[0].clone(); n])
            } else {
                None
            };
            if let Some(v) = expanded {
                r.insert(k.clone(), Value::Array(v));
            }
        }
    }
    if nr > 1 {
        for (i, &m) in mapping.iter().enumerate() {
            if !string(&colours[i]).eq_ignore_ascii_case(&string(&refs[m])) {
                report.warnings.push(format!(
                    "Filament {}: no exact colour match; using reference calibration {}.",
                    i + 1,
                    m + 1
                ));
            }
        }
    }
    for k in [
        "filament_colour",
        "filament_multi_colour",
        "filament_colour_type",
    ] {
        if let Some(v) = s.get(k) {
            if v.as_array().is_some_and(|a| a.len() == n) {
                r.insert(k.into(), v.clone());
            } else if k == "filament_colour" {
                bail!("Invalid source palette");
            } else if r.contains_key(k) {
                report.warnings.push(format!(
                    "{k}: incompatible source vector; review colour metadata"
                ));
            }
        }
    }
    r.insert("filament_map".into(), json!(vec!["1"; n]));
    r.insert(
        "filament_self_index".into(),
        if rows.is_empty() {
            json!((1..=n).map(|i| i.to_string()).collect::<Vec<_>>())
        } else {
            Value::Array(new_indices)
        },
    );
    for k in ["flush_volumes_matrix", "flush_volumes_vector"] {
        if t.contains_key(k) || s.contains_key(k) {
            let v = if k.ends_with("matrix") {
                (0..n)
                    .flat_map(|i| (0..n).map(move |j| json!(if i == j { "0" } else { "140" })))
                    .collect()
            } else if let Some(a) = t
                .get(k)
                .and_then(Value::as_array)
                .filter(|a| a.len() == 2 * nr)
            {
                mapping
                    .iter()
                    .flat_map(|&i| [a[2 * i].clone(), a[2 * i + 1].clone()])
                    .collect()
            } else {
                vec![json!("0"); 2 * n]
            };
            r.insert(k.into(), Value::Array(v));
        }
    }
    if n > 1 {
        report.warnings.push("Filament purge calibration is not validated; configure purge volumes if using automatic changes.".into());
    }
    for k in &KEYS["slots"] {
        if let (Some(v), Some(tv)) = (s.get(k), t.get(k)) {
            let adapted = adapt_shape(v, tv).and_then(|v| {
                let a = v.as_array().cloned().unwrap_or_else(|| vec![v.clone()]);
                ensure!(
                    a.iter()
                        .all(|x| integer(x).is_ok_and(|i| i >= 0 && i <= n as i128)),
                    "Filament assignment outside source palette"
                );
                Ok(v)
            });
            if let Ok(v) = adapted {
                r.insert(k.clone(), v);
                if !report.preserved.contains(k) {
                    report.preserved.push(k.clone());
                }
                report.target_retained.retain(|x| x != k);
            } else {
                report
                    .warnings
                    .push(format!("{k}: verify source filament assignment"));
            }
        }
    }
    Ok(())
}
fn overrides(v: &Value) -> Result<BTreeSet<String>> {
    Ok(v.as_str()
        .ok_or_else(|| anyhow::anyhow!("Invalid target override structure"))?
        .split(';')
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .collect())
}
fn join(s: BTreeSet<String>) -> Value {
    json!(s.into_iter().collect::<Vec<_>>().join(";"))
}
pub fn rebuild(r: &mut Settings, t: &Settings, report: &Report, mapping: &[usize]) -> Result<()> {
    let original = array(t, "different_settings_to_system")?;
    let nr = t
        .get("filament_settings_id")
        .and_then(Value::as_array)
        .map(Vec::len)
        .filter(|&n| n > 0)
        .unwrap_or(1);
    let n = array(r, "filament_colour")?.len().max(1);
    ensure!(
        mapping.len() == n && mapping.iter().all(|&i| i < nr),
        "Invalid reference filament mapping"
    );
    ensure!(
        original.len() == nr + 2 && original.iter().all(Value::is_string),
        "Invalid target override structure"
    );
    let mut process = overrides(&original[0])?;
    let mut machine = overrides(original.last().unwrap())?;
    let mut filament = BTreeSet::new();
    for k in report.preserved.iter().chain(&report.adapted) {
        if r.contains_key(k)
            && (classify(k) == "process" || member("slots", k) || k == "enable_prime_tower")
        {
            process.insert(k.clone());
        }
    }
    for k in t.keys() {
        if r.contains_key(k) {
            match classify(k) {
                "machine" => {
                    machine.insert(k.clone());
                }
                "filament" => {
                    filament.insert(k.clone());
                }
                _ => {}
            }
        }
    }
    for k in [
        "machine_start_gcode",
        "machine_end_gcode",
        "machine_pause_gcode",
        "change_filament_gcode",
        "before_layer_change_gcode",
        "layer_change_gcode",
        "time_lapse_gcode",
    ] {
        if r.contains_key(k) {
            machine.insert(k.into());
        }
    }
    for k in [
        "plugins",
        "slicing_pipeline_plugin",
        "post_process",
        "enable_arc_fitting",
    ] {
        if r.contains_key(k) {
            process.insert(k.into());
        }
    }
    let mut out = vec![join(process)];
    for &i in mapping {
        let mut f = filament.clone();
        f.extend(overrides(&original[i + 1])?);
        out.push(join(f));
    }
    out.push(join(machine));
    r.insert("different_settings_to_system".into(), Value::Array(out));
    for k in [
        "printer_settings_id",
        "print_settings_id",
        "filament_settings_id",
        "inherits_group",
        "default_print_profile",
        "default_filament_profile",
        "print_compatible_printers",
    ] {
        if let Some(v) = t.get(k) {
            let v = if k == "filament_settings_id" {
                let a = array(t, k)?;
                ensure!(a.len() == nr, "Invalid reference filament presets");
                json!(mapping.iter().map(|&i| a[i].clone()).collect::<Vec<_>>())
            } else if k == "inherits_group" {
                let a = array(t, k)?;
                ensure!(a.len() == nr + 2, "Invalid reference inheritance structure");
                let mut b = vec![a[0].clone()];
                b.extend(mapping.iter().map(|&i| a[i + 1].clone()));
                b.push(a.last().unwrap().clone());
                json!(b)
            } else {
                v.clone()
            };
            r.insert(k.into(), v);
        } else {
            r.remove(k);
        }
    }
    Ok(())
}
pub fn monochrome(r: &mut Settings, t: &Settings) {
    for (k, v) in t {
        if k.starts_with("filament_") || k.starts_with("flush_") {
            r.insert(k.clone(), v.clone());
        }
    }
    for k in KEYS["slots"].iter().map(String::as_str).chain(["extruder"]) {
        if r.contains_key(k) {
            r.insert(k.into(), t.get(k).cloned().unwrap_or(json!("0")));
        }
    }
    for k in [
        "enable_prime_tower",
        "purge_in_prime_tower",
        "flush_into_infill",
        "flush_into_objects",
        "flush_into_support",
        "ooze_prevention",
        "enable_mixed_color_sublayer",
    ] {
        if r.contains_key(k) {
            r.insert(k.into(), json!("0"));
        }
    }
    if r.contains_key("filament_self_index") {
        r.insert("filament_self_index".into(), json!(["1"]));
    }
}

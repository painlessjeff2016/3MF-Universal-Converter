//! Filament usage diagnostics only: never prune or renumber a preserved palette.
use crate::{
    geometry::Layout,
    project::{self, Members, LAYERS, MODEL, MODEL_SETTINGS},
    settings::{self, Settings},
};
use anyhow::{ensure, Context, Result};
use std::collections::{BTreeSet, HashMap, HashSet};
#[derive(Default)]
struct Scan {
    triangles: usize,
    counts: HashMap<usize, usize>,
    components: Vec<(String, Option<String>)>,
    bad: bool,
}
pub fn paint_states(code: &str) -> Option<BTreeSet<usize>> {
    if code.is_empty() {
        return Some(BTreeSet::from([0]));
    }
    let nib: Vec<_> = code
        .chars()
        .rev()
        .map(|c| c.to_digit(16).map(|n| n as usize))
        .collect::<Option<_>>()?;
    let (mut pos, mut pending) = (0, 1);
    let mut out = BTreeSet::new();
    while pending > 0 {
        let c = *nib.get(pos)?;
        pos += 1;
        let split = c & 3;
        if split > 0 {
            pending += split;
        } else {
            pending -= 1;
            let mut s = (c >> 2) & 3;
            if s == 3 {
                s = *nib.get(pos)? + 3;
                pos += 1;
            }
            out.insert(s);
        }
    }
    Some(out)
}
type ModelScans = HashMap<String, HashMap<String, Scan>>;
fn scans(m: &Members) -> Result<(HashSet<String>, ModelScans)> {
    let mut painted = HashSet::new();
    let mut docs = HashMap::new();
    for (name, data) in m {
        if name.to_lowercase().ends_with(".model") {
            let doc = project::xml(data)?;
            if doc.descendants().any(|n| {
                n.attributes()
                    .any(|a| ["paint_color", "mmu_segmentation"].contains(&a.name()))
            }) {
                painted.insert(name.clone());
            }
            docs.insert(name.clone(), doc);
        }
    }
    let mut scans = HashMap::new();
    if !painted.is_empty() {
        for (name, doc) in docs {
            if name != MODEL && !painted.contains(&name) {
                continue;
            }
            let mut objects = HashMap::new();
            for n in doc.descendants().filter(|n| n.has_tag_name("object")) {
                let Some(id) = n.attribute("id") else {
                    continue;
                };
                let mut scan = Scan::default();
                for c in n.descendants() {
                    if c.has_tag_name("triangle") {
                        scan.triangles += 1;
                        let code = c
                            .attributes()
                            .find(|a| ["paint_color", "mmu_segmentation"].contains(&a.name()))
                            .map(|a| a.value())
                            .unwrap_or("");
                        if let Some(states) = paint_states(code) {
                            for s in states {
                                *scan.counts.entry(s).or_default() += 1;
                            }
                        } else {
                            scan.bad = true;
                        }
                    } else if c.has_tag_name("component") {
                        if let Some(id) = c.attribute("objectid") {
                            scan.components.push((
                                id.into(),
                                c.attributes()
                                    .find(|a| a.name() == "path")
                                    .map(|a| a.value().trim_start_matches('/').into()),
                            ));
                        }
                    }
                }
                objects.insert(id.into(), scan);
            }
            scans.insert(name, objects);
        }
    }
    Ok((painted, scans))
}
fn positive(v: Option<&String>) -> Option<usize> {
    v.and_then(|s| s.parse().ok()).filter(|&i| i > 0)
}
fn usage(m: &Members, s: &Settings) -> Result<HashMap<String, BTreeSet<usize>>> {
    if let Some(data) = m.get(LAYERS) {
        let doc = project::xml(data)?;
        ensure!(
            !doc.descendants().any(|n| n.has_tag_name("code")
                || (n.has_tag_name("layer")
                    && (n.attribute("type") == Some("2")
                        || ["tool_change", "color_change", "colour_change"].contains(
                            &n.attribute("gcode")
                                .unwrap_or("")
                                .trim()
                                .to_lowercase()
                                .as_str()
                        )))),
            "colour-change layers"
        );
    }
    let doc = project::xml(project::get(m, MODEL_SETTINGS)?)?;
    let objects: Vec<_> = doc
        .descendants()
        .filter(|n| n.has_tag_name("object"))
        .collect();
    ensure!(!objects.is_empty(), "missing object data");
    let (painted, scans) = scans(m)?;
    ensure!(
        scans.values().all(|s| s.values().all(|o| !o.bad)),
        "unreadable painted-colour data"
    );
    let mut obj_used = HashMap::new();
    let mut used = BTreeSet::new();
    let mut mapped = BTreeSet::new();
    for o in objects {
        let id = o.attribute("id").context("Missing object ID")?;
        let md = project::metadata(o);
        let parts: Vec<_> = o.children().filter(|n| n.has_tag_name("part")).collect();
        let normal = parts
            .iter()
            .filter(|p| p.attribute("subtype").unwrap_or("normal_part") == "normal_part")
            .count();
        let parts: Vec<_> = if parts.is_empty() {
            vec![None]
        } else {
            parts.into_iter().map(Some).collect()
        };
        let mut ou = BTreeSet::new();
        for part in parts {
            let pm = part.map(project::metadata).unwrap_or_default();
            let sub = part
                .and_then(|p| p.attribute("subtype"))
                .unwrap_or("normal_part");
            if sub == "modifier_part" {
                if let Some(i) = positive(pm.get("extruder")) {
                    ou.insert(i);
                }
                continue;
            }
            if sub != "normal_part" {
                continue;
            }
            let base = positive(pm.get("extruder"))
                .or_else(|| positive(md.get("extruder")))
                .unwrap_or(1);
            let hist = if painted.is_empty() {
                None
            } else {
                let ro = scans
                    .get(MODEL)
                    .and_then(|s| s.get(id))
                    .context("could not match painted object")?;
                if !ro.components.is_empty() && part.and_then(|p| p.attribute("id")).is_some() {
                    let pid = part.unwrap().attribute("id").unwrap();
                    let (cid, path) = ro
                        .components
                        .iter()
                        .find(|(cid, _)| cid == pid)
                        .context("could not match painted part")?;
                    let fname = path.as_deref().unwrap_or(MODEL);
                    if painted.contains(fname) {
                        Some(
                            &scans
                                .get(fname)
                                .and_then(|s| s.get(cid))
                                .context("could not match painted component")?
                                .counts,
                        )
                    } else {
                        None
                    }
                } else if ro.triangles > 0 {
                    if !painted.contains(MODEL) {
                        None
                    } else {
                        ensure!(normal <= 1, "ambiguous painted volumes");
                        Some(&ro.counts)
                    }
                } else {
                    anyhow::bail!("could not match painted colours");
                }
            };
            let states: BTreeSet<_> = hist
                .into_iter()
                .flat_map(|h| h.iter())
                .filter(|(k, v)| **k > 0 && **v > 0)
                .map(|(&k, _)| k)
                .collect();
            mapped.extend(&states);
            let unpainted =
                hist.is_none_or(|h| h.get(&0).copied().unwrap_or(0) > 0) || states.is_empty();
            ou.extend(states);
            if unpainted {
                ou.insert(base);
            }
        }
        used.extend(&ou);
        obj_used.insert(id.into(), ou);
    }
    let every: BTreeSet<_> = scans
        .values()
        .flat_map(|s| s.values())
        .flat_map(|o| o.counts.iter())
        .filter(|(k, v)| **k > 0 && **v > 0)
        .map(|(&k, _)| k)
        .collect();
    ensure!(
        every.is_subset(&mapped),
        "painted colours that belong to no printable object"
    );
    for n in doc.descendants().filter(|n| n.has_tag_name("metadata")) {
        if [
            "wall_filament",
            "sparse_infill_filament",
            "solid_infill_filament",
            "support_filament",
            "support_interface_filament",
        ]
        .contains(&n.attribute("key").unwrap_or(""))
        {
            if let Some(i) = n
                .attribute("value")
                .and_then(|v| v.parse::<usize>().ok())
                .filter(|&i| i > 0)
            {
                used.insert(i);
            }
        }
    }
    for k in [
        "wall_filament",
        "sparse_infill_filament",
        "solid_infill_filament",
        "support_filament",
        "support_interface_filament",
    ] {
        if let Some(v) = s.get(k) {
            if let Ok(n) = settings::string(settings::first(v)).parse::<f64>() {
                if n > 0. {
                    used.insert(n as usize);
                }
            }
        }
    }
    ensure!(
        !used.is_empty()
            && used.last().copied().unwrap_or(0) <= settings::array(s, "filament_colour")?.len(),
        "filament numbers outside the project's filament list"
    );
    Ok(obj_used)
}
pub fn warnings(
    m: &Members,
    s: &Settings,
    layout: &Layout,
    automatic: Option<bool>,
    manual: bool,
) -> Result<Vec<String>> {
    if settings::array(s, "filament_colour")?.len() <= 1 {
        return Ok(vec![]);
    }
    let usage = usage(m, s).ok();
    let mut out = vec![];
    for (&id, objects) in layout {
        if objects.is_empty() {
            continue;
        }
        let known = usage
            .as_ref()
            .filter(|u| objects.iter().all(|o| u.contains_key(o)));
        if let Some(u) = known {
            let used: BTreeSet<_> = objects.iter().flat_map(|o| u[o].iter()).collect();
            let n = used.len();
            if n > 1 && automatic == Some(false) {
                out.push(format!("Plate {id}: {n} colours require manual changes or rearrangement; assignments retained."));
            } else if n > 1 && automatic.is_none() {
                out.push(format!("Plate {id}: verify automatic filament switching; reference capability is unconfirmed."));
            } else if n > 1 && automatic == Some(false) && !manual {
                out.push(format!(
                    "Plate {id}: exceeds confirmed filament capacity; review mapping."
                ));
            }
        } else {
            out.push(format!(
                "Plate {id}: filament usage uncertain; verify before printing."
            ));
        }
    }
    Ok(out)
}

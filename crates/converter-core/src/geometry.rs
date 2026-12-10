//! Per-plate centering with component transforms, retaining all vertex and paint bytes.
use crate::project::{self, Bed, Members, MODEL};
use anyhow::{ensure, Context, Result};
use roxmltree::Node;
use std::collections::{BTreeMap, HashMap, HashSet};
pub type Layout = BTreeMap<usize, Vec<String>>;
pub type Shifts = HashMap<String, (f64, f64)>;
type Transform = [f64; 12];
const IDENTITY: Transform = [1., 0., 0., 0., 1., 0., 0., 0., 1., 0., 0., 0.];
pub fn layout(data: &[u8]) -> Result<Layout> {
    let doc = project::xml(data)?;
    let mut plates = BTreeMap::new();
    for n in doc.descendants().filter(|n| n.has_tag_name("plate")) {
        let md = project::metadata(n);
        let id = md
            .get("plater_id")
            .map(|s| s.parse())
            .transpose()?
            .unwrap_or(plates.len() + 1);
        ensure!(
            id >= 1 && !plates.contains_key(&id),
            "Invalid or duplicate plate ID"
        );
        let objects = n
            .children()
            .filter(|n| n.has_tag_name("model_instance"))
            .map(|n| {
                project::metadata(n)
                    .get("object_id")
                    .cloned()
                    .context("Missing plate object ID")
            })
            .collect::<Result<_>>()?;
        plates.insert(id, objects);
    }
    ensure!(!plates.is_empty(), "No plates found");
    ensure!(
        plates.keys().copied().eq(1..=plates.len()),
        "Non-consecutive plate IDs"
    );
    Ok(plates)
}
pub fn plate_center(id: usize, count: usize, bed: Bed) -> (f64, f64) {
    let cols = ((count as f64).sqrt() - 1e-9).ceil().max(1.) as usize;
    let (x, y) = bed.center();
    (
        x + ((id - 1) % cols) as f64 * bed.width() * 1.2,
        y - ((id - 1) / cols) as f64 * bed.depth() * 1.2,
    )
}
fn transform(n: Node<'_, '_>) -> Result<Transform> {
    let Some(s) = n.attribute("transform") else {
        return Ok(IDENTITY);
    };
    let values = s
        .split_whitespace()
        .map(str::parse::<f64>)
        .collect::<std::result::Result<Vec<_>, _>>()?;
    ensure!(
        values.len() == 12 && values.iter().all(|v| v.is_finite()),
        "Invalid build transformation"
    );
    Ok(values.try_into().unwrap())
}
fn apply(t: Transform, p: [f64; 3]) -> [f64; 3] {
    [
        t[0] * p[0] + t[3] * p[1] + t[6] * p[2] + t[9],
        t[1] * p[0] + t[4] * p[1] + t[7] * p[2] + t[10],
        t[2] * p[0] + t[5] * p[1] + t[8] * p[2] + t[11],
    ]
}
fn walk(
    members: &Members,
    path: &str,
    id: &str,
    chain: &[Transform],
    active: &mut HashSet<(String, String)>,
    bounds: &mut Option<[f64; 4]>,
) -> Result<()> {
    ensure!(
        active.len() < 128 && active.insert((path.into(), id.into())),
        "Cyclic or excessively deep model components"
    );
    let doc = project::xml(project::get(members, path)?)?;
    if let Some(o) = doc
        .descendants()
        .find(|n| n.has_tag_name("object") && n.attribute("id") == Some(id))
    {
        if let Some(mesh) = o.children().find(|n| n.has_tag_name("mesh")) {
            for v in mesh.descendants().filter(|n| n.has_tag_name("vertex")) {
                let mut p = [0.; 3];
                for (i, k) in ["x", "y", "z"].iter().enumerate() {
                    p[i] = v
                        .attribute(*k)
                        .context("Missing mesh coordinate")?
                        .parse()?;
                }
                for &t in chain {
                    p = apply(t, p);
                }
                ensure!(p.iter().all(|v| v.is_finite()), "Non-finite mesh bounds");
                match bounds {
                    Some(b) => {
                        b[0] = b[0].min(p[0]);
                        b[1] = b[1].min(p[1]);
                        b[2] = b[2].max(p[0]);
                        b[3] = b[3].max(p[1]);
                    }
                    None => *bounds = Some([p[0], p[1], p[0], p[1]]),
                }
            }
        } else {
            for c in o.descendants().filter(|n| n.has_tag_name("component")) {
                let mut transforms = vec![transform(c)?];
                transforms.extend_from_slice(chain);
                let cp = c
                    .attributes()
                    .find(|a| a.name() == "path")
                    .map(|a| a.value())
                    .unwrap_or(path)
                    .trim_start_matches('/');
                walk(
                    members,
                    cp,
                    c.attribute("objectid")
                        .context("Missing component object ID")?,
                    &transforms,
                    active,
                    bounds,
                )?;
            }
        }
    }
    active.remove(&(path.into(), id.into()));
    Ok(())
}
pub fn shifts(
    members: &Members,
    plates: &Layout,
    source: Bed,
    target: Bed,
) -> Result<(Shifts, Vec<String>)> {
    let mut out = HashMap::new();
    let mut warnings = vec![];
    let doc = project::xml(project::get(members, MODEL)?)?;
    for (&id, objects) in plates {
        let (sx, sy) = plate_center(id, plates.len(), source);
        let (tx, ty) = plate_center(id, plates.len(), target);
        for o in objects {
            ensure!(
                out.insert(o.clone(), (tx - sx, ty - sy)).is_none(),
                "Repeated object instance: {o}"
            );
        }
        if objects.is_empty() {
            continue;
        }
        let mut bounds = None;
        for item in doc.descendants().filter(|n| n.has_tag_name("item")) {
            if let Some(oid) = item
                .attribute("objectid")
                .filter(|o| objects.iter().any(|s| s == o))
            {
                walk(
                    members,
                    MODEL,
                    oid,
                    &[transform(item)?],
                    &mut HashSet::new(),
                    &mut bounds,
                )?;
            }
        }
        if let Some([x0, y0, x1, y1]) = bounds {
            for o in objects {
                out.insert(o.clone(), (tx - (x0 + x1) / 2., ty - (y0 + y1) / 2.));
            }
            if x1 - x0 > target.width() || y1 - y0 > target.depth() {
                warnings.push(format!("Plate {id}: combined models exceed target bed dimensions; rearrange before slicing."));
            }
        } else {
            warnings.push(format!(
                "Plate {id}: mesh bounds unavailable; retained relative positioning."
            ));
        }
    }
    Ok((out, warnings))
}
/// Replace only attribute spans; namespaces, unknown extensions and mesh payload stay intact.
pub fn translate(data: &[u8], shifts: &Shifts) -> Result<Vec<u8>> {
    let doc = project::xml(data)?;
    let root = doc.root_element();
    ensure!(
        root.attribute("unit").unwrap_or("millimeter") == "millimeter",
        "Only millimeter-based models are supported"
    );
    let build = root
        .children()
        .find(|n| n.has_tag_name("build"))
        .context("Missing model build section")?;
    let items: Vec<_> = build
        .children()
        .filter(|n| n.has_tag_name("item"))
        .collect();
    ensure!(!items.is_empty(), "No build items found");
    let mut edits = vec![];
    for n in items {
        let mut t = transform(n)?;
        let oid = n
            .attribute("objectid")
            .context("Missing object plate assignment")?;
        let &(dx, dy) = shifts.get(oid).context("Missing object plate assignment")?;
        t[9] += dx;
        t[10] += dy;
        ensure!(
            t.iter().all(|v| v.is_finite()),
            "Non-finite translated transform"
        );
        let value = t
            .iter()
            .map(|v| v.to_string())
            .collect::<Vec<_>>()
            .join(" ");
        if let Some(a) = n.attributes().find(|a| a.name() == "transform") {
            edits.push((a.range(), format!("transform=\"{value}\"")));
        } else {
            let range = n.range();
            let text = std::str::from_utf8(&data[range.clone()])?;
            let end = text.find('>').context("Invalid build item tag")?;
            let pos = range.start + end - usize::from(text.as_bytes()[end - 1] == b'/');
            edits.push((pos..pos, format!(" transform=\"{value}\"")));
        }
    }
    edit(data, edits)
}
pub fn edit(data: &[u8], mut edits: Vec<(std::ops::Range<usize>, String)>) -> Result<Vec<u8>> {
    edits.sort_by_key(|(r, _)| r.start);
    let mut out = data.to_vec();
    for (r, s) in edits.into_iter().rev() {
        out.splice(r, s.bytes());
    }
    project::xml(&out)?;
    Ok(out)
}
pub fn remove_paint(data: &[u8]) -> Result<Vec<u8>> {
    let doc = project::xml(data)?;
    let edits = doc
        .descendants()
        .flat_map(|n| n.attributes())
        .filter(|a| ["paint_color", "mmu_segmentation"].contains(&a.name()))
        .map(|a| (a.range(), String::new()))
        .collect();
    edit(data, edits)
}
pub fn remap_settings(data: &[u8]) -> Result<Vec<u8>> {
    let doc = project::xml(data)?;
    let mut edits = vec![];
    for n in doc.descendants().filter(|n| n.has_tag_name("metadata")) {
        let k = n.attribute("key").unwrap_or("");
        let Some(a) = n.attributes().find(|a| a.name() == "value") else {
            continue;
        };
        let value = if crate::settings::member("slots", k) || k == "extruder" {
            let i = a.value().parse::<i64>()?;
            Some(if i == 0 && k != "extruder" { "0" } else { "1" })
        } else if k == "filament_maps" {
            Some("1")
        } else if k == "filament_volume_maps" {
            Some("0")
        } else {
            None
        };
        if let Some(v) = value {
            edits.push((a.range(), format!("value=\"{v}\"")));
        }
    }
    edit(data, edits)
}

//! Per-plate centering with component transforms, retaining all vertex and paint bytes.
use crate::model::{self, Transform};
use crate::project::{self, Bed, Members, MODEL};
use anyhow::{ensure, Context, Result};
use quick_xml::events::Event;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
pub type Layout = BTreeMap<usize, Vec<String>>;
pub type Shifts = HashMap<String, (f64, f64)>;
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
fn overlaps_plate(bounds: [f64; 4], id: usize, count: usize, bed: Bed) -> bool {
    let (cx, cy) = plate_center(id, count, bed);
    bounds[0] <= cx + bed.width() / 2.
        && bounds[2] >= cx - bed.width() / 2.
        && bounds[1] <= cy + bed.depth() / 2.
        && bounds[3] >= cy - bed.depth() / 2.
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
    cache: &mut HashMap<String, model::Index>,
) -> Result<()> {
    ensure!(
        active.len() < 128 && active.insert((path.into(), id.into())),
        "Cyclic or excessively deep model components"
    );
    if !cache.contains_key(path) {
        cache.insert(
            path.into(),
            model::parse(project::get(members, path)?, true)?,
        );
    }
    let index = &cache[path];
    if let Some(o) = index.objects.get(id) {
        if o.mesh {
            for &vertex in &o.vertices {
                let mut p = vertex;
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
            // Release the cache borrow before recursively loading another sub-model.
            let components = o
                .components
                .iter()
                .map(|c| (c.id.clone(), c.path.clone(), c.transform))
                .collect::<Vec<_>>();
            for (id, cp, t) in components {
                let mut transforms = vec![t];
                transforms.extend_from_slice(chain);
                walk(
                    members,
                    cp.as_deref().unwrap_or(path),
                    &id,
                    &transforms,
                    active,
                    bounds,
                    cache,
                )?;
            }
        }
    }
    active.remove(&(path.into(), id.into()));
    Ok(())
}
/// Center assigned objects and retain zero shifts for validated off-plate objects.
pub fn shifts(
    members: &Members,
    plates: &Layout,
    source: Bed,
    target: Bed,
) -> Result<(Shifts, Vec<String>)> {
    let mut out = HashMap::new();
    let mut warnings = vec![];
    let mut cache = HashMap::new();
    let root = model::parse(project::get(members, MODEL)?, true)?;
    let items = root
        .items
        .iter()
        .map(|i| (i.id.clone(), i.transform))
        .collect::<Vec<_>>();
    cache.insert(MODEL.into(), root);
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
        for (oid, t) in &items {
            if objects.contains(oid) {
                walk(
                    members,
                    MODEL,
                    oid,
                    &[*t],
                    &mut HashSet::new(),
                    &mut bounds,
                    &mut cache,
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
    // Unassigned objects can be parked in the workspace. Preserve them only
    // when their complete transformed mesh bounds are outside every source
    // and target plate, so they cannot silently become printable geometry.
    let parked: BTreeSet<_> = items
        .iter()
        .filter(|(id, _)| !out.contains_key(id))
        .map(|(id, _)| id.clone())
        .collect();
    for oid in &parked {
        let mut bounds = None;
        for (id, t) in &items {
            if id == oid {
                walk(
                    members,
                    MODEL,
                    oid,
                    &[*t],
                    &mut HashSet::new(),
                    &mut bounds,
                    &mut cache,
                )?;
            }
        }
        let bounds = bounds.with_context(|| {
            format!("Cannot validate off-plate object {oid}: mesh bounds unavailable")
        })?;
        for &id in plates.keys() {
            ensure!(
                !overlaps_plate(bounds, id, plates.len(), source),
                "Unassigned object {oid} overlaps source plate {id}; fix its plate assignment in the slicer"
            );
            ensure!(
                !overlaps_plate(bounds, id, plates.len(), target),
                "Unassigned object {oid} would overlap target plate {id}; fix its plate assignment in the slicer"
            );
        }
        out.insert(oid.clone(), (0., 0.));
    }
    if !parked.is_empty() {
        warnings.push(format!(
            "Preserved positions of {} off-plate object(s); excluded from plate centering.",
            parked.len()
        ));
    }
    Ok((out, warnings))
}
/// Replace only attribute spans; namespaces, unknown extensions and mesh payload stay intact.
pub fn translate(data: &[u8], shifts: &Shifts) -> Result<Vec<u8>> {
    let mut edits = Vec::new();
    let mut in_build = false;
    let mut depth = 0;
    let mut builds = 0;
    let mut items = 0;
    let mut all_items = 0;
    model::visit(data, |event, range| {
        match event {
            Event::Start(e) | Event::Empty(e) => {
                if e.local_name().as_ref() == b"item" {
                    all_items += 1;
                }
                match e.local_name().as_ref() {
                    b"model" if depth == 0 => ensure!(
                        model::attr(e, b"unit")?.as_deref().unwrap_or("millimeter") == "millimeter",
                        "Only millimeter-based models are supported"
                    ),
                    b"build" if depth == 1 => {
                        in_build = true;
                        builds += 1;
                    }
                    b"item" if in_build && depth == 2 => {
                        let mut t = model::transform(model::attr(e, b"transform")?.as_deref())?;
                        let id = model::attr(e, b"objectid")?
                            .context("Missing object plate assignment")?;
                        let &(dx, dy) =
                            shifts.get(&id).context("Missing object plate assignment")?;
                        // Zero shifts include validated parked objects. Leave
                        // their transform bytes (and precision) intact.
                        if dx != 0. || dy != 0. {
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
                            let mut location = None;
                            for attribute in e.attributes() {
                                let attribute = attribute?;
                                if attribute.key.as_ref() == b"transform" {
                                    location = Some(model::attribute_range(e, &attribute, &range)?);
                                }
                            }
                            if let Some(location) = location {
                                edits.push((location, format!("transform=\"{value}\"")));
                            } else {
                                let pos =
                                    range.end - 1 - usize::from(matches!(event, Event::Empty(_)));
                                edits.push((pos..pos, format!(" transform=\"{value}\"")));
                            }
                        }
                        items += 1;
                    }
                    _ => {}
                }
                if matches!(event, Event::Start(_)) {
                    depth += 1;
                } else if e.local_name().as_ref() == b"build" && depth == 1 {
                    in_build = false;
                }
            }
            Event::End(e) => {
                depth -= 1;
                if e.local_name().as_ref() == b"build" && depth == 1 {
                    in_build = false;
                }
            }
            _ => {}
        }
        Ok(())
    })?;
    ensure!(builds == 1, "Missing or unexpected model build section");
    ensure!(items > 0, "No build items found");
    ensure!(items == all_items, "Unexpected build item structure");
    edit(data, edits)
}
pub fn edit(data: &[u8], mut edits: Vec<(std::ops::Range<usize>, String)>) -> Result<Vec<u8>> {
    edits.sort_by_key(|(r, _)| r.start);
    let mut out = Vec::with_capacity(data.len());
    let mut cursor = 0;
    for (range, replacement) in edits {
        ensure!(
            range.start >= cursor && range.end >= range.start && range.end <= data.len(),
            "Overlapping or invalid XML edits"
        );
        out.extend_from_slice(&data[cursor..range.start]);
        out.extend_from_slice(replacement.as_bytes());
        cursor = range.end;
    }
    out.extend_from_slice(&data[cursor..]);
    model::visit(&out, |_, _| Ok(()))?;
    Ok(out)
}
pub fn remove_paint(data: &[u8]) -> Result<Vec<u8>> {
    let mut edits = vec![];
    model::visit(data, |event, range| {
        if let Event::Start(tag) | Event::Empty(tag) = event {
            for a in tag.attributes() {
                let a = a?;
                if [b"paint_color".as_slice(), b"mmu_segmentation"]
                    .contains(&a.key.local_name().as_ref())
                {
                    edits.push((model::attribute_range(tag, &a, &range)?, String::new()));
                }
            }
        }
        Ok(())
    })?;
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

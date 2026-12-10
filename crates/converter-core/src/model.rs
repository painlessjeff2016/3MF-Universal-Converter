//! Streaming model scans: retain vertices and component references, never triangle XML trees.
use anyhow::{bail, ensure, Context, Result};
use quick_xml::{
    events::{BytesStart, Event},
    name::ResolveResult,
    reader::NsReader,
};
use std::{collections::HashMap, ops::Range};
pub type Transform = [f64; 12];
pub const IDENTITY: Transform = [1., 0., 0., 0., 1., 0., 0., 0., 1., 0., 0., 0.];
pub fn attr(tag: &BytesStart<'_>, key: &[u8]) -> Result<Option<String>> {
    for a in tag.attributes() {
        let a = a?;
        if a.key.as_ref() == key
            || ([b"path".as_slice(), b"paint_color", b"mmu_segmentation"].contains(&key)
                && a.key.local_name().as_ref() == key)
        {
            return Ok(Some(
                a.normalized_value(quick_xml::XmlVersion::Implicit1_0)?
                    .into_owned(),
            ));
        }
    }
    Ok(None)
}
/// Attributes borrow the validated event's raw tag bytes. Use their parser-provided
/// spans instead of searching text, which could match a lookalike inside another value.
pub fn attribute_range(
    tag: &BytesStart<'_>,
    attribute: &quick_xml::events::attributes::Attribute<'_>,
    event: &Range<usize>,
) -> Result<Range<usize>> {
    let raw = tag.as_ref();
    let base = raw.as_ptr() as usize;
    let start = (attribute.key.as_ref().as_ptr() as usize)
        .checked_sub(base)
        .context("Invalid XML attribute span")?;
    let end = (attribute.value.as_ptr() as usize)
        .checked_sub(base)
        .context("Invalid XML attribute value span")?
        + attribute.value.len()
        + 1;
    ensure!(
        start < end && end <= raw.len(),
        "Invalid XML attribute span"
    );
    Ok(event.start + 1 + start..event.start + 1 + end)
}
pub fn transform(s: Option<&str>) -> Result<Transform> {
    let Some(s) = s else { return Ok(IDENTITY) };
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
/// Validate one UTF-8 XML document and visit events with byte spans for surgical edits.
fn xml_character(c: char) -> bool {
    matches!(c,'\u{9}'|'\u{a}'|'\u{d}'|'\u{20}'..='\u{d7ff}'|'\u{e000}'..='\u{fffd}'|'\u{10000}'..='\u{10ffff}')
}
fn name_start(c: char) -> bool {
    matches!(
        c,
        'A'..='Z' | 'a'..='z' | '_'
            | '\u{c0}'..='\u{d6}' | '\u{d8}'..='\u{f6}' | '\u{f8}'..='\u{2ff}'
            | '\u{370}'..='\u{37d}' | '\u{37f}'..='\u{1fff}' | '\u{200c}'..='\u{200d}'
            | '\u{2070}'..='\u{218f}' | '\u{2c00}'..='\u{2fef}' | '\u{3001}'..='\u{d7ff}'
            | '\u{f900}'..='\u{fdcf}' | '\u{fdf0}'..='\u{fffd}' | '\u{10000}'..='\u{effff}'
    )
}
fn valid_name(name: &[u8]) -> Result<bool> {
    let name = std::str::from_utf8(name)?;
    let mut count = 0;
    for part in name.split(':') {
        count += 1;
        let mut chars = part.chars();
        if !chars.next().is_some_and(name_start)||!chars.all(|c|name_start(c)||matches!(c,'-'|'.'|'0'..='9'|'\u{b7}'|'\u{300}'..='\u{36f}'|'\u{203f}'..='\u{2040}')){return Ok(false);}
    }
    Ok(count <= 2)
}
pub fn visit(data: &[u8], mut f: impl FnMut(&Event<'_>, Range<usize>) -> Result<()>) -> Result<()> {
    let text = std::str::from_utf8(data)?;
    ensure!(text.chars().all(xml_character), "Invalid XML character");
    let mut reader = NsReader::from_reader(data);
    reader.config_mut().check_comments = true;
    let (mut depth, mut roots) = (0usize, 0usize);
    loop {
        let start = reader.buffer_position() as usize;
        let (namespace, event) = reader.read_resolved_event()?;
        ensure!(
            !matches!(namespace, ResolveResult::Unknown(_)),
            "Unbound XML namespace prefix"
        );
        let range = start..reader.buffer_position() as usize;
        match &event {
            Event::Start(e) | Event::Empty(e) => {
                ensure!(valid_name(e.name().as_ref())?, "Invalid XML element name");
                if depth == 0 {
                    roots += 1;
                    ensure!(roots == 1, "Multiple XML roots");
                }
                let check_expanded = e.attributes_raw().contains(&b':');
                let mut expanded_names = Vec::new();
                for a in e.attributes() {
                    let a = a?;
                    ensure!(valid_name(a.key.as_ref())?, "Invalid XML attribute name");
                    ensure!(
                        !a.value.contains(&b'<'),
                        "Unescaped less-than in XML attribute"
                    );
                    ensure!(
                        a.normalized_value(quick_xml::XmlVersion::Implicit1_0)?
                            .chars()
                            .all(xml_character),
                        "Invalid XML attribute character"
                    );
                    if a.key.as_ref() != b"xmlns" && !a.key.as_ref().starts_with(b"xmlns:") {
                        let (namespace, local) = reader.resolver().resolve_attribute(a.key);
                        ensure!(
                            !matches!(namespace, ResolveResult::Unknown(_)),
                            "Unbound XML attribute prefix"
                        );
                        if check_expanded {
                            let namespace = match namespace {
                                ResolveResult::Bound(uri) => Some(uri.as_ref().to_vec()),
                                _ => None,
                            };
                            let key = (namespace, local.as_ref().to_vec());
                            ensure!(
                                !expanded_names.contains(&key),
                                "Duplicate expanded XML attribute"
                            );
                            expanded_names.push(key);
                        }
                    }
                }
                if matches!(&event, Event::Start(_)) {
                    depth += 1;
                }
            }
            Event::End(_) => {
                ensure!(depth > 0, "Unexpected XML closing tag");
                depth -= 1;
            }
            Event::Text(t) => {
                ensure!(
                    depth > 0 || t.decode()?.trim().is_empty(),
                    "Text outside XML root"
                );
            }
            Event::CData(_) => ensure!(depth > 0, "CDATA outside XML root"),
            Event::GeneralRef(r) => {
                ensure!(depth > 0, "Entity outside XML root");
                if let Some(c) = r.resolve_char_ref()? {
                    ensure!(xml_character(c), "Invalid XML character reference");
                } else {
                    ensure!(
                        ["lt", "gt", "amp", "apos", "quot"].contains(&r.decode()?.as_ref()),
                        "Unknown XML entity"
                    );
                }
            }
            Event::DocType(_) => bail!("DTD declarations are unsupported"),
            Event::Eof => {
                ensure!(depth == 0 && roots == 1, "Incomplete XML document");
                return Ok(());
            }
            _ => {}
        }
        f(&event, range)?;
    }
}
#[derive(Default)]
pub struct Object {
    pub mesh: bool,
    pub vertices: Vec<[f64; 3]>,
    pub components: Vec<Component>,
    pub triangles: usize,
    pub counts: HashMap<usize, usize>,
    pub bad: bool,
}
pub struct Component {
    pub id: String,
    pub path: Option<String>,
    pub transform: Transform,
}
pub struct Item {
    pub id: String,
    pub transform: Transform,
}
#[derive(Default)]
pub struct Index {
    pub objects: HashMap<String, Object>,
    pub items: Vec<Item>,
    pub painted: bool,
}
pub fn parse(data: &[u8], geometry: bool) -> Result<Index> {
    let mut out = Index::default();
    let mut current = None;
    visit(data, |event, _| {
        match event {
            Event::Start(e) | Event::Empty(e) => {
                let name = e.local_name();
                let name = name.as_ref();
                if name == b"object" {
                    current = attr(e, b"id")?;
                    if let Some(id) = &current {
                        out.objects.insert(id.clone(), Object::default());
                    }
                } else if name == b"item" {
                    if let Some(id) = attr(e, b"objectid")? {
                        out.items.push(Item {
                            id,
                            transform: transform(attr(e, b"transform")?.as_deref())?,
                        });
                    }
                } else if let Some(object) = current.as_ref().and_then(|id| out.objects.get_mut(id))
                {
                    match name {
                        b"mesh" => object.mesh = true,
                        b"vertex" if geometry => {
                            let mut point = [0.0f64; 3];
                            for (i, key) in [b"x", b"y", b"z"].iter().enumerate() {
                                point[i] =
                                    attr(e, *key)?.context("Missing mesh coordinate")?.parse()?;
                            }
                            ensure!(
                                point.iter().all(|v| v.is_finite()),
                                "Non-finite mesh bounds"
                            );
                            object.vertices.push(point);
                        }
                        b"component" => {
                            if let Some(id) = attr(e, b"objectid")? {
                                object.components.push(Component {
                                    id,
                                    path: attr(e, b"path")?
                                        .map(|p| p.trim_start_matches('/').into()),
                                    transform: transform(attr(e, b"transform")?.as_deref())?,
                                });
                            }
                        }
                        b"triangle" if !geometry => {
                            object.triangles += 1;
                            let paint = attr(e, b"paint_color")?.or(attr(e, b"mmu_segmentation")?);
                            out.painted |= paint.is_some();
                            if let Some(states) =
                                crate::filament::paint_states(paint.as_deref().unwrap_or(""))
                            {
                                for state in states {
                                    *object.counts.entry(state).or_default() += 1;
                                }
                            } else {
                                object.bad = true;
                            }
                        }
                        _ => {}
                    }
                }
                if name == b"object" && matches!(event, Event::Empty(_)) {
                    current = None;
                }
            }
            Event::End(e) if e.local_name().as_ref() == b"object" => current = None,
            _ => {}
        }
        Ok(())
    })?;
    Ok(out)
}

//! Cheap, bounded archive inspection for the file browser; never load model meshes.
use anyhow::{ensure, Context, Result};
use converter_core::{
    project::{self, Profile, MODEL, SETTINGS},
    settings::{self, first, string},
};
use std::{
    fs::File,
    io::{Cursor, Read},
    path::{Path, PathBuf},
    sync::Arc,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Orca,
    Ad5x,
    Prusa,
    Plain,
    Bad,
}
impl Kind {
    pub fn convertible(self) -> bool {
        matches!(self, Self::Orca | Self::Ad5x)
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Orca => "Bambu / Orca",
            Self::Ad5x => "AD5X",
            Self::Prusa => "PrusaSlicer",
            Self::Plain => "Model only",
            Self::Bad => "Unreadable",
        }
    }
    pub fn status(self) -> &'static str {
        match self {
            Self::Orca | Self::Ad5x => "Ready",
            Self::Prusa => "Unsupported project format",
            Self::Plain => "No print profile",
            Self::Bad => "Unreadable",
        }
    }
}
#[derive(Debug, Clone)]
pub struct Preview {
    pub width: usize,
    pub height: usize,
    pub rgba: Vec<u8>,
}
#[derive(Debug, Clone)]
pub struct Inspection {
    pub kind: Kind,
    pub app: String,
    pub printer: String,
    pub layer: String,
    pub filaments: usize,
    pub materials: String,
    pub colours: Vec<String>,
    pub preview: Option<Arc<Preview>>,
    pub note: String,
}
impl Default for Inspection {
    fn default() -> Self {
        Self {
            kind: Kind::Bad,
            app: String::new(),
            printer: String::new(),
            layer: String::new(),
            filaments: 0,
            materials: String::new(),
            colours: vec![],
            preview: None,
            note: String::new(),
        }
    }
}
#[derive(Debug, Clone)]
pub struct Reference {
    pub path: PathBuf,
    pub model: String,
    pub name: String,
    pub width: f64,
    pub depth: f64,
    pub nozzle: f64,
    pub filaments: usize,
}
impl Reference {
    pub fn load(path: &Path) -> Result<Self> {
        let p = Profile::load(path)?;
        let colours = settings::array(&p.settings, "filament_colour")?;
        ensure!(
            p.nozzles.len() == 1 && !colours.is_empty(),
            "Reference must have one nozzle and at least one filament"
        );
        let model = string(first(&p.settings["printer_model"]));
        let name = p
            .settings
            .get("printer_settings_id")
            .map(first)
            .filter(|v| settings::truthy(v))
            .map(string)
            .unwrap_or_else(|| model.clone());
        Ok(Self {
            path: p.source,
            model,
            name,
            width: p.bed.width(),
            depth: p.bed.depth(),
            nozzle: p.nozzles[0],
            filaments: colours.len(),
        })
    }
    pub fn details(&self) -> String {
        format!(
            "{}\n{} × {} mm · {} mm nozzle\n{} reference filament{}",
            self.name,
            self.width,
            self.depth,
            self.nozzle,
            self.filaments,
            if self.filaments == 1 { "" } else { "s" }
        )
    }
}
fn bounded<R: Read>(r: R, limit: u64) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    r.take(limit + 1).read_to_end(&mut bytes)?;
    ensure!(
        bytes.len() as u64 <= limit,
        "Preview or configuration exceeds browser inspection limit"
    );
    Ok(bytes)
}
fn value(s: &settings::Settings, k: &str) -> String {
    s.get(k)
        .map(first)
        .filter(|v| !v.is_null())
        .map(string)
        .unwrap_or_default()
}
pub fn decode_preview(bytes: &[u8]) -> Result<Preview> {
    let mut reader = image::ImageReader::new(Cursor::new(bytes)).with_guessed_format()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(8192);
    limits.max_image_height = Some(8192);
    limits.max_alloc = Some(64 * 1024 * 1024);
    reader.limits(limits);
    let image = reader.decode()?.thumbnail(512, 384).to_rgba8();
    Ok(Preview {
        width: image.width() as usize,
        height: image.height() as usize,
        rgba: image.into_raw(),
    })
}
fn read(path: &Path) -> Result<Inspection> {
    let mut z = zip::ZipArchive::new(File::open(path)?)?;
    let names = z.file_names().map(str::to_owned).collect::<Vec<_>>();
    let mut info = Inspection::default();
    if names.iter().any(|n| n == SETTINGS) {
        let s = project::parse_settings(&bounded(z.by_name(SETTINGS)?, 16 * 1024 * 1024)?)?;
        info.kind = if value(&s, "printer_model").contains("AD5X") {
            Kind::Ad5x
        } else {
            Kind::Orca
        };
        info.printer = value(&s, "printer_settings_id");
        if info.printer.is_empty() {
            info.printer = value(&s, "printer_model");
        }
        info.layer = value(&s, "layer_height");
        info.colours = s
            .get("filament_colour")
            .and_then(|v| v.as_array())
            .map(|a| a.iter().map(string).collect())
            .unwrap_or_default();
        info.filaments = info.colours.len().max(1);
        let mut materials = vec![];
        if let Some(a) = s.get("filament_type").and_then(|v| v.as_array()) {
            for v in a {
                let name = string(v);
                if !materials.contains(&name) {
                    materials.push(name);
                }
            }
        }
        info.materials = materials.join(", ");
    } else if let Some(name) = names
        .iter()
        .find(|n| n.ends_with("Slic3r_PE.config") || n.ends_with("PrusaSlicer.config"))
    {
        info.kind = Kind::Prusa;
        info.app = "PrusaSlicer".into();
        let bytes = bounded(z.by_name(name)?, 16 * 1024 * 1024)?;
        let text = String::from_utf8_lossy(&bytes);
        let mut fields = std::collections::HashMap::new();
        for line in text.lines() {
            let line = line.trim().trim_start_matches(';').trim();
            if let Some((k, v)) = line.split_once('=') {
                fields.insert(k.trim(), v.trim().trim_matches('"'));
            }
        }
        info.printer = fields
            .get("printer_settings_id")
            .or_else(|| fields.get("printer_model"))
            .copied()
            .unwrap_or("")
            .into();
        info.layer = fields.get("layer_height").copied().unwrap_or("").into();
        info.colours = fields
            .get("filament_colour")
            .map(|v| v.split(';').map(|v| v.trim_matches('"').into()).collect())
            .unwrap_or_default();
        info.filaments = info.colours.len().max(1);
        info.materials = fields
            .get("filament_type")
            .copied()
            .unwrap_or("")
            .replace(';', ", ");
    } else {
        info.kind = Kind::Plain;
    }
    if names.iter().any(|n| n == MODEL) {
        let mut head = vec![];
        z.by_name(MODEL)?.take(4000).read_to_end(&mut head)?;
        let text = String::from_utf8_lossy(&head);
        let re = regex::Regex::new(r#"name="Application">([^<]+)<"#).expect("application regex");
        if let Some(m) = re.captures(&text) {
            info.app = m[1].into();
        }
    }
    for name in [
        "Metadata/plate_1.png",
        "Metadata/thumbnail.png",
        "Metadata/top_1.png",
        "Auxiliaries/.thumbnails/thumbnail_3mf.png",
    ] {
        if names.iter().any(|n| n == name) {
            match bounded(z.by_name(name)?, 4 * 1024 * 1024).and_then(|b| decode_preview(&b)) {
                Ok(p) => info.preview = Some(Arc::new(p)),
                Err(e) => info.note = format!("Preview unavailable: {e}"),
            };
            break;
        }
    }
    Ok(info)
}
pub fn inspect(path: &Path) -> Inspection {
    read(path).unwrap_or_else(|e| Inspection {
        note: format!("{e:#}"),
        ..Inspection::default()
    })
}
pub fn valid_source(path: &Path) -> bool {
    path.extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("3mf"))
}
pub fn canonical(path: &Path) -> Result<PathBuf> {
    path.canonicalize()
        .with_context(|| format!("Cannot read {}", path.display()))
}

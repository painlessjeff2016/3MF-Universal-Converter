//! GUI state and output planning, kept independent of the native window for testing.
use crate::inspect::{Inspection, Reference};
use anyhow::{ensure, Context, Result};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashSet,
    fs,
    io::Write,
    path::{Path, PathBuf},
    time::SystemTime,
};

pub fn home() -> PathBuf {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
}
pub fn config_root() -> PathBuf {
    if cfg!(target_os = "windows") {
        std::env::var_os("APPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(|| home().join(".config"))
    } else if cfg!(target_os = "macos") {
        home().join("Library/Application Support")
    } else {
        std::env::var_os("XDG_CONFIG_HOME")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| home().join(".config"))
    }
}
pub fn config_path() -> PathBuf {
    config_root().join("3MF Universal Converter Rust/settings.json")
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub dark: Option<bool>,
    pub src: String,
    #[serde(rename = "sub")]
    pub recursive: bool,
    pub mode: String,
    pub out: String,
    pub report: bool,
    #[serde(rename = "open")]
    pub open_folder: bool,
    pub skipdone: bool,
    pub tpl: String,
    pub size: [f32; 2],
    pub position: Option<[f32; 2]>,
    pub maximized: bool,
    pub side_width: f32,
    pub log_open: bool,
}
impl Default for Config {
    fn default() -> Self {
        let downloads = home().join("Downloads");
        Self {
            dark: None,
            src: if downloads.is_dir() {
                downloads
            } else {
                home()
            }
            .to_string_lossy()
            .into_owned(),
            recursive: false,
            mode: "same".into(),
            out: String::new(),
            report: true,
            open_folder: true,
            skipdone: true,
            tpl: String::new(),
            size: [1280., 920.],
            position: None,
            maximized: false,
            side_width: 360.,
            log_open: false,
        }
    }
}
impl Config {
    /// Read Python preferences only when no Rust settings exist. Never write to the Python file.
    pub fn load(path: &Path, legacy: Option<&Path>) -> (Self, Option<String>) {
        let source = if path.exists() {
            Some(path)
        } else {
            legacy.filter(|p| p.exists())
        };
        if let Some(p) = source {
            match fs::read(p).and_then(|b| {
                let value: serde_json::Value =
                    serde_json::from_slice(&b).map_err(std::io::Error::other)?;
                let mut config: Self =
                    serde_json::from_value(value.clone()).map_err(std::io::Error::other)?;
                if value.get("mode").is_none()
                    && value.get("same").and_then(|v| v.as_bool()) == Some(false)
                {
                    config.mode = "folder".into();
                }
                if value.get("size").is_none() {
                    if let Some(geom) = value.get("geom").and_then(|v| v.as_str()) {
                        if let Some((w, h)) = geom.split_once('x') {
                            let h = h.split(['+', '-']).next().unwrap_or("");
                            if let (Ok(w), Ok(h)) = (w.parse(), h.parse()) {
                                config.size = [w, h];
                            }
                        }
                    }
                }
                if value.get("position").is_none() {
                    if let Some(geom) = value.get("geom").and_then(|v| v.as_str()) {
                        let pattern = regex::Regex::new(r"^\d+x\d+([+-]\d+)([+-]\d+)$")
                            .expect("window geometry regex");
                        if let Some(m) = pattern.captures(geom) {
                            if let (Ok(x), Ok(y)) = (m[1].parse(), m[2].parse()) {
                                config.position = Some([x, y]);
                            }
                        }
                    }
                }
                Ok(config)
            }) {
                Ok(mut c) => {
                    c.normalize();
                    return (c, None);
                }
                Err(e) => {
                    return (
                        Self::default(),
                        Some(format!("Preferences could not be read: {e}")),
                    )
                }
            }
        }
        (Self::default(), None)
    }
    pub fn normalize(&mut self) {
        if self.mode != "folder" {
            self.mode = "same".into();
        }
        if !self.size.iter().all(|v| v.is_finite()) {
            self.size = [1280., 920.];
        }
        self.size[0] = self.size[0].clamp(940., 3840.);
        self.size[1] = self.size[1].clamp(640., 2160.);
        self.side_width = if self.side_width.is_finite() {
            self.side_width.clamp(300., 600.)
        } else {
            360.
        };
        if self
            .position
            .is_some_and(|p| !p.iter().all(|v| v.is_finite() && v.abs() <= 32768.))
        {
            self.position = None;
        }
    }
    pub fn save(&self, path: &Path) -> Result<()> {
        let parent = path.parent().context("Invalid preferences location")?;
        fs::create_dir_all(parent)?;
        let mut file = tempfile::NamedTempFile::new_in(parent)?;
        file.write_all(&serde_json::to_vec_pretty(self)?)?;
        file.as_file().sync_all()?;
        file.persist(path).map_err(|e| e.error)?;
        Ok(())
    }
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Status {
    Ready,
    Already,
    Running,
    Done,
    Warnings,
    Failed,
    Unsupported,
}
impl Status {
    pub fn label(&self, info: &Inspection) -> &'static str {
        match self {
            Self::Ready => "Ready",
            Self::Already => "Already converted",
            Self::Running => "Converting…",
            Self::Done => "Done",
            Self::Warnings => "Done (warnings)",
            Self::Failed => "Failed",
            Self::Unsupported => info.kind.status(),
        }
    }
    pub fn done(&self) -> bool {
        matches!(self, Self::Already | Self::Done | Self::Warnings)
    }
}
#[derive(Debug, Clone)]
pub struct Entry {
    pub path: PathBuf,
    pub info: Inspection,
    pub checked: bool,
    pub selected: bool,
    pub status: Status,
    pub message: String,
    pub output: Option<PathBuf>,
}
impl Entry {
    pub fn new(
        path: PathBuf,
        info: Inspection,
        config: &Config,
        reference: Option<&Reference>,
    ) -> Self {
        let status = if !info.kind.convertible() {
            Status::Unsupported
        } else if output_path(&path, config, reference).exists() {
            Status::Already
        } else {
            Status::Ready
        };
        Self {
            path,
            info,
            checked: false,
            selected: false,
            status,
            message: String::new(),
            output: None,
        }
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Filter {
    #[default]
    All,
    Ready,
    Converted,
    Unsupported,
}
impl Filter {
    pub const ALL: [Self; 4] = [Self::All, Self::Ready, Self::Converted, Self::Unsupported];
    pub fn label(self) -> &'static str {
        match self {
            Self::All => "All files",
            Self::Ready => "Ready to convert",
            Self::Converted => "Converted",
            Self::Unsupported => "Can't convert",
        }
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sort {
    Name,
    Kind,
    Printer,
    Layer,
    Filaments,
    Status,
}
pub fn visible(e: &Entry, query: &str, filter: Filter) -> bool {
    let query = query.trim().to_lowercase();
    if !query.is_empty()
        && !e
            .path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .to_lowercase()
            .contains(&query)
        && !e.info.printer.to_lowercase().contains(&query)
    {
        return false;
    }
    match filter {
        Filter::All => true,
        Filter::Ready => e.info.kind.convertible() && !e.status.done(),
        Filter::Converted => e.status.done(),
        Filter::Unsupported => !e.info.kind.convertible(),
    }
}
pub fn ordered(
    files: &[Entry],
    query: &str,
    filter: Filter,
    sort: Option<Sort>,
    descending: bool,
) -> Vec<usize> {
    let mut rows = files
        .iter()
        .enumerate()
        .filter(|(_, e)| visible(e, query, filter))
        .map(|(i, _)| i)
        .collect::<Vec<_>>();
    if let Some(sort) = sort {
        rows.sort_by(|&a, &b| {
            let (a, b) = (&files[a], &files[b]);
            let cmp = match sort {
                Sort::Name => a
                    .path
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .to_lowercase()
                    .cmp(
                        &b.path
                            .file_name()
                            .unwrap_or_default()
                            .to_string_lossy()
                            .to_lowercase(),
                    ),
                Sort::Kind => a.info.kind.label().cmp(b.info.kind.label()),
                Sort::Printer => a
                    .info
                    .printer
                    .to_lowercase()
                    .cmp(&b.info.printer.to_lowercase()),
                Sort::Layer => a
                    .info
                    .layer
                    .parse::<f64>()
                    .unwrap_or(0.)
                    .total_cmp(&b.info.layer.parse::<f64>().unwrap_or(0.)),
                Sort::Filaments => a.info.filaments.cmp(&b.info.filaments),
                Sort::Status => a.status.label(&a.info).cmp(b.status.label(&b.info)),
            };
            if descending {
                cmp.reverse()
            } else {
                cmp
            }
        });
    }
    rows
}
pub fn eligible(e: &Entry, skipdone: bool) -> bool {
    e.info.kind.convertible() && !(skipdone && e.status == Status::Already)
}
pub fn suffix(model: &str) -> String {
    let lower = model.to_ascii_lowercase();
    if lower == "flashforge adventurer 5x" {
        return "AD5X".into();
    }
    if lower == "flashforge adventurer 5m" {
        return "AD5M".into();
    }
    let mut s = String::new();
    let mut underscore = false;
    for c in model.chars() {
        if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
            s.push(c);
            underscore = false;
        } else if !underscore {
            s.push('_');
            underscore = true;
        }
    }
    let s = s.trim_matches('_');
    if s.is_empty() {
        "Universal".into()
    } else {
        s.into()
    }
}
pub fn output_path(source: &Path, config: &Config, reference: Option<&Reference>) -> PathBuf {
    let folder = if config.mode == "folder" && !config.out.trim().is_empty() {
        PathBuf::from(config.out.trim())
    } else {
        source.parent().unwrap_or(Path::new(".")).to_path_buf()
    };
    let mut name = source.file_stem().unwrap_or_default().to_os_string();
    name.push(format!(
        "_{}.3mf",
        suffix(reference.map(|r| r.model.as_str()).unwrap_or("Universal"))
    ));
    folder.join(name)
}
#[derive(Debug, Clone)]
pub struct Job {
    pub source: PathBuf,
    pub output: PathBuf,
}
fn collision_key(path: &Path) -> PathBuf {
    if cfg!(windows) {
        PathBuf::from(path.to_string_lossy().to_lowercase())
    } else {
        path.to_path_buf()
    }
}
pub fn plan(files: &[Entry], config: &Config, reference: &Reference) -> Result<Vec<Job>> {
    let mut reserved = HashSet::new();
    let mut jobs = vec![];
    for e in files
        .iter()
        .filter(|e| e.checked && e.info.kind.convertible())
    {
        let base = output_path(&e.path, config, Some(reference));
        let parent = base.parent().context("Invalid output folder")?;
        fs::create_dir_all(parent)?;
        let base = parent
            .canonicalize()?
            .join(base.file_name().context("Invalid output filename")?);
        let mut output = base.clone();
        let mut n = 2;
        while output.exists()
            || reserved.contains(&collision_key(&output))
            || output == reference.path
            || output == e.path
        {
            let mut name = base.file_stem().unwrap_or_default().to_os_string();
            name.push(format!("_{n}.3mf"));
            output = base.with_file_name(name);
            n += 1;
        }
        reserved.insert(collision_key(&output));
        jobs.push(Job {
            source: e.path.clone(),
            output,
        });
    }
    ensure!(!jobs.is_empty(), "Tick at least one project to convert");
    Ok(jobs)
}
/// Match Python's newest-first, 400-file, three-subfolder-level folder scan.
pub fn find_projects(folder: &Path, recursive: bool) -> Result<Vec<PathBuf>> {
    ensure!(folder.is_dir(), "Source folder not found");
    let mut found = vec![];
    let mut pending = vec![(folder.to_path_buf(), 0usize)];
    while let Some((folder, depth)) = pending.pop() {
        for item in
            fs::read_dir(&folder).with_context(|| format!("Cannot scan {}", folder.display()))?
        {
            let item = item?;
            let ty = item.file_type()?;
            if ty.is_dir()
                && recursive
                && depth < 3
                && !item.file_name().to_string_lossy().starts_with('.')
            {
                pending.push((item.path(), depth + 1));
            } else if (ty.is_file() || (ty.is_symlink() && item.path().is_file()))
                && crate::inspect::valid_source(&item.path())
            {
                let metadata = item.metadata()?;
                found.push((
                    metadata.modified().unwrap_or(SystemTime::UNIX_EPOCH),
                    item.path(),
                ));
            }
        }
    }
    found.sort_by(|a, b| b.cmp(a));
    Ok(found.into_iter().take(400).map(|(_, p)| p).collect())
}

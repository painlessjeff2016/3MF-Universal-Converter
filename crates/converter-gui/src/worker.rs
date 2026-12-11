//! File dialogs, inspection and conversion run off the event loop.
use crate::{
    inspect::{self, Inspection, Reference},
    state::{self, Job},
};
use converter_core::{
    convert_with_material_policy,
    settings::{MaterialMap, Report},
    Options,
};
use eframe::egui;
use std::{
    collections::BTreeSet,
    fs::OpenOptions,
    io::Write,
    path::{Path, PathBuf},
    sync::mpsc::Sender,
    time::{Duration, Instant},
};
#[derive(Debug, Clone, Copy)]
pub enum Dialog {
    Files,
    Source,
    Output,
    Reference,
}
#[derive(Debug)]
pub enum Event {
    Inspected(u64, PathBuf, Inspection),
    Scanned(u64, Result<usize, String>),
    Reference(u64, Result<Reference, String>, bool),
    Dialog(Dialog, Vec<PathBuf>),
    Status(PathBuf),
    Progress(f32, String),
    Converted(PathBuf, PathBuf, Result<Vec<String>, String>),
    Complete {
        ok: usize,
        failed: usize,
        folders: Vec<PathBuf>,
        seconds: f64,
    },
    Notice(String),
}
fn send(tx: &Sender<Event>, ctx: &egui::Context, event: Event) {
    let _ = tx.send(event);
    ctx.request_repaint();
}
pub fn scan(
    tx: Sender<Event>,
    ctx: egui::Context,
    generation: u64,
    paths: Vec<PathBuf>,
    recursive: bool,
) {
    std::thread::spawn(move || {
        let result = (|| -> anyhow::Result<usize> {
            let mut found = vec![];
            for path in paths {
                if path.is_dir() {
                    found.extend(state::find_projects(&path, recursive)?);
                } else if inspect::valid_source(&path) {
                    found.push(path);
                }
            }
            let mut unique = BTreeSet::new();
            let mut count = 0;
            for path in found {
                match inspect::canonical(&path) {
                    Ok(path) => {
                        if unique.insert(path.clone()) {
                            let info = inspect::inspect(&path);
                            send(&tx, &ctx, Event::Inspected(generation, path, info));
                            count += 1;
                        }
                    }
                    Err(e) => send(&tx, &ctx, Event::Notice(format!("{e:#}"))),
                }
            }
            Ok(count)
        })();
        send(
            &tx,
            &ctx,
            Event::Scanned(generation, result.map_err(|e| format!("{e:#}"))),
        );
    });
}
pub fn reference(tx: Sender<Event>, ctx: egui::Context, token: u64, path: PathBuf, confirm: bool) {
    std::thread::spawn(move || {
        let result = Reference::load(&path).map_err(|e| format!("{e:#}"));
        send(&tx, &ctx, Event::Reference(token, result, confirm));
    });
}
pub fn dialog(tx: Sender<Event>, ctx: egui::Context, kind: Dialog, folder: PathBuf) {
    std::thread::spawn(move || {
        let picker = rfd::FileDialog::new().set_directory(folder);
        let paths = match kind {
            Dialog::Files => picker
                .set_title("Add source 3MF projects")
                .add_filter("3MF projects", &["3mf"])
                .pick_files()
                .unwrap_or_default(),
            Dialog::Reference => picker
                .set_title("Choose a trusted printer reference")
                .add_filter("Printer reference", &["3mf", "json"])
                .pick_file()
                .into_iter()
                .collect(),
            Dialog::Source | Dialog::Output => picker
                .set_title(if matches!(kind, Dialog::Source) {
                    "Folder with 3MF projects"
                } else {
                    "Output folder"
                })
                .pick_folder()
                .into_iter()
                .collect(),
        };
        send(&tx, &ctx, Event::Dialog(kind, paths));
    });
}
pub fn write_report(path: &Path, report: &Report) -> anyhow::Result<()> {
    let mut name = path.as_os_str().to_os_string();
    name.push(".report.txt");
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(PathBuf::from(name))?;
    for (key, values) in [
        ("PRESERVED", &report.preserved),
        ("ADAPTED", &report.adapted),
        ("TARGET_RETAINED", &report.target_retained),
        ("UNSUPPORTED", &report.unsupported),
        ("WARNINGS", &report.warnings),
    ] {
        writeln!(file, "{key}\n{}\n", values.join("\n"))?;
    }
    file.sync_all()?;
    Ok(())
}
pub fn batch(
    tx: Sender<Event>,
    ctx: egui::Context,
    jobs: Vec<Job>,
    reference: PathBuf,
    monochrome: bool,
    reports: bool,
) {
    batch_with_materials(
        tx,
        ctx,
        jobs,
        reference,
        monochrome,
        reports,
        MaterialMap::new(),
        false,
    );
}

#[allow(clippy::too_many_arguments)]
pub fn batch_with_materials(
    tx: Sender<Event>,
    ctx: egui::Context,
    jobs: Vec<Job>,
    reference: PathBuf,
    monochrome: bool,
    reports: bool,
    materials: MaterialMap,
    strict: bool,
) {
    std::thread::spawn(move || {
        let start = Instant::now();
        let mut ok = 0;
        let mut failed = 0;
        let mut folders = BTreeSet::new();
        let count = jobs.len();
        for (index, job) in jobs.into_iter().enumerate() {
            send(&tx, &ctx, Event::Status(job.source.clone()));
            let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                let mut previous = 255;
                let mut last = Instant::now();
                convert_with_material_policy(
                    &job.source,
                    &reference,
                    &job.output,
                    Options {
                        force_monochrome: monochrome,
                    },
                    &materials,
                    strict,
                    |percent, message| {
                        if percent != previous || last.elapsed() > Duration::from_millis(100) {
                            send(
                                &tx,
                                &ctx,
                                Event::Progress(
                                    (index as f32 + percent as f32 / 100.) / count as f32,
                                    message.into(),
                                ),
                            );
                            previous = percent;
                            last = Instant::now();
                        }
                    },
                )
            }));
            let result = match outcome {
                Ok(result) => result.map_err(|e| format!("{e:#}")),
                Err(_) => Err(
                    "Conversion worker stopped unexpectedly; original project was preserved".into(),
                ),
            };
            let result = result.map(|report| {
                let mut warnings = vec![];
                for warning in &report.warnings {
                    if !warnings.contains(warning) {
                        warnings.push(warning.clone());
                    }
                }
                if reports {
                    if let Err(e) = write_report(&job.output, &report) {
                        warnings.push(format!("Report not written: {e}"));
                    }
                }
                warnings
            });
            if result.is_ok() {
                ok += 1;
                if let Some(folder) = job.output.parent() {
                    folders.insert(folder.to_path_buf());
                }
            } else {
                failed += 1;
            }
            send(&tx, &ctx, Event::Converted(job.source, job.output, result));
            send(
                &tx,
                &ctx,
                Event::Progress((index + 1) as f32 / count as f32, String::new()),
            );
        }
        send(
            &tx,
            &ctx,
            Event::Complete {
                ok,
                failed,
                folders: folders.into_iter().collect(),
                seconds: start.elapsed().as_secs_f64(),
            },
        );
    });
}
pub fn open_folder(tx: Sender<Event>, ctx: egui::Context, path: PathBuf, select: bool) {
    std::thread::spawn(move || {
        let result = if cfg!(target_os = "windows") {
            let mut command = std::process::Command::new("explorer.exe");
            if select {
                command.arg("/select,");
            }
            command.arg(&path).spawn()
        } else if cfg!(target_os = "macos") {
            let mut command = std::process::Command::new("open");
            if select {
                command.arg("-R");
            }
            command.arg(&path).spawn()
        } else {
            let folder = if select {
                path.parent().unwrap_or(&path)
            } else {
                &path
            };
            std::process::Command::new("xdg-open").arg(folder).spawn()
        };
        if let Err(e) = result {
            send(
                &tx,
                &ctx,
                Event::Notice(format!("Could not open folder: {e}")),
            );
        }
    });
}

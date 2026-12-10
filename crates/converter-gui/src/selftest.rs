//! Native smoke test: exercise the same inspection/worker/UI path and capture this app's frame.
use crate::{
    state::{Config, Status},
    ui::App,
};
use anyhow::{ensure, Result};
use eframe::egui;
use std::{
    io::Write,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
#[derive(Default)]
pub struct Outcome {
    pub complete: bool,
    pub error: Option<String>,
}
pub struct Session {
    pub directory: tempfile::TempDir,
    pub outcome: Arc<Mutex<Outcome>>,
    pub screenshot: Option<PathBuf>,
    started: Instant,
    timeout: Duration,
    phase: u8,
    frames: usize,
    original: Vec<u8>,
    captured: bool,
}
impl Session {
    pub fn prepare(
        screenshot: Option<PathBuf>,
        sample: Option<&Path>,
        trusted: Option<&Path>,
    ) -> Result<(Self, Config, PathBuf, PathBuf, PathBuf)> {
        let directory = tempfile::tempdir()?;
        let root = directory.path();
        let synthetic = root.join("Colour study.3mf");
        let source = sample
            .map(|p| p.canonicalize())
            .transpose()?
            .unwrap_or_else(|| synthetic.clone());
        let reference = trusted
            .map(|p| p.canonicalize())
            .transpose()?
            .unwrap_or_else(|| root.join("Trusted printer.json"));
        if trusted.is_none() {
            std::fs::write(
                &reference,
                include_bytes!("../../../rust/fixtures/reference.json"),
            )?;
        }
        let mut z = zip::ZipWriter::new(std::fs::File::create(&synthetic)?);
        for (name, bytes) in [
            (
                "Metadata/project_settings.config",
                include_bytes!("../../../rust/fixtures/source-settings.json").as_slice(),
            ),
            (
                "3D/3dmodel.model",
                include_bytes!("../../../rust/fixtures/main.model").as_slice(),
            ),
            (
                "Metadata/model_settings.config",
                include_bytes!("../../../rust/fixtures/model_settings.config").as_slice(),
            ),
            (
                "3D/Objects/part.model",
                include_bytes!("../../../rust/fixtures/part.model").as_slice(),
            ),
            ("Metadata/plate_1.png", crate::ICON),
        ] {
            z.start_file(name, zip::write::SimpleFileOptions::default())?;
            z.write_all(bytes)?;
        }
        z.finish()?;
        ensure!(std::fs::metadata(&source)?.len()<=64*1024*1024,"Native smoke-test samples must be at most 64 MiB (ordinary GUI conversion has no such limit)");
        let original = std::fs::read(&source)?;
        let config = Config {
            src: source
                .parent()
                .unwrap_or(root)
                .to_string_lossy()
                .into_owned(),
            out: root.join("Converted").to_string_lossy().into_owned(),
            mode: "folder".into(),
            open_folder: false,
            dark: Some(true),
            ..Config::default()
        };
        let config_file = root.join("settings.json");
        Ok((
            Self {
                directory,
                outcome: Arc::new(Mutex::new(Outcome::default())),
                screenshot,
                started: Instant::now(),
                timeout: Duration::from_secs(if sample.is_some() { 120 } else { 45 }),
                phase: 0,
                frames: 0,
                original,
                captured: false,
            },
            config,
            config_file,
            source,
            reference,
        ))
    }
    fn finish(&mut self, ctx: &egui::Context, error: Option<String>) {
        let mut outcome = self.outcome.lock().expect("self-test outcome");
        outcome.complete = true;
        outcome.error = error;
        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        self.phase = 255;
    }
    pub fn tick(&mut self, app: &mut App, ctx: &egui::Context) {
        if self.phase == 255 {
            return;
        }
        self.frames += 1;
        if self.started.elapsed() > self.timeout {
            self.finish(
                ctx,
                Some(format!("GUI smoke test timed out: {}", app.state)),
            );
            return;
        }
        for event in ctx.input(|i| i.events.clone()) {
            if let egui::Event::Screenshot { image, .. } = event {
                if let Some(path) = &self.screenshot {
                    let result = (|| -> Result<()> {
                        if let Some(parent) = path.parent() {
                            std::fs::create_dir_all(parent)?;
                        }
                        let pixels = image
                            .pixels
                            .iter()
                            .flat_map(|p| p.to_array())
                            .collect::<Vec<_>>();
                        image::save_buffer(
                            path,
                            &pixels,
                            image.width() as u32,
                            image.height() as u32,
                            image::ColorType::Rgba8,
                        )?;
                        Ok(())
                    })();
                    if let Err(e) = result {
                        self.finish(ctx, Some(format!("Screenshot failed: {e:#}")));
                        return;
                    }
                }
                self.captured = true;
            }
        }
        match self.phase {
            0 if !app.scanning && app.reference.is_some() && !app.files.is_empty() => {
                app.active = Some(app.files[0].path.clone());
                app.files[0].selected = true;
                app.files[0].checked = true;
                self.phase = 1;
                self.frames = 0;
            }
            1 if self.frames > 4 => {
                app.request_conversion(ctx);
                self.phase = 2;
            }
            2 if !app.busy => {
                let result = (|| -> Result<()> {
                    ensure!(
                        matches!(app.files[0].status, Status::Done | Status::Warnings),
                        "Conversion did not finish: {}",
                        app.files[0].message
                    );
                    let output = app.files[0]
                        .output
                        .as_ref()
                        .ok_or_else(|| anyhow::anyhow!("No output path"))?;
                    ensure!(output.exists(), "Missing converted project");
                    let mut report = output.as_os_str().to_os_string();
                    report.push(".report.txt");
                    ensure!(Path::new(&report).is_file(), "Missing conversion report");
                    ensure!(
                        std::fs::read(&app.files[0].path)? == self.original,
                        "Source was modified"
                    );
                    ensure!(
                        app.files[0].info.preview.is_some(),
                        "Thumbnail was not loaded"
                    );
                    Ok(())
                })();
                if let Err(e) = result {
                    self.finish(ctx, Some(format!("{e:#}")));
                    return;
                }
                self.phase = 3;
                self.frames = 0;
            }
            3 if self.frames > 4 => {
                if self.screenshot.is_some() {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(
                        egui::UserData::default(),
                    ));
                    self.phase = 4;
                } else {
                    self.finish(ctx, None);
                }
            }
            4 if self.captured => {
                self.captured = false;
                app.config.dark = Some(false);
                app.configure_theme(ctx);
                if let Some(path) = &self.screenshot {
                    let mut name = path.file_stem().unwrap_or_default().to_os_string();
                    name.push("-light.png");
                    self.screenshot = Some(path.with_file_name(name));
                }
                self.phase = 5;
                self.frames = 0;
            }
            5 if self.frames > 4 => {
                ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::default()));
                self.phase = 6;
            }
            6 if self.captured => self.finish(ctx, None),
            _ => {}
        }
    }
}

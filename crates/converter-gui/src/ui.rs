use crate::{
    inspect::Reference,
    state::{self, Config, Entry, Filter, Sort, Status},
    worker::{self, Dialog, Event},
    APP,
};
use eframe::egui::{self, Color32, RichText, TextureHandle, Vec2};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::mpsc::{self, Receiver, Sender},
    time::Duration,
};

const HELP:&str="BRING YOUR OWN PRINTER\n\n1. Choose a trusted OrcaSlicer reference project (.3mf) or project settings JSON.\n2. Add Bambu Studio / OrcaSlicer projects and tick the files to convert.\n3. Open results with File > Open Project in OrcaSlicer, inspect warnings, and reslice.\n\nThe reference supplies printer macros, machine settings and filament calibration. Source geometry, colours, plates and supported layer changes are preserved. Original files are never overwritten.\n\nCurrent scope: single-nozzle targets, equivalent nozzle diameters and matching reference material calibration. PrusaSlicer and model-only projects are shown but cannot be converted.\n\nCtrl/Cmd+O: add files\nCtrl/Cmd+A: check visible files\nCtrl/Cmd+Enter: convert\nF5: rescan\nCtrl/Cmd+F: search\nCtrl/Cmd+L: log\nSpace: toggle selected files\nDelete: remove selected files\n\nClick a row to preview. Ctrl/Cmd-click selects several rows; Shift-click selects a range. Right-click for file actions. Check all, None and Invert affect visible rows; hidden checked files still convert.";
#[derive(Clone, Copy)]
pub enum Tone {
    Normal,
    Ok,
    Warning,
    Error,
}
pub struct LogLine {
    pub text: String,
    pub tone: Tone,
}
pub struct App {
    pub config: Config,
    pub config_file: PathBuf,
    pub files: Vec<Entry>,
    pub reference: Option<Reference>,
    pub monochrome: bool,
    pub material_map: String,
    pub strict_materials: bool,
    pub busy: bool,
    pub scanning: bool,
    pub progress: f32,
    pub state: String,
    pub state_tone: Tone,
    pub query: String,
    pub filter: Filter,
    pub sort: Option<Sort>,
    pub descending: bool,
    pub active: Option<PathBuf>,
    pub last_outputs: Vec<PathBuf>,
    pub log: Vec<LogLine>,
    tx: Sender<Event>,
    rx: Receiver<Event>,
    generation: u64,
    reference_token: u64,
    pending_reference: Option<Reference>,
    reference_loading: bool,
    dialog_open: bool,
    confirm_monochrome: bool,
    help: bool,
    options: bool,
    about: bool,
    textures: HashMap<PathBuf, TextureHandle>,
    icon: Option<TextureHandle>,
    search_focus: bool,
    last_anchor: Option<usize>,
    pub selftest: Option<crate::selftest::Session>,
    pub selftesting: bool,
}
impl App {
    pub fn new(config: Config, config_file: PathBuf, notice: Option<String>) -> Self {
        let (tx, rx) = mpsc::channel();
        let mut app = Self {
            config,
            config_file,
            files: vec![],
            reference: None,
            monochrome: false,
            material_map: String::new(),
            strict_materials: false,
            busy: false,
            scanning: false,
            progress: 0.,
            state: "Ready — drop 3MF projects or folders into this window".into(),
            state_tone: Tone::Normal,
            query: String::new(),
            filter: Filter::All,
            sort: None,
            descending: false,
            active: None,
            last_outputs: vec![],
            log: vec![],
            tx,
            rx,
            generation: 0,
            reference_token: 0,
            pending_reference: None,
            reference_loading: false,
            dialog_open: false,
            confirm_monochrome: false,
            help: false,
            options: false,
            about: false,
            textures: HashMap::new(),
            icon: None,
            search_focus: false,
            last_anchor: None,
            selftest: None,
            selftesting: false,
        };
        if let Some(n) = notice {
            app.notice(n, Tone::Warning);
        }
        app
    }
    pub fn startup(
        &mut self,
        ctx: &egui::Context,
        paths: Vec<PathBuf>,
        reference: Option<PathBuf>,
    ) {
        self.configure_theme(ctx);
        if let Some(path) = reference.or_else(|| {
            if self.config.tpl.is_empty() {
                None
            } else {
                Some(PathBuf::from(&self.config.tpl))
            }
        }) {
            self.load_reference(ctx, path, false);
        }
        if paths.is_empty() {
            if Path::new(&self.config.src).is_dir() {
                self.scan(ctx);
            }
        } else {
            self.ingest(ctx, paths, true);
        }
    }
    pub fn notice(&mut self, text: impl Into<String>, tone: Tone) {
        let text = text.into();
        self.state = text.clone();
        self.state_tone = tone;
        self.log.push(LogLine { text, tone });
        if self.log.len() > 5000 {
            self.log.drain(..1000);
        }
    }
    pub fn configure_theme(&self, ctx: &egui::Context) {
        ctx.set_theme(match self.config.dark {
            Some(true) => egui::ThemePreference::Dark,
            Some(false) => egui::ThemePreference::Light,
            None => egui::ThemePreference::System,
        });
        ctx.all_styles_mut(|style| {
            use egui::{FontFamily, FontId, TextStyle};
            style
                .text_styles
                .insert(TextStyle::Body, FontId::new(15., FontFamily::Proportional));
            style.text_styles.insert(
                TextStyle::Button,
                FontId::new(14., FontFamily::Proportional),
            );
            style
                .text_styles
                .insert(TextStyle::Small, FontId::new(12., FontFamily::Proportional));
            style.text_styles.insert(
                TextStyle::Monospace,
                FontId::new(12., FontFamily::Monospace),
            );
            style.spacing.item_spacing = Vec2::new(8., 6.);
            style.spacing.button_padding = Vec2::new(10., 6.);
            style.spacing.interact_size.y = 28.;
            let dark = style.visuals.dark_mode;
            style.visuals.panel_fill = if dark {
                Color32::from_rgb(12, 18, 31)
            } else {
                Color32::from_rgb(244, 245, 250)
            };
            style.visuals.window_fill = if dark {
                Color32::from_rgb(22, 30, 48)
            } else {
                Color32::WHITE
            };
            style.visuals.extreme_bg_color = if dark {
                Color32::from_rgb(15, 22, 38)
            } else {
                Color32::WHITE
            };
            style.visuals.faint_bg_color = if dark {
                Color32::from_rgb(22, 30, 48)
            } else {
                Color32::from_rgb(237, 240, 249)
            };
            style.visuals.selection.bg_fill = if dark {
                Color32::from_rgb(49, 57, 105)
            } else {
                Color32::from_rgb(216, 223, 255)
            };
            style.visuals.selection.stroke.color = if dark {
                Color32::from_rgb(238, 240, 255)
            } else {
                Color32::from_rgb(34, 44, 90)
            };
            style.visuals.widgets.inactive.weak_bg_fill = if dark {
                Color32::from_rgb(35, 45, 66)
            } else {
                Color32::from_rgb(232, 235, 245)
            };
            style.visuals.widgets.hovered.weak_bg_fill = if dark {
                Color32::from_rgb(52, 65, 94)
            } else {
                Color32::from_rgb(215, 221, 241)
            };
        });
    }

    pub fn scan(&mut self, ctx: &egui::Context) {
        if self.busy {
            return;
        }
        self.generation += 1;
        self.files.clear();
        self.textures.clear();
        self.active = None;
        self.last_anchor = None;
        self.scanning = true;
        self.notice("Scanning source folder…", Tone::Normal);
        worker::scan(
            self.tx.clone(),
            ctx.clone(),
            self.generation,
            vec![PathBuf::from(self.config.src.trim())],
            self.config.recursive,
        );
    }
    pub fn ingest(&mut self, ctx: &egui::Context, paths: Vec<PathBuf>, recursive: bool) {
        if self.busy {
            return;
        }
        self.scanning = true;
        self.notice("Reading projects…", Tone::Normal);
        worker::scan(
            self.tx.clone(),
            ctx.clone(),
            self.generation,
            paths,
            recursive,
        );
    }
    pub fn load_reference(&mut self, ctx: &egui::Context, path: PathBuf, confirm: bool) {
        if self.busy {
            return;
        }
        self.reference_token += 1;
        self.reference_loading = true;
        worker::reference(
            self.tx.clone(),
            ctx.clone(),
            self.reference_token,
            path,
            confirm,
        );
    }
    fn accept_reference(&mut self, reference: Reference) {
        self.config.tpl = reference.path.to_string_lossy().into_owned();
        self.notice(format!("Reference: {}", reference.name), Tone::Normal);
        self.reference = Some(reference);
        self.refresh_outputs();
    }
    fn refresh_outputs(&mut self) {
        for e in &mut self.files {
            if e.info.kind.convertible() {
                e.status = if state::output_path(&e.path, &self.config, self.reference.as_ref())
                    .exists()
                {
                    Status::Already
                } else {
                    Status::Ready
                };
                e.message.clear();
                e.output = None;
            }
        }
    }
    fn pick(&mut self, ctx: &egui::Context, kind: Dialog) {
        if self.dialog_open || self.busy {
            return;
        }
        self.dialog_open = true;
        let folder = if matches!(kind, Dialog::Output) && !self.config.out.is_empty() {
            PathBuf::from(&self.config.out)
        } else {
            PathBuf::from(&self.config.src)
        };
        worker::dialog(self.tx.clone(), ctx.clone(), kind, folder);
    }
    pub fn request_conversion(&mut self, ctx: &egui::Context) {
        if self.busy {
            return;
        }
        if self.reference.is_none() {
            self.notice(
                "Choose a valid trusted printer reference first",
                Tone::Error,
            );
            return;
        }
        if !self
            .files
            .iter()
            .any(|e| e.checked && e.info.kind.convertible())
        {
            self.notice("Tick at least one project to convert", Tone::Warning);
            return;
        }
        if self.monochrome {
            self.confirm_monochrome = true;
        } else {
            self.begin_conversion(ctx);
        }
    }
    pub fn begin_conversion(&mut self, ctx: &egui::Context) {
        if self.busy {
            return;
        }
        let Some(reference) = &self.reference else {
            return;
        };
        let materials = match converter_core::settings::parse_material_map(&self.material_map) {
            Ok(materials) => materials,
            Err(e) => {
                self.notice(format!("{e:#}"), Tone::Error);
                return;
            }
        };
        if self.monochrome && !materials.is_empty() {
            self.notice(
                "Clear material mappings before monochrome conversion",
                Tone::Error,
            );
            return;
        }
        match state::plan(&self.files, &self.config, reference) {
            Ok(jobs) => {
                let path = reference.path.clone();
                self.generation += 1;
                self.scanning = false;
                self.busy = true;
                self.progress = 0.;
                self.last_outputs.clear();
                self.config.log_open = true;
                self.notice(
                    format!("Converting {} project(s)…", jobs.len()),
                    Tone::Normal,
                );
                worker::batch_with_materials(
                    self.tx.clone(),
                    ctx.clone(),
                    jobs,
                    path,
                    self.monochrome,
                    self.config.report,
                    materials,
                    self.strict_materials,
                );
            }
            Err(e) => self.notice(format!("{e:#}"), Tone::Error),
        }
    }
    pub fn poll(&mut self, ctx: &egui::Context) {
        for _ in 0..200 {
            let Ok(event) = self.rx.try_recv() else { break };
            match event {
                Event::Inspected(generation, path, info) if generation == self.generation => {
                    if !self.files.iter().any(|e| e.path == path) {
                        self.files.push(Entry::new(
                            path,
                            info,
                            &self.config,
                            self.reference.as_ref(),
                        ));
                    }
                }
                Event::Scanned(generation, result) if generation == self.generation => {
                    self.scanning = false;
                    match result {
                        Ok(_) => self.notice(
                            format!("{} project(s) in the list", self.files.len()),
                            Tone::Normal,
                        ),
                        Err(e) => self.notice(e, Tone::Error),
                    }
                }
                Event::Reference(token, result, confirm) if token == self.reference_token => {
                    self.reference_loading = false;
                    match result {
                        Ok(reference) => {
                            if confirm {
                                self.pending_reference = Some(reference);
                            } else {
                                self.accept_reference(reference);
                            }
                        }
                        Err(e) => {
                            if !confirm {
                                self.reference = None;
                            }
                            self.notice(format!("Reference: {e}"), Tone::Error);
                        }
                    }
                }
                Event::Dialog(kind, paths) => {
                    self.dialog_open = false;
                    if let Some(first) = paths.first() {
                        match kind {
                            Dialog::Files => self.ingest(ctx, paths, true),
                            Dialog::Source => {
                                self.config.src = first.to_string_lossy().into_owned();
                                self.scan(ctx);
                            }
                            Dialog::Output => {
                                self.config.out = first.to_string_lossy().into_owned();
                                self.config.mode = "folder".into();
                                self.refresh_outputs();
                            }
                            Dialog::Reference => self.load_reference(ctx, first.clone(), true),
                        }
                    }
                }
                Event::Status(path) => {
                    if let Some(e) = self.files.iter_mut().find(|e| e.path == path) {
                        e.status = Status::Running;
                        e.message.clear();
                    }
                    self.notice(
                        format!(
                            "Converting {}",
                            path.file_name().unwrap_or_default().to_string_lossy()
                        ),
                        Tone::Normal,
                    );
                }
                Event::Progress(progress, message) => {
                    self.progress = progress;
                    if !message.is_empty() {
                        self.state = message;
                    }
                }
                Event::Converted(path, output, result) => {
                    let (status, message, tone) = match result {
                        Ok(warnings) => {
                            self.notice(format!("Saved: {}", output.display()), Tone::Ok);
                            for w in &warnings {
                                self.notice(format!("WARNING: {w}"), Tone::Warning);
                            }
                            (
                                if warnings.is_empty() {
                                    Status::Done
                                } else {
                                    Status::Warnings
                                },
                                warnings.join("\n"),
                                Tone::Ok,
                            )
                        }
                        Err(error) => {
                            self.notice(format!("FAILED: {error}"), Tone::Error);
                            (Status::Failed, error, Tone::Error)
                        }
                    };
                    if let Some(e) = self.files.iter_mut().find(|e| e.path == path) {
                        e.checked = if status.done() { false } else { e.checked };
                        e.output = if status.done() { Some(output) } else { None };
                        e.status = status;
                        e.message = message;
                    }
                    self.state_tone = tone;
                }
                Event::Complete {
                    ok,
                    failed,
                    folders,
                    seconds,
                } => {
                    self.busy = false;
                    self.progress = 1.;
                    self.last_outputs = folders;
                    self.notice(format!("Finished in {seconds:.1} s: {ok} converted, {failed} failed. Open results with File > Open Project in OrcaSlicer."),if failed==0{Tone::Ok}else{Tone::Warning});
                    if ok > 0 && self.config.open_folder && !self.selftesting {
                        self.open_output(ctx);
                    }
                }
                Event::Notice(text) => self.notice(text, Tone::Warning),
                _ => {}
            }
        }
    }
    pub fn rows(&self) -> Vec<usize> {
        state::ordered(
            &self.files,
            &self.query,
            self.filter,
            self.sort,
            self.descending,
        )
    }
    pub fn check_visible(&mut self, value: bool) {
        if self.busy {
            return;
        }
        for i in self.rows() {
            self.files[i].checked = value && state::eligible(&self.files[i], self.config.skipdone);
        }
    }
    fn invert(&mut self) {
        if self.busy {
            return;
        }
        for i in self.rows() {
            self.files[i].checked =
                !self.files[i].checked && state::eligible(&self.files[i], self.config.skipdone);
        }
    }
    fn selected_checks(&mut self, value: Option<bool>) {
        if self.busy {
            return;
        }
        for e in &mut self.files {
            if e.selected && e.info.kind.convertible() {
                e.checked = value.unwrap_or(!e.checked);
            }
        }
    }
    fn remove_selected(&mut self) {
        if self.busy {
            return;
        }
        self.files.retain(|e| !e.selected);
        if self
            .active
            .as_ref()
            .is_some_and(|p| !self.files.iter().any(|e| &e.path == p))
        {
            self.active = None;
        }
        self.textures
            .retain(|p, _| self.files.iter().any(|e| &e.path == p));
        self.last_anchor = None;
    }
    fn select(&mut self, index: usize, modifiers: egui::Modifiers) {
        let rows = self.rows();
        let range = if modifiers.shift {
            self.last_anchor.and_then(|anchor| {
                Some((
                    rows.iter().position(|&i| i == anchor)?,
                    rows.iter().position(|&i| i == index)?,
                ))
            })
        } else {
            None
        };
        if let Some((a, b)) = range {
            if !modifiers.command && !modifiers.ctrl {
                for entry in &mut self.files {
                    entry.selected = false;
                }
            }
            for &i in &rows[a.min(b)..=a.max(b)] {
                self.files[i].selected = true;
            }
        } else {
            if modifiers.command || modifiers.ctrl {
                self.files[index].selected = !self.files[index].selected;
            } else {
                for entry in &mut self.files {
                    entry.selected = false;
                }
                self.files[index].selected = true;
            }
            self.last_anchor = Some(index);
        }
        self.active = Some(self.files[index].path.clone());
    }
    fn open_output(&self, ctx: &egui::Context) {
        if let Some(p) = self.last_outputs.first() {
            worker::open_folder(self.tx.clone(), ctx.clone(), p.clone(), false);
        }
    }
    fn show_selected(&mut self, ctx: &egui::Context, output: bool) {
        if let Some(e) = self.files.iter().find(|e| e.selected) {
            let p = if output {
                e.output.clone().unwrap_or_else(|| {
                    state::output_path(&e.path, &self.config, self.reference.as_ref())
                })
            } else {
                e.path.clone()
            };
            if p.exists() {
                worker::open_folder(self.tx.clone(), ctx.clone(), p, true);
            } else {
                self.notice("That project has not been converted yet", Tone::Warning);
            }
        }
    }
    fn texture(&mut self, ctx: &egui::Context, path: &Path) -> Option<TextureHandle> {
        if let Some(texture) = self.textures.get(path) {
            return Some(texture.clone());
        }
        let preview = self
            .files
            .iter()
            .find(|e| e.path == path)?
            .info
            .preview
            .as_ref()?;
        let image = egui::ColorImage::from_rgba_unmultiplied(
            [preview.width, preview.height],
            &preview.rgba,
        );
        let texture = ctx.load_texture(path.to_string_lossy(), image, egui::TextureOptions::LINEAR);
        if self.textures.len() >= 64 {
            self.textures.clear();
        }
        self.textures.insert(path.to_path_buf(), texture.clone());
        Some(texture)
    }
    fn tone(ctx: &egui::Context, tone: Tone) -> Color32 {
        let dark = ctx.style().visuals.dark_mode;
        match tone {
            Tone::Normal => ctx.style().visuals.text_color(),
            Tone::Ok => {
                if dark {
                    Color32::from_rgb(80, 210, 145)
                } else {
                    Color32::from_rgb(20, 125, 80)
                }
            }
            Tone::Warning => {
                if dark {
                    Color32::from_rgb(255, 190, 80)
                } else {
                    Color32::from_rgb(150, 95, 10)
                }
            }
            Tone::Error => {
                if dark {
                    Color32::from_rgb(255, 130, 130)
                } else {
                    Color32::from_rgb(180, 40, 60)
                }
            }
        }
    }
    fn shortcuts(&mut self, ctx: &egui::Context) {
        if self.pending_reference.is_some() || self.confirm_monochrome {
            return;
        }
        let editable = ctx.memory(|m| {
            m.focused().is_some_and(|id| {
                ["project_search", "source_folder", "output_folder"]
                    .iter()
                    .any(|name| id == egui::Id::new(name))
            })
        });
        let key = |key| ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, key));
        if key(egui::Key::O) {
            self.pick(ctx, Dialog::Files);
        }
        if key(egui::Key::F) {
            self.search_focus = true;
        }
        if key(egui::Key::Enter) {
            self.request_conversion(ctx);
        }
        if !editable {
            if key(egui::Key::A) {
                self.check_visible(true);
            }
            if key(egui::Key::L) {
                self.config.log_open = !self.config.log_open;
            }
            if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Space)) {
                self.selected_checks(None);
            }
            if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Delete)) {
                self.remove_selected();
            }
        }
        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::F5)) {
            self.scan(ctx);
        }
    }
    pub fn draw(&mut self, ctx: &egui::Context) {
        self.shortcuts(ctx);
        if self.icon.is_none() {
            if let Ok(p) = crate::inspect::decode_preview(crate::ICON) {
                self.icon = Some(ctx.load_texture(
                    "universal-brand",
                    egui::ColorImage::from_rgba_unmultiplied([p.width, p.height], &p.rgba),
                    egui::TextureOptions::LINEAR,
                ));
            }
        }
        let dark = ctx.style().visuals.dark_mode;
        let card = if dark {
            Color32::from_rgb(22, 30, 48)
        } else {
            Color32::WHITE
        };
        let accent = if dark {
            Color32::from_rgb(133, 143, 255)
        } else {
            Color32::from_rgb(79, 70, 229)
        };
        egui::TopBottomPanel::top("header")
            .frame(
                egui::Frame::new()
                    .fill(if dark {
                        Color32::from_rgb(15, 22, 38)
                    } else {
                        Color32::from_rgb(242, 244, 252)
                    })
                    .inner_margin(16.),
            )
            .show(ctx, |ui| {
                egui::MenuBar::new().ui(ui, |ui| {
                    ui.menu_button("File", |ui| {
                        if ui
                            .add_enabled(!self.busy, egui::Button::new("Add files…    Ctrl+O"))
                            .clicked()
                        {
                            self.pick(ctx, Dialog::Files);
                            ui.close();
                        }
                        if ui
                            .add_enabled(!self.busy, egui::Button::new("Browse source folder…"))
                            .clicked()
                        {
                            self.pick(ctx, Dialog::Source);
                            ui.close();
                        }
                        if ui
                            .add_enabled(!self.busy, egui::Button::new("Rescan    F5"))
                            .clicked()
                        {
                            self.scan(ctx);
                            ui.close();
                        }
                        ui.separator();
                        if ui
                            .add_enabled(!self.busy, egui::Button::new("Quit"))
                            .clicked()
                        {
                            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                            ui.close();
                        }
                    });
                    ui.menu_button("View", |ui| {
                        ui.checkbox(&mut self.config.log_open, "Show log");
                        if ui
                            .selectable_label(self.config.dark.is_none(), "Follow system theme")
                            .clicked()
                        {
                            self.config.dark = None;
                            self.configure_theme(ctx);
                            ui.close();
                        }
                        if ui
                            .button(if dark { "Light theme" } else { "Dark theme" })
                            .clicked()
                        {
                            self.config.dark = Some(!dark);
                            self.configure_theme(ctx);
                            ui.close();
                        }
                    });
                    ui.menu_button("Help", |ui| {
                        if ui.button("How to use").clicked() {
                            self.help = true;
                            ui.close();
                        }
                        if ui.button("About").clicked() {
                            self.about = true;
                            ui.close();
                        }
                    });
                });
                ui.add_space(10.);
                ui.horizontal(|ui| {
                    if let Some(icon) = &self.icon {
                        ui.add(egui::Image::new(icon).fit_to_exact_size(Vec2::splat(58.)));
                    }
                    ui.add_space(8.);
                    ui.vertical(|ui| {
                        ui.label(RichText::new(APP).size(25.).strong());
                        ui.label(
                            RichText::new("Bring your own printer. Preserve the project.")
                                .color(accent)
                                .size(14.),
                        );
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .button(if dark { "Light theme" } else { "Dark theme" })
                            .clicked()
                        {
                            self.config.dark = Some(!dark);
                            self.configure_theme(ctx);
                        }
                        if ui.button("Help").clicked() {
                            self.help = true;
                        }
                        if ui.button("Options").clicked() {
                            self.options = true;
                        }
                    });
                });
            });
        egui::TopBottomPanel::bottom("footer")
            .frame(
                egui::Frame::new()
                    .fill(ctx.style().visuals.panel_fill)
                    .inner_margin(14.),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    let checked = self.files.iter().filter(|e| e.checked).count();
                    let text = if self.busy {
                        "Converting…".into()
                    } else if checked > 0 {
                        format!(
                            "Convert {checked} file{}",
                            if checked == 1 { "" } else { "s" }
                        )
                    } else {
                        "Convert".into()
                    };
                    if ui
                        .add_enabled(
                            !self.busy && !self.reference_loading,
                            egui::Button::new(RichText::new(text).strong())
                                .fill(if dark {
                                    Color32::from_rgb(75, 78, 180)
                                } else {
                                    Color32::from_rgb(218, 221, 255)
                                })
                                .min_size(Vec2::new(150., 38.)),
                        )
                        .clicked()
                    {
                        self.request_conversion(ctx);
                    }
                    if ui.button("Log").clicked() {
                        self.config.log_open = !self.config.log_open;
                    }
                    if !self.last_outputs.is_empty() && ui.button("Open output folder").clicked() {
                        self.open_output(ctx);
                    }
                    if self.busy || self.progress > 0. {
                        ui.add(
                            egui::ProgressBar::new(self.progress)
                                .desired_width(160.)
                                .show_percentage(),
                        );
                    }
                });
                ui.label(
                    RichText::new(&self.state)
                        .color(Self::tone(ctx, self.state_tone))
                        .small(),
                );
            });
        let side = egui::SidePanel::right("details")
            .resizable(true)
            .default_width(self.config.side_width)
            .width_range(300.0..=600.0)
            .show(ctx, |ui| {
                egui::TopBottomPanel::bottom("output_options")
                    .frame(egui::Frame::new())
                    .resizable(false)
                    .exact_height((ui.available_height() * 0.60).clamp(220., 420.))
                    .show_inside(ui, |ui| {
                        egui::ScrollArea::vertical()
                            .id_salt("output_scroll")
                            .max_height(ui.available_height())
                            .auto_shrink([false, true])
                            .show(ui, |ui| {
                                egui::Frame::new()
                                    .fill(card)
                                    .inner_margin(14.)
                                    .corner_radius(10)
                                    .show(ui, |ui| self.output_controls(ui, ctx));
                            });
                    });
                let preview_height = ui.available_height();
                egui::ScrollArea::vertical()
                    .id_salt("preview_scroll")
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        egui::Frame::new()
                            .fill(card)
                            .inner_margin(14.)
                            .corner_radius(10)
                            .show(ui, |ui| self.preview(ui, ctx, preview_height));
                    });
            });
        self.config.side_width = side.response.rect.width();
        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(ctx.style().visuals.panel_fill)
                    .inner_margin(14.),
            )
            .show(ctx, |ui| {
                if self.config.log_open {
                    egui::TopBottomPanel::bottom("log")
                        .resizable(true)
                        .default_height(165.)
                        .min_height(90.)
                        .show_inside(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.strong("CONVERSION LOG");
                                if ui.small_button("Clear").clicked() {
                                    self.log.clear();
                                }
                                if ui.small_button("Copy").clicked() {
                                    ctx.copy_text(
                                        self.log
                                            .iter()
                                            .map(|l| l.text.as_str())
                                            .collect::<Vec<_>>()
                                            .join("\n"),
                                    );
                                }
                            });
                            egui::ScrollArea::vertical()
                                .stick_to_bottom(true)
                                .show(ui, |ui| {
                                    for line in &self.log {
                                        ui.label(
                                            RichText::new(&line.text)
                                                .monospace()
                                                .small()
                                                .color(Self::tone(ctx, line.tone)),
                                        );
                                    }
                                });
                        });
                }
                ui.add_enabled_ui(!self.busy, |ui| {
                    ui.horizontal(|ui| {
                        ui.label("Folder");
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui
                                .checkbox(&mut self.config.recursive, "Subfolders")
                                .on_hover_text(
                                    "Scan up to three subfolder levels; newest 400 projects",
                                )
                                .changed()
                            {
                                self.scan(ctx);
                            }
                            if ui.button("Rescan").clicked() {
                                self.scan(ctx);
                            }
                            if ui.button("Browse").clicked() {
                                self.pick(ctx, Dialog::Source);
                            }
                            let width = (ui.available_width() - 8.).max(60.);
                            let response = ui.add(
                                egui::TextEdit::singleline(&mut self.config.src)
                                    .id(egui::Id::new("source_folder"))
                                    .desired_width(width),
                            );
                            if response.lost_focus()
                                && ui.input(|i| i.key_pressed(egui::Key::Enter))
                            {
                                self.scan(ctx);
                            }
                        });
                    });
                    ui.add_space(8.);
                    ui.horizontal_wrapped(|ui| {
                        if ui.button("+ Add files").clicked() {
                            self.pick(ctx, Dialog::Files);
                        }
                        if ui.button("Check all").clicked() {
                            self.check_visible(true);
                        }
                        if ui.button("None").clicked() {
                            self.check_visible(false);
                        }
                        if ui.button("Invert").clicked() {
                            self.invert();
                        }
                        let response = ui.add(
                            egui::TextEdit::singleline(&mut self.query)
                                .hint_text("Search files or printers…")
                                .desired_width(175.)
                                .id(egui::Id::new("project_search")),
                        );
                        if self.search_focus {
                            response.request_focus();
                            self.search_focus = false;
                        }
                        egui::ComboBox::from_id_salt("filter")
                            .selected_text(self.filter.label())
                            .width(135.)
                            .show_ui(ui, |ui| {
                                for filter in Filter::ALL {
                                    ui.selectable_value(&mut self.filter, filter, filter.label());
                                }
                            });
                    });
                });
                ui.add_space(10.);
                let rows = self.rows();
                let checked = self.files.iter().filter(|e| e.checked).count();
                let hidden = self
                    .files
                    .iter()
                    .filter(|e| e.checked && !state::visible(e, &self.query, self.filter))
                    .count();
                let ready = self
                    .files
                    .iter()
                    .filter(|e| e.status == Status::Ready)
                    .count();
                ui.label(
                    RichText::new(format!(
                        "{checked} ticked  ·  {} of {} shown  ·  {ready} ready{}",
                        rows.len(),
                        self.files.len(),
                        if hidden > 0 {
                            format!("  ·  {hidden} ticked file(s) hidden by the filter")
                        } else {
                            String::new()
                        }
                    ))
                    .small()
                    .weak(),
                );
                ui.add_space(6.);
                if rows.is_empty() {
                    ui.centered_and_justified(|ui| {
                        ui.label(
                            RichText::new(if self.scanning {
                                "Reading projects…"
                            } else if self.files.is_empty() {
                                "Drop .3mf files or folders here\nor use + Add files / Browse"
                            } else {
                                "Nothing matches the search or filter"
                            })
                            .size(18.)
                            .weak(),
                        );
                    });
                } else {
                    self.table(ui, ctx, &rows);
                }
            });
        self.dialogs(ctx);
        let dropped = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .filter_map(|f| f.path.clone())
                .collect::<Vec<_>>()
        });
        if !dropped.is_empty() {
            self.ingest(ctx, dropped, true);
        }
        if ctx.input(|i| !i.raw.hovered_files.is_empty()) && !self.busy {
            egui::Area::new(egui::Id::new("drop_overlay"))
                .order(egui::Order::Foreground)
                .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
                .show(ctx, |ui| {
                    egui::Frame::popup(ui.style())
                        .inner_margin(24.)
                        .show(ui, |ui| {
                            ui.heading("Drop to add 3MF projects");
                        });
                });
        }
    }
    fn preview(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, height: f32) {
        ui.spacing_mut().item_spacing.y = 4.;
        ui.spacing_mut().interact_size.y = 18.;
        ui.label(RichText::new("PROJECT PREVIEW").small().strong());
        ui.add_space(10.);
        let entry = self
            .active
            .as_ref()
            .and_then(|p| self.files.iter().find(|e| &e.path == p))
            .cloned();
        if let Some(entry) = entry {
            if let Some(texture) = self.texture(ctx, &entry.path) {
                ui.add(
                    egui::Image::new(&texture)
                        .max_size(Vec2::new(
                            ui.available_width(),
                            (height - 190.).clamp(70., 180.),
                        ))
                        .maintain_aspect_ratio(true),
                );
            } else {
                ui.allocate_ui(
                    Vec2::new(ui.available_width(), (height - 190.).clamp(70., 180.)),
                    |ui| {
                        ui.centered_and_justified(|ui| {
                            ui.weak("No preview inside this project");
                        });
                    },
                );
            }
            ui.add_space(10.);
            ui.label(
                RichText::new(entry.path.file_name().unwrap_or_default().to_string_lossy())
                    .strong()
                    .size(16.),
            );
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    RichText::new(entry.info.kind.label())
                        .small()
                        .background_color(ui.visuals().faint_bg_color),
                );
                if !entry.info.layer.is_empty() {
                    ui.small(format!("{} mm", entry.info.layer));
                }
                if entry.info.filaments > 0 {
                    ui.small(format!(
                        "{} filament(s) · {}",
                        entry.info.filaments, entry.info.materials
                    ));
                }
            });
            if !entry.info.colours.is_empty() {
                ui.horizontal_wrapped(|ui| {
                    for colour in &entry.info.colours {
                        let c = Color32::from_hex(colour).unwrap_or(Color32::GRAY);
                        let (rect, response) =
                            ui.allocate_exact_size(Vec2::splat(17.), egui::Sense::hover());
                        ui.painter().circle_filled(rect.center(), 6., c);
                        ui.painter().circle_stroke(
                            rect.center(),
                            6.,
                            egui::Stroke::new(1.0f32, ui.visuals().text_color()),
                        );
                        response.on_hover_text(colour);
                    }
                });
            }
            ui.add_space(5.);
            if entry.info.kind.convertible() {
                ui.small(format!(
                    "{} to {}",
                    if entry.info.printer.is_empty() {
                        "Unknown printer"
                    } else {
                        &entry.info.printer
                    },
                    self.reference
                        .as_ref()
                        .map(|r| r.model.as_str())
                        .unwrap_or("Choose reference")
                ));
            } else {
                ui.colored_label(Self::tone(ctx, Tone::Warning), entry.info.kind.status());
            }
            if !entry.info.app.is_empty() {
                ui.small(format!("Created with {}", entry.info.app));
            }
            if !entry.info.note.is_empty() {
                ui.colored_label(Self::tone(ctx, Tone::Warning), &entry.info.note);
            }
            if !entry.message.is_empty() {
                let label = if entry.status == Status::Failed {
                    "Conversion error"
                } else {
                    "Warnings and details"
                };
                egui::CollapsingHeader::new(RichText::new(label).color(Self::tone(
                    ctx,
                    if entry.status == Status::Failed {
                        Tone::Error
                    } else {
                        Tone::Warning
                    },
                )))
                .id_salt("file_messages")
                .default_open(entry.status == Status::Failed)
                .show(ui, |ui| {
                    egui::ScrollArea::vertical()
                        .max_height(120.)
                        .show(ui, |ui| {
                            ui.label(&entry.message);
                        });
                });
            }
            if entry.info.kind.convertible() {
                let path = entry.output.clone().unwrap_or_else(|| {
                    state::output_path(&entry.path, &self.config, self.reference.as_ref())
                });
                ui.add_space(5.);
                ui.add(
                    egui::Label::new(
                        RichText::new(format!("Output: {}", path.display()))
                            .small()
                            .weak(),
                    )
                    .truncate(),
                )
                .on_hover_text(path.display().to_string());
            }
        } else {
            ui.allocate_ui(Vec2::new(ui.available_width(), 210.), |ui| {
                ui.centered_and_justified(|ui| {
                    ui.weak("Select a project to see its preview");
                });
            });
        }
    }
    fn output_controls(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        ui.spacing_mut().item_spacing.y = 4.;
        ui.spacing_mut().interact_size.y = 22.;
        ui.spacing_mut().button_padding.y = 4.;
        ui.horizontal(|ui| {
            ui.label(RichText::new("TARGET PRINTER REFERENCE").small().strong());
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui
                    .add_enabled(!self.busy && !self.dialog_open, egui::Button::new("Browse"))
                    .clicked()
                {
                    self.pick(ctx, Dialog::Reference);
                }
            });
        });
        if self.reference_loading {
            ui.weak("Reading reference…");
        } else if let Some(reference) = &self.reference {
            ui.add(egui::Label::new(RichText::new(&reference.name).small()).truncate())
                .on_hover_text(reference.path.display().to_string());
            ui.label(
                RichText::new(format!(
                    "{} × {} mm · {} mm nozzle · {} filament(s)",
                    reference.width, reference.depth, reference.nozzle, reference.filaments
                ))
                .small()
                .weak(),
            );
        } else {
            ui.colored_label(
                Self::tone(ctx, Tone::Warning),
                "Choose a valid trusted printer reference",
            );
        }
        ui.add_space(6.);
        ui.label(RichText::new("OUTPUT").small().strong());
        ui.add_enabled_ui(!self.busy,|ui|{
            let mut changed=ui.radio_value(&mut self.config.mode,"same".into(),"Next to each source (printer suffix)").changed();
            changed |= ui.radio_value(&mut self.config.mode,"folder".into(),"Use an output folder").changed();
            ui.add_enabled_ui(self.config.mode=="folder",|ui|{
                ui.horizontal(|ui|{
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center),|ui|{
                    if ui.button("Browse").clicked(){self.pick(ctx,Dialog::Output);}
                    let width=(ui.available_width()-8.).max(60.);
                    changed |= ui.add(egui::TextEdit::singleline(&mut self.config.out).id(egui::Id::new("output_folder")).hint_text("Output folder").desired_width(width)).changed();
                });
                });
            });
            if changed{self.refresh_outputs();}
            ui.add_space(4.);
            ui.checkbox(&mut self.config.report,"Write a .report.txt");
            ui.checkbox(&mut self.strict_materials,"Require matching materials")
                .on_hover_text("Off by default: missing materials use the first reference filament. Review before printing.");
            ui.label("Material substitutions (optional)");
            ui.text_edit_singleline(&mut self.material_map).on_hover_text("Explicit FROM=TO mappings, comma separated, e.g. PLA-CF=PLA. Uses target reference calibration.");
            ui.checkbox(&mut self.monochrome,"Force monochrome (discard colours)")
                .on_hover_text("Requires a one-filament reference and confirmation before conversion. Layer-change projects are rejected.");
            ui.add_space(4.);
            ui.label(RichText::new("Original files are never overwritten.").small().weak());
            if ui.small_button("More options…").clicked(){self.options=true;}
        });
    }
    fn table(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, rows: &[usize]) {
        use egui_extras::{Column, TableBuilder};
        enum Action {
            Select(usize, egui::Modifiers),
            Check(bool),
            SelectedCheck(bool),
            Remove,
            Source,
            Output,
            Copy,
            Sort(Sort),
            Double(usize),
        }
        let mut actions = vec![];
        let busy = self.busy;
        let sort = self.sort;
        let descending = self.descending;
        let height = (ui.available_height() - 8.).max(100.);
        egui::ScrollArea::horizontal()
            .id_salt("table_x")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.set_width(ui.available_width().max(810.));
                TableBuilder::new(ui)
                    .striped(true)
                    .resizable(true)
                    .sense(egui::Sense::click())
                    .max_scroll_height(height)
                    .column(Column::exact(26.))
                    .column(Column::exact(44.))
                    .column(Column::remainder().at_least(150.))
                    .column(Column::initial(100.).at_least(60.))
                    .column(Column::initial(130.).at_least(70.))
                    .column(Column::initial(58.).at_least(45.))
                    .column(Column::exact(44.))
                    .column(Column::initial(128.).at_least(80.))
                    .header(28., |mut header| {
                        header.col(|ui| {
                            let candidates = rows
                                .iter()
                                .filter(|&&i| state::eligible(&self.files[i], self.config.skipdone))
                                .collect::<Vec<_>>();
                            let mut all = !candidates.is_empty()
                                && candidates.iter().all(|&&i| self.files[i].checked);
                            if ui
                                .add_enabled(!busy, egui::Checkbox::without_text(&mut all))
                                .on_hover_text("Toggle visible projects")
                                .changed()
                            {
                                actions.push(Action::Check(all));
                            }
                        });
                        header.col(|_| {});
                        for (column, title) in [
                            (Sort::Name, "File"),
                            (Sort::Kind, "From"),
                            (Sort::Printer, "Original printer"),
                            (Sort::Layer, "Layer"),
                            (Sort::Filaments, "Col."),
                            (Sort::Status, "Status"),
                        ] {
                            header.col(|ui| {
                                let text = format!(
                                    "{title}{}",
                                    if sort == Some(column) {
                                        if descending {
                                            " v"
                                        } else {
                                            " ^"
                                        }
                                    } else {
                                        ""
                                    }
                                );
                                if ui.button(RichText::new(text).small().strong()).clicked() {
                                    actions.push(Action::Sort(column));
                                }
                            });
                        }
                    })
                    .body(|body| {
                        body.rows(46., rows.len(), |mut row| {
                            let index = rows[row.index()];
                            let path = self.files[index].path.clone();
                            let texture = self.texture(ctx, &path);
                            let e = &mut self.files[index];
                            row.set_selected(e.selected);
                            row.col(|ui| {
                                ui.add_enabled(
                                    e.info.kind.convertible() && !busy,
                                    egui::Checkbox::without_text(&mut e.checked),
                                );
                            });
                            row.col(|ui| {
                                if let Some(t) = texture {
                                    ui.add(
                                        egui::Image::new(&t).fit_to_exact_size(Vec2::splat(32.)),
                                    );
                                } else {
                                    ui.weak("3MF");
                                }
                            });
                            row.col(|ui| {
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(
                                            path.file_name().unwrap_or_default().to_string_lossy(),
                                        )
                                        .strong(),
                                    )
                                    .truncate(),
                                )
                                .on_hover_text(path.display().to_string());
                            });
                            row.col(|ui| {
                                ui.add(egui::Label::new(e.info.kind.label()).truncate());
                            });
                            row.col(|ui| {
                                ui.add(egui::Label::new(&e.info.printer).truncate())
                                    .on_hover_text(&e.info.printer);
                            });
                            row.col(|ui| {
                                ui.small(if e.info.layer.is_empty() {
                                    "—".into()
                                } else {
                                    format!("{} mm", e.info.layer)
                                });
                            });
                            row.col(|ui| {
                                ui.label(if e.info.filaments == 0 {
                                    "—".into()
                                } else {
                                    e.info.filaments.to_string()
                                });
                            });
                            row.col(|ui| {
                                let tone = match e.status {
                                    Status::Done | Status::Already => Tone::Ok,
                                    Status::Warnings => Tone::Warning,
                                    Status::Failed => Tone::Error,
                                    _ => Tone::Normal,
                                };
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(e.status.label(&e.info))
                                            .color(Self::tone(ctx, tone)),
                                    )
                                    .truncate(),
                                )
                                .on_hover_text(&e.message);
                            });
                            let response = row.response();
                            let selected = e.selected;
                            if response.clicked() {
                                actions.push(Action::Select(index, ctx.input(|i| i.modifiers)));
                            }
                            if response.double_clicked() {
                                actions.push(Action::Select(index, egui::Modifiers::NONE));
                                actions.push(Action::Double(index));
                            }
                            if response.secondary_clicked() && !selected {
                                actions.push(Action::Select(index, egui::Modifiers::NONE));
                            }
                            response.context_menu(|ui| {
                                if ui
                                    .add_enabled(!busy, egui::Button::new("Tick selected"))
                                    .clicked()
                                {
                                    actions.push(Action::SelectedCheck(true));
                                    ui.close();
                                }
                                if ui
                                    .add_enabled(!busy, egui::Button::new("Untick selected"))
                                    .clicked()
                                {
                                    actions.push(Action::SelectedCheck(false));
                                    ui.close();
                                }
                                ui.separator();
                                if ui.button("Show source in folder").clicked() {
                                    actions.push(Action::Source);
                                    ui.close();
                                }
                                if ui.button("Show converted file in folder").clicked() {
                                    actions.push(Action::Output);
                                    ui.close();
                                }
                                if ui.button("Copy path(s)").clicked() {
                                    actions.push(Action::Copy);
                                    ui.close();
                                }
                                ui.separator();
                                if ui
                                    .add_enabled(!busy, egui::Button::new("Remove from list"))
                                    .clicked()
                                {
                                    actions.push(Action::Remove);
                                    ui.close();
                                }
                            });
                        });
                    });
            });
        for action in actions {
            match action {
                Action::Select(i, m) => self.select(i, m),
                Action::Check(v) => self.check_visible(v),
                Action::SelectedCheck(v) => self.selected_checks(Some(v)),
                Action::Remove => self.remove_selected(),
                Action::Source => self.show_selected(ctx, false),
                Action::Output => self.show_selected(ctx, true),
                Action::Copy => {
                    ctx.copy_text(
                        self.files
                            .iter()
                            .filter(|e| e.selected)
                            .map(|e| e.path.to_string_lossy())
                            .collect::<Vec<_>>()
                            .join("\n"),
                    );
                    self.notice("Path copied", Tone::Normal);
                }
                Action::Sort(s) => {
                    if self.sort == Some(s) {
                        if self.descending {
                            self.sort = None;
                            self.descending = false;
                        } else {
                            self.descending = true;
                        }
                    } else {
                        self.sort = Some(s);
                        self.descending = false;
                    }
                }
                Action::Double(i) => {
                    let e = &self.files[i];
                    let path = e.output.clone().unwrap_or_else(|| {
                        state::output_path(&e.path, &self.config, self.reference.as_ref())
                    });
                    worker::open_folder(
                        self.tx.clone(),
                        ctx.clone(),
                        if path.exists() { path } else { e.path.clone() },
                        true,
                    );
                }
            }
        }
    }
    fn dialogs(&mut self, ctx: &egui::Context) {
        egui::Window::new("How to use")
            .open(&mut self.help)
            .default_width(560.)
            .show(ctx, |ui| {
                egui::ScrollArea::vertical()
                    .max_height(530.)
                    .show(ui, |ui| {
                        ui.label(HELP);
                    });
            });
        egui::Window::new("About 3MF Universal Converter")
            .open(&mut self.about)
            .resizable(false)
            .show(ctx, |ui| {
                ui.heading(APP);
                ui.label("Native desktop edition · MIT license");
                ui.label("Reference-based 3MF conversion, powered by the Rust engine.");
                ui.hyperlink_to(
                    "Project repository",
                    "https://github.com/painlessjeff2016/3MF-Universal-Converter",
                );
            });
        egui::Window::new("More options")
            .open(&mut self.options)
            .resizable(false)
            .show(ctx, |ui| {
                ui.add_enabled_ui(!self.busy, |ui| {
                    ui.checkbox(
                        &mut self.config.open_folder,
                        "Open the output folder when done",
                    );
                    ui.checkbox(
                        &mut self.config.skipdone,
                        "Check all skips projects with an existing converted copy",
                    );
                });
                ui.separator();
                ui.small("Rust preferences are saved separately from the Python application.");
            });
        if let Some(reference) = self.pending_reference.clone() {
            let response=egui::Modal::new(egui::Id::new("trust_reference")).show(ctx,|ui|{
                ui.set_max_width(440.);
                ui.heading("Use this trusted reference?");
                ui.label(reference.details());ui.add_space(8.);
                ui.label("Its printer macros and local post-processing integrations will be retained. Choose a reference you trust.");
                ui.add_space(10.);
                ui.horizontal(|ui|{
                    if ui.button("Use this reference").clicked(){self.pending_reference=None;self.accept_reference(reference);}
                    if ui.button("Cancel").clicked(){self.pending_reference=None;}
                });
            });
            if response.should_close() {
                self.pending_reference = None;
            }
        }
        if self.confirm_monochrome {
            let response=egui::Modal::new(egui::Id::new("confirm_monochrome")).show(ctx,|ui|{
                ui.set_max_width(420.);ui.heading("Discard original colour assignments?");
                ui.label("All selected projects will use the trusted reference's single filament. Layer-change projects cannot be converted to monochrome.");ui.add_space(10.);
                ui.horizontal(|ui|{
                    if ui.button("Convert to monochrome").clicked(){self.confirm_monochrome=false;self.begin_conversion(ctx);}
                    if ui.button("Cancel").clicked(){self.confirm_monochrome=false;}
                });
            });
            if response.should_close() {
                self.confirm_monochrome = false;
            }
        }
    }
}
impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.poll(ctx);
        self.draw(ctx);
        if let Some(mut session) = self.selftest.take() {
            session.tick(self, ctx);
            self.selftest = Some(session);
        }
        if ctx.input(|i| i.viewport().close_requested()) && self.busy && !self.selftesting {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.state = "Conversion is in progress. Close the window after it finishes.".into();
        }
        ctx.input(|i| {
            let viewport = i.viewport();
            if let Some(maximized) = viewport.maximized {
                self.config.maximized = maximized;
            }
            if !self.config.maximized && viewport.minimized != Some(true) {
                if let Some(rect) = viewport.inner_rect {
                    self.config.size = [rect.width(), rect.height()];
                }
                if let Some(rect) = viewport.outer_rect {
                    self.config.position = Some([rect.min.x, rect.min.y]);
                }
            }
        });
        if self.busy
            || self.scanning
            || self.reference_loading
            || self.dialog_open
            || self.selftesting
        {
            ctx.request_repaint_after(Duration::from_millis(40));
        }
    }
    #[cfg(not(windows))]
    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.save_preferences();
    }
    #[cfg(windows)]
    fn on_exit(&mut self) {
        self.save_preferences();
    }
}
impl App {
    fn save_preferences(&mut self) {
        self.config.normalize();
        if let Err(e) = self.config.save(&self.config_file) {
            eprintln!("Could not save preferences: {e:#}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::inspect::{Inspection, Kind};
    fn entry(path: &str) -> Entry {
        Entry::new(
            PathBuf::from(path),
            Inspection {
                kind: Kind::Orca,
                ..Inspection::default()
            },
            &Config::default(),
            None,
        )
    }
    fn frame(app: &mut App, ctx: &egui::Context, events: Vec<egui::Event>, width: f32) {
        let _ = ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    Vec2::new(width, 700.),
                )),
                events,
                ..Default::default()
            },
            |ctx| {
                app.poll(ctx);
                app.draw(ctx);
            },
        );
    }
    #[test]
    fn visible_bulk_actions_preserve_hidden_checks() {
        let mut app = App::new(Config::default(), PathBuf::new(), None);
        app.files = vec![entry("one.3mf"), entry("two.3mf")];
        app.files[1].checked = true;
        app.query = "one".into();
        app.check_visible(true);
        assert!(app.files.iter().all(|e| e.checked));
        app.check_visible(false);
        assert!(!app.files[0].checked);
        assert!(app.files[1].checked);
    }
    #[test]
    fn stale_scan_events_cannot_repopulate_a_rescan() {
        let ctx = egui::Context::default();
        let mut app = App::new(Config::default(), PathBuf::new(), None);
        app.generation = 2;
        app.tx
            .send(Event::Inspected(
                1,
                PathBuf::from("stale.3mf"),
                Inspection::default(),
            ))
            .unwrap();
        app.tx
            .send(Event::Inspected(
                2,
                PathBuf::from("current.3mf"),
                Inspection::default(),
            ))
            .unwrap();
        app.poll(&ctx);
        assert_eq!(app.files.len(), 1);
        assert_eq!(app.files[0].path, Path::new("current.3mf"));
    }
    #[test]
    fn trusting_a_new_reference_requires_confirmation() {
        let ctx = egui::Context::default();
        let mut app = App::new(Config::default(), PathBuf::new(), None);
        let reference = Reference::load(
            &Path::new(env!("CARGO_MANIFEST_DIR")).join("../../rust/fixtures/reference.json"),
        )
        .unwrap();
        app.tx
            .send(Event::Reference(0, Ok(reference), true))
            .unwrap();
        app.poll(&ctx);
        assert!(app.reference.is_none());
        assert!(app.pending_reference.is_some());
        assert!(app.config.tpl.is_empty());
    }
    #[test]
    fn busy_state_blocks_list_and_conversion_mutations() {
        let ctx = egui::Context::default();
        let mut app = App::new(Config::default(), PathBuf::new(), None);
        app.files = vec![entry("one.3mf")];
        app.files[0].selected = true;
        app.busy = true;
        app.check_visible(true);
        app.remove_selected();
        app.request_conversion(&ctx);
        assert!(!app.files[0].checked);
        assert_eq!(app.files.len(), 1);
        assert!(app.busy);
    }
    #[test]
    fn layouts_render_in_both_themes_at_minimum_and_large_sizes() {
        let ctx = egui::Context::default();
        let mut app = App::new(Config::default(), PathBuf::new(), None);
        app.files = vec![entry("one.3mf"), entry("two.3mf")];
        app.active = Some(PathBuf::from("one.3mf"));
        for dark in [false, true] {
            app.config.dark = Some(dark);
            app.configure_theme(&ctx);
            for width in [940., 1600.] {
                frame(&mut app, &ctx, vec![], width);
                frame(&mut app, &ctx, vec![], width);
            }
        }
    }
    #[test]
    fn output_folder_row_leaves_room_for_conversion_options() {
        let ctx = egui::Context::default();
        let mut app = App::new(Config::default(), PathBuf::new(), None);
        app.config.mode = "folder".into();
        let _ = ctx.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                ui.set_max_width(330.);
                let controls = ui.vertical(|ui| app.output_controls(ui, ctx));
                assert!(
                    controls.response.rect.height() < 400.,
                    "Output options must fit without an expanded folder row"
                );
            });
        });
    }
    #[test]
    fn ctrl_a_in_search_does_not_check_files() {
        let ctx = egui::Context::default();
        let mut app = App::new(Config::default(), PathBuf::new(), None);
        app.files = vec![entry("one.3mf")];
        app.search_focus = true;
        frame(&mut app, &ctx, vec![], 1280.);
        frame(
            &mut app,
            &ctx,
            vec![egui::Event::Key {
                key: egui::Key::A,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::COMMAND,
            }],
            1280.,
        );
        assert!(!app.files[0].checked);
    }
    #[test]
    fn shift_selection_keeps_the_anchor_and_can_shrink() {
        let mut app = App::new(Config::default(), PathBuf::new(), None);
        app.files = (0..5).map(|i| entry(&format!("{i}.3mf"))).collect();
        app.select(0, egui::Modifiers::NONE);
        app.select(4, egui::Modifiers::SHIFT);
        assert!(app.files.iter().all(|e| e.selected));
        app.select(2, egui::Modifiers::SHIFT);
        assert_eq!(app.files.iter().filter(|e| e.selected).count(), 3);
        assert_eq!(app.last_anchor, Some(0));
        app.last_anchor = None;
        app.select(3, egui::Modifiers::SHIFT);
        assert_eq!(app.files.iter().filter(|e| e.selected).count(), 1);
        assert!(app.files[3].selected);
    }
    #[test]
    fn non_text_focus_does_not_disable_check_all_shortcut() {
        let ctx = egui::Context::default();
        let mut app = App::new(Config::default(), PathBuf::new(), None);
        app.files = vec![entry("one.3mf")];
        frame(&mut app, &ctx, vec![], 1280.);
        ctx.memory_mut(|m| m.request_focus(egui::Id::new("some_checkbox")));
        frame(
            &mut app,
            &ctx,
            vec![egui::Event::Key {
                key: egui::Key::A,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::COMMAND,
            }],
            1280.,
        );
        assert!(app.files[0].checked);
    }
    #[test]
    fn escape_cancels_monochrome_without_starting_a_worker() {
        let ctx = egui::Context::default();
        let mut app = App::new(Config::default(), PathBuf::new(), None);
        app.confirm_monochrome = true;
        frame(&mut app, &ctx, vec![], 1280.);
        frame(
            &mut app,
            &ctx,
            vec![egui::Event::Key {
                key: egui::Key::Escape,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
            1280.,
        );
        assert!(!app.confirm_monochrome);
        assert!(!app.busy);
    }
}

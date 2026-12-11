#![cfg_attr(
    all(target_os = "windows", not(debug_assertions)),
    windows_subsystem = "windows"
)]
use converter_gui::{
    selftest::Session,
    state::{self, Config},
    ui::App,
    APP,
};
use eframe::egui;
use std::path::PathBuf;
fn main() -> std::process::ExitCode {
    match run() {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("ERROR: {e:#}");
            std::process::ExitCode::FAILURE
        }
    }
}
fn run() -> anyhow::Result<()> {
    let mut paths = vec![];
    let mut reference = None;
    let mut screenshot = None;
    let mut selftest = false;
    let mut config_path = state::config_path();
    let mut args = std::env::args_os().skip(1);
    while let Some(arg) = args.next() {
        match arg.to_str() {
            Some("--selftest") => selftest = true,
            Some("--") => {
                paths.extend(args.map(PathBuf::from));
                break;
            }
            Some("--reference") => {
                reference =
                    Some(PathBuf::from(args.next().ok_or_else(|| {
                        anyhow::anyhow!("--reference requires a path")
                    })?))
            }
            Some("--config") => {
                config_path = PathBuf::from(
                    args.next()
                        .ok_or_else(|| anyhow::anyhow!("--config requires a path"))?,
                )
            }
            Some("--screenshot") => {
                screenshot =
                    Some(PathBuf::from(args.next().ok_or_else(|| {
                        anyhow::anyhow!("--screenshot requires a path")
                    })?))
            }
            Some("--help" | "-h") => {
                println!("3mf-universal-converter [projects/folders…] [--reference trusted.3mf] [--config settings.json]\n--selftest [--screenshot preview.png]: isolated native smoke test");
                return Ok(());
            }
            Some(value) if value.starts_with('-') => anyhow::bail!("Unknown option: {value}"),
            _ => paths.push(PathBuf::from(arg)),
        }
    }
    anyhow::ensure!(
        selftest || screenshot.is_none(),
        "--screenshot requires --selftest"
    );
    let legacy = state::config_root().join("3MF Universal Converter/settings.json");
    let (mut config, mut notice) = Config::load(&config_path, Some(&legacy));
    let mut session = None;
    let mut outcome = None;
    if selftest {
        let (s, c, p, source, r) = Session::prepare(
            screenshot,
            paths.first().map(|p| p.as_path()),
            reference.as_deref(),
        )?;
        config = c;
        config_path = p;
        paths = vec![source];
        reference = Some(r);
        notice = None;
        outcome = Some(s.outcome.clone());
        session = Some(s);
    }
    let icon = image::load_from_memory(converter_gui::ICON)?.to_rgba8();
    let icon = egui::IconData {
        width: icon.width(),
        height: icon.height(),
        rgba: icon.into_raw(),
    };
    let mut viewport = egui::ViewportBuilder::default()
        .with_title(APP)
        .with_app_id("3MFUniversalConverter")
        .with_icon(icon)
        .with_inner_size(config.size)
        .with_min_inner_size([940., 640.])
        .with_maximized(config.maximized);
    if let Some(position) = config.position {
        viewport = viewport.with_position(position);
    }
    let options = eframe::NativeOptions {
        viewport,
        #[cfg(not(windows))]
        renderer: eframe::Renderer::Glow,
        #[cfg(windows)]
        renderer: eframe::Renderer::Wgpu,
        ..Default::default()
    };
    eframe::run_native(
        APP,
        options,
        Box::new(move |cc| {
            let mut app = App::new(config, config_path, notice);
            app.selftesting = selftest;
            app.selftest = session;
            app.startup(&cc.egui_ctx, paths, reference);
            Ok(Box::new(app))
        }),
    )
    .map_err(|e| anyhow::anyhow!("Native window failed: {e}"))?;
    if let Some(outcome) = outcome {
        let outcome = outcome
            .lock()
            .map_err(|_| anyhow::anyhow!("GUI smoke-test result unavailable"))?;
        anyhow::ensure!(outcome.complete, "GUI smoke test closed before completion");
        if let Some(error) = &outcome.error {
            anyhow::bail!("{error}");
        }
        println!("SELFTEST native window, thumbnail, background conversion, report and source preservation OK");
    }
    Ok(())
}

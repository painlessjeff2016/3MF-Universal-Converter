use converter_gui::{
    inspect::{self, Inspection, Kind, Reference},
    state::{self, Config, Entry, Filter, Sort, Status},
    worker::{self, Event},
};
use std::{io::Write, path::Path, sync::mpsc, time::Duration};

fn project(path: &Path, valid: bool) {
    let mut z = zip::ZipWriter::new(std::fs::File::create(path).unwrap());
    for (name, data) in [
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
        ("Metadata/plate_1.png", converter_gui::ICON),
    ] {
        if valid || name != "Metadata/project_settings.config" {
            z.start_file(name, zip::write::SimpleFileOptions::default())
                .unwrap();
            z.write_all(data).unwrap();
        }
    }
    z.finish().unwrap();
}
fn reference() -> Reference {
    Reference::load(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("../../rust/fixtures/reference.json"),
    )
    .unwrap()
}
fn entry(path: &Path) -> Entry {
    Entry::new(
        path.into(),
        Inspection {
            kind: Kind::Orca,
            printer: "Original printer".into(),
            layer: "0.08".into(),
            filaments: 3,
            ..Inspection::default()
        },
        &Config::default(),
        None,
    )
}

#[test]
fn reference_and_bounded_inspection_match_the_gui_metadata() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("Colour study é.3mf");
    project(&source, true);
    let info = inspect::inspect(&source);
    assert_eq!(info.kind, Kind::Orca);
    assert_eq!(info.filaments, 3);
    assert_eq!(info.layer, "0.08");
    assert_eq!(info.materials, "PLA");
    assert!(info.preview.is_some());
    assert_eq!(info.colours.len(), 3);
    let reference = reference();
    assert_eq!(reference.model, "Target");
    assert_eq!(reference.nozzle, 0.4);
    assert!(reference.details().contains("2 reference filaments"));
}

#[test]
fn unsupported_and_corrupt_projects_stay_unconvertible() {
    let dir = tempfile::tempdir().unwrap();
    let plain = dir.path().join("plain.3mf");
    project(&plain, false);
    assert_eq!(inspect::inspect(&plain).kind, Kind::Plain);
    let bad = dir.path().join("bad.3mf");
    std::fs::write(&bad, b"invalid").unwrap();
    let info = inspect::inspect(&bad);
    assert_eq!(info.kind, Kind::Bad);
    assert!(!info.note.is_empty());
    let prusa = dir.path().join("prusa.3mf");
    let mut z = zip::ZipWriter::new(std::fs::File::create(&prusa).unwrap());
    z.start_file(
        "Metadata/Slic3r_PE.config",
        zip::write::SimpleFileOptions::default(),
    )
    .unwrap();
    z.write_all(b"; printer_settings_id = Test Prusa\n; layer_height = 0.15\n; filament_colour = #FF0000;#FFFFFF\n").unwrap();
    z.finish().unwrap();
    let info = inspect::inspect(&prusa);
    assert_eq!(info.kind, Kind::Prusa);
    assert_eq!(info.printer, "Test Prusa");
    assert_eq!(info.filaments, 2);
    assert!(!info.kind.convertible());
}

#[test]
fn preferences_import_is_read_only_and_rust_save_is_separate() {
    let dir = tempfile::tempdir().unwrap();
    let legacy = dir.path().join("python.json");
    let rust = dir.path().join("native/settings.json");
    let original=br#"{"src":"saved folder","mode":"replace","dark":false,"report":false,"tpl":"trusted.json"}"#;
    std::fs::write(&legacy, original).unwrap();
    let (mut config, notice) = Config::load(&rust, Some(&legacy));
    assert!(notice.is_none());
    assert_eq!(config.src, "saved folder");
    assert_eq!(config.mode, "same");
    assert_eq!(config.dark, Some(false));
    assert!(!config.report);
    config.src = "new Rust folder".into();
    config.save(&rust).unwrap();
    assert_eq!(std::fs::read(&legacy).unwrap(), original);
    assert_eq!(Config::load(&rust, Some(&legacy)).0.src, "new Rust folder");
}

#[test]
fn corrupt_preferences_have_a_diagnostic_and_safe_defaults() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("settings.json");
    std::fs::write(&path, b"broken").unwrap();
    let (config, notice) = Config::load(&path, None);
    assert!(notice.is_some());
    assert_eq!(config.mode, "same");
    let blocked = dir.path().join("file");
    std::fs::write(&blocked, b"keep").unwrap();
    assert!(config.save(&blocked.join("settings.json")).is_err());
    assert_eq!(std::fs::read(blocked).unwrap(), b"keep");
}

#[test]
fn naming_preserves_unicode_and_printer_suffixes() {
    let mut config = Config::default();
    let mut reference = reference();
    reference.model = "Flashforge Adventurer 5X".into();
    assert_eq!(
        state::output_path(
            Path::new("/tmp/模型 with spaces.3mf"),
            &config,
            Some(&reference)
        )
        .file_name()
        .unwrap(),
        "模型 with spaces_AD5X.3mf"
    );
    assert_eq!(state::suffix("Flashforge Adventurer 5M"), "AD5M");
    assert_eq!(state::suffix("Custom / printer"), "Custom_printer");
    assert_eq!(state::suffix("###"), "Universal");
    config.mode = "folder".into();
    config.out = "destination".into();
    assert_eq!(
        state::output_path(Path::new("source.3mf"), &config, Some(&reference)),
        Path::new("destination/source_AD5X.3mf")
    );
}

#[test]
fn batch_planning_reserves_colliding_names_and_never_overwrites() {
    let dir = tempfile::tempdir().unwrap();
    let reference = reference();
    let output = dir.path().join("out");
    std::fs::create_dir(&output).unwrap();
    std::fs::write(output.join("same_Target.3mf"), b"original").unwrap();
    let config = Config {
        mode: "folder".into(),
        out: output.to_string_lossy().into_owned(),
        ..Config::default()
    };
    let mut a = entry(&dir.path().join("a/same.3mf"));
    a.checked = true;
    let mut b = entry(&dir.path().join("b/same.3mf"));
    b.checked = true;
    let jobs = state::plan(&[a, b], &config, &reference).unwrap();
    assert_eq!(jobs[0].output.file_name().unwrap(), "same_Target_2.3mf");
    assert_eq!(jobs[1].output.file_name().unwrap(), "same_Target_3.3mf");
    assert_eq!(
        std::fs::read(output.join("same_Target.3mf")).unwrap(),
        b"original"
    );
}

#[test]
fn filters_and_sorts_keep_hidden_checked_jobs() {
    let dir = tempfile::tempdir().unwrap();
    let mut a = entry(&dir.path().join("zeta.3mf"));
    a.checked = true;
    let mut b = entry(&dir.path().join("alpha.3mf"));
    b.status = Status::Already;
    let mut c = entry(&dir.path().join("other.3mf"));
    c.info.kind = Kind::Plain;
    c.status = Status::Unsupported;
    let files = [a, b, c];
    assert_eq!(
        state::ordered(&files, "", Filter::All, Some(Sort::Name), false),
        vec![1, 2, 0]
    );
    assert_eq!(
        state::ordered(&files, "", Filter::Ready, None, false),
        vec![0]
    );
    assert_eq!(
        state::ordered(&files, "", Filter::Converted, None, false),
        vec![1]
    );
    assert_eq!(
        state::ordered(&files, "", Filter::Unsupported, None, false),
        vec![2]
    );
    assert!(!state::visible(&files[0], "alpha", Filter::All));
    assert!(!state::eligible(&files[1], true));
    let jobs = state::plan(&files, &Config::default(), &reference()).unwrap();
    assert_eq!(jobs.len(), 1);
    assert_eq!(jobs[0].source, files[0].path);
}

#[test]
fn folder_scan_obeys_depth_newest_order_hidden_dirs_and_limit() {
    let dir = tempfile::tempdir().unwrap();
    let mut folder = dir.path().to_path_buf();
    for depth in 0..5 {
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join(format!("depth{depth}.3mf")), b"x").unwrap();
        folder = folder.join("next");
    }
    std::fs::create_dir(dir.path().join(".hidden")).unwrap();
    std::fs::write(dir.path().join(".hidden/hidden.3mf"), b"x").unwrap();
    assert_eq!(state::find_projects(dir.path(), false).unwrap().len(), 1);
    assert_eq!(state::find_projects(dir.path(), true).unwrap().len(), 4);
    for i in 0..405 {
        let path = dir.path().join(format!("file{i}.3mf"));
        std::fs::write(&path, b"x").unwrap();
        std::fs::OpenOptions::new()
            .write(true)
            .open(path)
            .unwrap()
            .set_modified(std::time::SystemTime::UNIX_EPOCH + Duration::from_secs(i))
            .unwrap();
    }
    let files = state::find_projects(dir.path(), false).unwrap();
    assert_eq!(files.len(), 400);
    assert!(files.iter().any(|p| p.ends_with("file404.3mf")));
    assert!(!files.iter().any(|p| p.ends_with("file0.3mf")));
}

#[test]
fn worker_continues_after_failure_and_report_collision_is_a_warning() {
    let dir = tempfile::tempdir().unwrap();
    let good = dir.path().join("good.3mf");
    let bad = dir.path().join("bad.3mf");
    project(&good, true);
    std::fs::write(&bad, b"not a zip").unwrap();
    let original = std::fs::read(&good).unwrap();
    let goodout = dir.path().join("converted.3mf");
    let report = dir.path().join("converted.3mf.report.txt");
    std::fs::write(&report, b"existing report").unwrap();
    let (tx, rx) = mpsc::channel();
    worker::batch(
        tx,
        eframe::egui::Context::default(),
        vec![
            state::Job {
                source: bad,
                output: dir.path().join("badout.3mf"),
            },
            state::Job {
                source: good.clone(),
                output: goodout.clone(),
            },
        ],
        reference().path,
        false,
        true,
    );
    let mut warning = false;
    loop {
        match rx.recv_timeout(Duration::from_secs(10)).unwrap() {
            Event::Converted(_, _, Ok(warnings)) => {
                warning = warnings
                    .iter()
                    .any(|w| w.starts_with("Report not written:"))
            }
            Event::Complete { ok, failed, .. } => {
                assert_eq!((ok, failed), (1, 1));
                break;
            }
            _ => {}
        }
    }
    assert!(warning);
    assert!(goodout.exists());
    assert!(!dir.path().join("badout.3mf").exists());
    assert_eq!(std::fs::read(&good).unwrap(), original);
    assert_eq!(std::fs::read(report).unwrap(), b"existing report");
}

#[test]
fn scanner_canonicalizes_and_deduplicates_explicit_paths() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("source.3mf");
    project(&source, true);
    let (tx, rx) = mpsc::channel();
    worker::scan(
        tx,
        eframe::egui::Context::default(),
        7,
        vec![source.clone(), source],
        false,
    );
    let mut added = 0;
    loop {
        match rx.recv_timeout(Duration::from_secs(10)).unwrap() {
            Event::Inspected(generation, path, _) => {
                assert_eq!(generation, 7);
                assert!(path.is_absolute());
                added += 1;
            }
            Event::Scanned(generation, result) => {
                assert_eq!(generation, 7);
                assert_eq!(result.unwrap(), 1);
                break;
            }
            _ => {}
        }
    }
    assert_eq!(added, 1);
}

#[test]
fn legacy_window_geometry_and_folder_mode_migrate_without_mutation() {
    let dir = tempfile::tempdir().unwrap();
    let legacy = dir.path().join("legacy.json");
    let original = br#"{"same":false,"geom":"1100x780+40-20"}"#;
    std::fs::write(&legacy, original).unwrap();
    let (config, notice) = Config::load(&dir.path().join("rust.json"), Some(&legacy));
    assert!(notice.is_none());
    assert_eq!(config.mode, "folder");
    assert_eq!(config.size, [1100., 780.]);
    assert_eq!(config.position, Some([40., -20.]));
    assert_eq!(std::fs::read(legacy).unwrap(), original);
}

#[cfg(windows)]
#[test]
fn planning_reserves_names_case_insensitively_on_windows() {
    let dir = tempfile::tempdir().unwrap();
    let config = Config {
        mode: "folder".into(),
        out: dir.path().to_string_lossy().into_owned(),
        ..Config::default()
    };
    let mut a = entry(&dir.path().join("a/Toy.3mf"));
    a.checked = true;
    let mut b = entry(&dir.path().join("b/toy.3mf"));
    b.checked = true;
    let jobs = state::plan(&[a, b], &config, &reference()).unwrap();
    assert_eq!(jobs[1].output.file_name().unwrap(), "toy_Target_2.3mf");
}

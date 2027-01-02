use converter_core::{filament::paint_states, geometry, project, settings};
use serde_json::json;
use std::{
    collections::{BTreeSet, HashMap},
    io::Write,
};

#[test]
fn policy_precedence_and_shape_loss() {
    for (k, category) in [
        ("machine_start_gcode", "trusted"),
        ("printable_area", "machine"),
        ("retraction_length", "machine"),
        ("wall_filament", "multimaterial"),
        ("pressure_advance", "filament"),
        ("outer_wall_speed", "motion"),
        ("layer_height", "process"),
        ("future_option", "unknown"),
    ] {
        assert_eq!(settings::classify(k), category, "{k}");
    }
    assert_eq!(
        settings::adapt_shape(&json!("50"), &json!(["100"])).unwrap(),
        json!(["50"])
    );
    assert_eq!(
        settings::adapt_shape(&json!(["50", "50"]), &json!(["100"])).unwrap(),
        json!(["50"])
    );
    assert!(settings::adapt_shape(&json!(["50", "100"]), &json!("50")).is_err());
    assert!(settings::adapt_shape(&json!(true), &json!("1")).is_err());
}

#[test]
fn trusted_scripts_never_come_from_source() {
    let source = json!({"layer_height":"0.08","machine_start_gcode":"G28","post_process":["foreign"],"future_option":"x"});
    let target =
        json!({"layer_height":"0.2","machine_start_gcode":"START_PRINT","post_process":[]});
    let (result, report) =
        settings::merge(source.as_object().unwrap(), target.as_object().unwrap());
    assert_eq!(result["layer_height"], "0.08");
    assert_eq!(result["machine_start_gcode"], "START_PRINT");
    assert_eq!(result["post_process"], json!([]));
    assert!(!result.contains_key("future_option"));
    assert!(report.preserved.contains(&"layer_height".into()));
}

#[test]
fn palette_selects_material_then_exact_colour() {
    let s = json!({"filament_colour":["#FF0000","#000000"],"filament_type":["PLA","PLA"]});
    let t = json!({"filament_colour":["#FFFFFF","#000000"],"filament_type":["PLA","PLA"]});
    assert_eq!(
        settings::palette_mapping(s.as_object().unwrap(), t.as_object().unwrap()).unwrap(),
        vec![0, 1]
    );
    let wrong = json!({"filament_colour":["#FFFFFF"],"filament_type":["PETG"]});
    assert!(settings::palette_mapping(s.as_object().unwrap(), wrong.as_object().unwrap()).is_err());
}

#[test]
fn paint_nibbles_cover_split_and_extended_states() {
    assert_eq!(paint_states(""), Some(BTreeSet::from([0])));
    assert_eq!(paint_states("4"), Some(BTreeSet::from([1])));
    assert_eq!(paint_states("6C"), Some(BTreeSet::from([9])));
    assert!(paint_states("C").is_none());
    assert!(paint_states("invalid").is_none());
    assert_eq!(paint_states("841"), Some(BTreeSet::from([1, 2])));
}

#[test]
fn translate_keeps_namespace_components_mesh_and_z() {
    let model=br#"<model xmlns:p="urn:production"><resources><object id="1"><components><component p:path="/3D/part.model" objectid="2"/></components></object></resources><build><item objectid="1" transform="0 1 0 -1 0 0 0 0 1 50 100 5"/></build></model>"#;
    let out = geometry::translate(model, &HashMap::from([("1".into(), (-50., -100.))])).unwrap();
    let text = String::from_utf8(out).unwrap();
    assert!(text.contains("xmlns:p=\"urn:production\""));
    assert!(text.contains("p:path=\"/3D/part.model\""));
    assert!(text.contains("transform=\"0 1 0 -1 0 0 0 0 1 0 0 5\""));
}

#[test]
fn missing_transform_uses_identity_and_unknown_assignment_fails() {
    let model = b"<model><build><item objectid='1'/></build></model>";
    let out = geometry::translate(model, &HashMap::from([("1".into(), (5., 6.))])).unwrap();
    assert!(String::from_utf8(out)
        .unwrap()
        .contains("1 0 0 0 1 0 0 0 1 5 6 0"));
    assert!(geometry::translate(model, &HashMap::new()).is_err());
}

#[test]
fn monochrome_changes_only_colour_and_assignment_metadata() {
    let model=br#"<model xmlns:p="urn:paint"><triangle p:mmu_segmentation='ABC' paint_color="8" paint_seam="3" paint_supports="4"/></model>"#;
    let out = String::from_utf8(geometry::remove_paint(model).unwrap()).unwrap();
    assert!(!out.contains("mmu_segmentation="));
    assert!(!out.contains("paint_color="));
    assert!(out.contains("paint_seam=\"3\""));
    assert!(out.contains("paint_supports=\"4\""));
    let config=br#"<config><metadata key="extruder" value="3"/><metadata key="wall_filament" value="0"/><metadata key="name" value="keep"/></config>"#;
    let out = String::from_utf8(geometry::remap_settings(config).unwrap()).unwrap();
    assert!(out.contains("key=\"extruder\" value=\"1\""));
    assert!(out.contains("key=\"wall_filament\" value=\"0\""));
    assert!(out.contains("value=\"keep\""));
}

#[test]
fn cycles_fail_instead_of_recursing_forever() {
    let model=b"<model><resources><object id='1'><components><component objectid='1'/></components></object></resources><build><item objectid='1'/></build></model>";
    let members = HashMap::from([(project::MODEL.into(), model.to_vec())]);
    let bed = project::Bed {
        min_x: 0.,
        min_y: 0.,
        max_x: 220.,
        max_y: 220.,
    };
    let plates = std::collections::BTreeMap::from([(1, vec!["1".into()])]);
    assert!(geometry::shifts(&members, &plates, bed, bed)
        .unwrap_err()
        .to_string()
        .contains("Cyclic"));
}

#[test]
fn layer_validator_rejects_text_extra_commands_and_bad_slots() {
    let original = include_bytes!("../../../rust/fixtures/layer-changes.xml");
    let plates = std::collections::BTreeMap::from([(1, vec!["1".into()])]);
    assert_eq!(project::validate_layers(original, 3, &plates).unwrap(), 2);
    for bad in [
        String::from_utf8_lossy(original).replace(
            "gcode=\"tool_change\"",
            "gcode=\"tool_change\" extra=\"G28\"",
        ),
        String::from_utf8_lossy(original).replace("extruder=\"3\"", "extruder=\"4\""),
        String::from_utf8_lossy(original).replace("<plate_info", "untrusted text<plate_info"),
    ] {
        assert!(project::validate_layers(bad.as_bytes(), 3, &plates).is_err());
    }
}

#[test]
fn invalid_archive_and_duplicate_names_fail() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("bad.3mf");
    std::fs::write(&path, b"not a zip").unwrap();
    assert!(project::read_members(&path).is_err());
    // zip's writer rejects duplicates itself. Build a valid archive, then rename
    // the equal-length second local and central directory filename to the first.
    let mut writer = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for name in ["aaa", "bbb"] {
        writer
            .start_file(name, zip::write::SimpleFileOptions::default())
            .unwrap();
        writer.write_all(b"x").unwrap();
    }
    let mut bytes = writer.finish().unwrap().into_inner();
    for i in 0..bytes.len() - 2 {
        if &bytes[i..i + 3] == b"bbb" {
            bytes[i..i + 3].copy_from_slice(b"aaa");
        }
    }
    std::fs::write(&path, bytes).unwrap();
    assert!(project::read_members(&path).is_err());
}

fn fixture_archive(path: &std::path::Path) {
    let mut writer = zip::ZipWriter::new(std::fs::File::create(path).unwrap());
    for (name, data) in [
        (
            project::SETTINGS,
            include_bytes!("../../../rust/fixtures/source-settings.json").as_slice(),
        ),
        (
            project::MODEL,
            include_bytes!("../../../rust/fixtures/main.model").as_slice(),
        ),
        (
            project::MODEL_SETTINGS,
            include_bytes!("../../../rust/fixtures/model_settings.config").as_slice(),
        ),
        (
            "3D/Objects/part.model",
            include_bytes!("../../../rust/fixtures/part.model").as_slice(),
        ),
    ] {
        writer
            .start_file(name, zip::write::SimpleFileOptions::default())
            .unwrap();
        writer.write_all(data).unwrap();
    }
    writer.finish().unwrap();
}

#[test]
fn concurrent_destination_is_never_overwritten_and_temp_is_cleaned() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("source.3mf");
    fixture_archive(&source);
    let reference =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../rust/fixtures/reference.json");
    let output = dir.path().join("output.3mf");
    let result = converter_core::convert(
        &source,
        &reference,
        &output,
        converter_core::Options::default(),
        |p, _| {
            if p == 92 {
                std::fs::write(&output, b"concurrent user file").unwrap();
            }
        },
    );
    assert!(result.is_err());
    assert_eq!(std::fs::read(&output).unwrap(), b"concurrent user file");
    assert!(!std::fs::read_dir(dir.path()).unwrap().any(|e| e
        .unwrap()
        .file_name()
        .to_string_lossy()
        .starts_with(".universal-")));
}

#[test]
fn streaming_edits_use_attribute_spans_not_lookalikes_in_comments_or_values() {
    let model=br#"<model xmlns:x="urn:extension"><!-- paint_color="8" --><build><item objectid="1" extension=' transform="bogus"' x:transform="extension" transform="1 0 0 0 1 0 0 0 1 2 3 4"/></build></model>"#;
    let out = String::from_utf8(
        geometry::translate(model, &HashMap::from([("1".into(), (5., 6.))])).unwrap(),
    )
    .unwrap();
    assert!(out.contains("extension=' transform=\"bogus\"'"));
    assert!(out.contains("x:transform=\"extension\""));
    assert!(out.contains("transform=\"1 0 0 0 1 0 0 0 1 7 9 4\""));
    let out = String::from_utf8(geometry::remove_paint(model).unwrap()).unwrap();
    assert!(out.contains("<!-- paint_color=\"8\" -->"));
}

#[test]
fn streaming_xml_rejects_malformed_documents_before_publishing() {
    for model in [
        "<model/><model/>",
        "<model><mesh></model>",
        "<model><x:item/></model>",
        "<model a='1' a='2'/>",
        "<model>&undefined;</model>",
        "<model>\u{0}</model>",
        "<model value='<raw'/>",
        "<model>",
        "<model><1bad/></model>",
        "<model 1bad='value'/>",
        "<model>&#0;</model>",
        "<model value='&#xFFFF;'/>",
        "<model xmlns:x='urn:same' xmlns:y='urn:same' x:a='1' y:a='2'/>",
    ] {
        assert!(
            geometry::remove_paint(model.as_bytes()).is_err(),
            "{model:?}"
        );
    }
}

#[test]
fn many_painted_triangles_are_edited_in_one_pass() {
    let mut model = String::from("<model><mesh>");
    for _ in 0..10_000 {
        model.push_str("<triangle paint_color='4' paint_supports='keep'/>");
    }
    model.push_str("</mesh></model>");
    let out = String::from_utf8(geometry::remove_paint(model.as_bytes()).unwrap()).unwrap();
    assert!(!out.contains("paint_color="));
    assert_eq!(out.matches("paint_supports='keep'").count(), 10_000);
}

#[test]
fn build_items_must_belong_to_the_root_build_section() {
    let shifts = HashMap::from([("1".into(), (0., 0.))]);
    for model in [
        "<model><wrapper><build><item objectid='1'/></build></wrapper></model>",
        "<model><build><item objectid='1'/></build><item objectid='1'/></model>",
    ] {
        assert!(geometry::translate(model.as_bytes(), &shifts).is_err());
    }
}

#[test]
fn deleted_plate_entries_are_allowed_only_without_layer_commands() {
    let plates = std::collections::BTreeMap::from([(1, vec!["1".into()])]);
    let wrap = |body: &str| format!("<custom_gcodes_per_layer>{body}</custom_gcodes_per_layer>");
    let empty = "<plate><plate_info id='12'/><mode value='MultiExtruder'/></plate>";
    assert_eq!(
        project::validate_layers(wrap(empty).as_bytes(), 9, &plates).unwrap(),
        0
    );
    let active = "<plate><plate_info id='1'/><layer top_z='0.4' type='2' extruder='2' gcode='tool_change'/></plate>";
    assert_eq!(
        project::validate_layers(wrap(&format!("{active}{empty}")).as_bytes(), 9, &plates).unwrap(),
        1
    );
    for body in [
        "<plate_info id='0'/>",
        "<plate_info id='-1'/>",
        "<plate_info/>",
        "<plate_info id='12'/><plate_info id='13'/>",
        "<plate_info id='12'/><mode value='unknown'/>",
        "<plate_info id='12'/><mode value='MultiExtruder' gcode='G28'/>",
        "<plate_info id='12'/><code gcode='G28'/>",
        "<plate_info id='12'/><mode value='MultiExtruder'><code/></mode>",
        "<plate_info id='12'/>G28",
        "<plate_info id='12'/><layer top_z='0.4' type='2' extruder='2' gcode='tool_change'/>",
        "<plate_info id='12'/></plate><plate><plate_info id='12'/>",
    ] {
        assert!(
            project::validate_layers(
                wrap(&format!("<plate>{body}</plate>")).as_bytes(),
                9,
                &plates
            )
            .is_err(),
            "{body}"
        );
    }
}

#[test]
fn parked_objects_are_validated_and_preserved_without_affecting_centering() {
    let source = project::Bed {
        min_x: 0.,
        min_y: 0.,
        max_x: 100.,
        max_y: 100.,
    };
    let target = project::Bed {
        max_x: 80.,
        max_y: 80.,
        ..source
    };
    let plates = std::collections::BTreeMap::from([(1, vec!["1".into()])]);
    let parked = "<item objectid='2' transform='1.000000000000001 0 0 0 1 0 0 0 1 300.1234567890123 300 7' printable='1'/>";
    let model = format!("<model><resources><object id='1'><mesh><vertices><vertex x='0' y='0' z='0'/><vertex x='10' y='10' z='1'/></vertices></mesh></object><object id='2'><components><component objectid='1'/></components></object></resources><build><item objectid='1' transform='1 0 0 0 1 0 0 0 1 10 20 0'/>{parked}</build></model>");
    let members =
        std::collections::HashMap::from([(project::MODEL.into(), model.as_bytes().to_vec())]);
    let (shifts, warnings) = geometry::shifts(&members, &plates, source, target).unwrap();
    assert_eq!(shifts["1"], (25., 15.));
    assert_eq!(shifts["2"], (0., 0.));
    assert_eq!(
        warnings,
        ["Preserved positions of 1 off-plate object(s); excluded from plate centering."]
    );
    let converted =
        String::from_utf8(geometry::translate(model.as_bytes(), &shifts).unwrap()).unwrap();
    assert!(converted.contains(parked));
    for (data, bed) in [
        (model.replace("300.1234567890123 300 7", "50 50 7"), target),
        (model.replace("300.1234567890123 300 7", "95 50 7"), target),
        (
            model.clone(),
            project::Bed {
                max_x: 400.,
                max_y: 400.,
                ..source
            },
        ),
        (
            model.replace(
                "<component objectid='1'/>",
                "<component objectid='1' transform='1 0 0 0 1 0 0 0 1 -260 -260 0'/>",
            ),
            target,
        ),
        (
            model.replace("<component objectid='1'/>", "<component objectid='99'/>"),
            target,
        ),
        (
            model.replace("<component objectid='1'/>", "<component objectid='2'/>"),
            target,
        ),
    ] {
        let members = std::collections::HashMap::from([(project::MODEL.into(), data.into_bytes())]);
        assert!(geometry::shifts(&members, &plates, source, bed).is_err());
    }
}

#[test]
fn trailing_split_export_layers_are_trimmed_only_after_full_validation() {
    let plates = std::collections::BTreeMap::from([(1, vec!["1".into()])]);
    let original = include_str!("../../../rust/fixtures/layer-changes.xml").replace(
        "</custom_gcodes_per_layer>",
        "<!-- café: <plate> is comment text -->\n</custom_gcodes_per_layer>",
    );
    let orphan = "<plate><plate_info id='2'/><layer top_z='0.8' type='2' extruder='2' gcode='tool_change'/><mode value='MultiAsSingle'/></plate>";
    let data = original.replace(
        "</custom_gcodes_per_layer>",
        &format!("{orphan}</custom_gcodes_per_layer>"),
    );
    assert!(project::validate_layers(data.as_bytes(), 3, &plates).is_err());
    let result = project::prepare_layers(data.as_bytes(), 3, &plates).unwrap();
    assert_eq!(result.data, original.as_bytes());
    assert_eq!(result.count, 2);
    assert_eq!(result.removed_plates, [2]);
    assert_eq!(result.removed_events, 1);
    assert!(result
        .warning()
        .unwrap()
        .contains("preserved 2 transitions"));
    let empty = original.replace("</custom_gcodes_per_layer>", "<plate><plate_info id='12'/><mode value='MultiExtruder'/></plate></custom_gcodes_per_layer>");
    let result = project::prepare_layers(empty.as_bytes(), 3, &plates).unwrap();
    assert_eq!(result.data, empty.as_bytes());
    assert!(result.warning().is_none());
    for node in [
        "<layer top_z='0.8' type='2' extruder='2' gcode='G28'/>",
        "<layer top_z='0.8' type='2' extruder='9' gcode='tool_change'/>",
        "<layer top_z='nan' type='2' extruder='2' gcode='tool_change'/>",
        "<layer top_z='0.8' type='2' extruder='2' gcode='tool_change' extra='G28'/>",
        "<mode value='Unknown'/>",
        "<code gcode='G28'/>",
    ] {
        let bad = original.replace(
            "</custom_gcodes_per_layer>",
            &format!("<plate><plate_info id='2'/>{node}</plate></custom_gcodes_per_layer>"),
        );
        assert!(
            project::prepare_layers(bad.as_bytes(), 3, &plates).is_err(),
            "{node}"
        );
    }
    let gap = data.replace("plate_info id='2'", "plate_info id='3'");
    assert!(project::prepare_layers(gap.as_bytes(), 3, &plates).is_err());
    let missing = std::collections::BTreeMap::from([(1, vec![]), (2, vec![])]);
    assert!(project::prepare_layers(gap.as_bytes(), 3, &missing).is_err());
    assert!(project::prepare_layers(
        format!("<custom_gcodes_per_layer>{orphan}</custom_gcodes_per_layer>").as_bytes(),
        3,
        &plates
    )
    .is_err());
}

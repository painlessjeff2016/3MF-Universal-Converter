use clap::Parser;
use converter_core::{convert_with_material_policy, settings::parse_material_map, Options};
use std::path::PathBuf;
#[derive(Parser)]
#[command(version, about = "Experimental native universal 3MF converter")]
struct Args {
    #[arg(required_unless_present = "printer_suffix")]
    source: Option<PathBuf>,
    /// Print the reference printer's filename suffix and exit.
    #[arg(long, conflicts_with = "source")]
    printer_suffix: bool,
    #[arg(long)]
    reference: PathBuf,
    #[arg(short, long)]
    output: Option<PathBuf>,
    #[arg(long)]
    progress: bool,
    #[arg(long)]
    force_monochrome: bool,
    /// Explicit material mappings, e.g. PLA-CF=PLA (comma separated).
    #[arg(long, default_value = "", conflicts_with = "force_monochrome")]
    map_material: String,
    /// Reject missing material calibration instead of using the first reference filament.
    #[arg(long)]
    strict_materials: bool,
    /// Emit the full conversion audit report as JSON on stdout.
    #[arg(long)]
    json: bool,
}
fn expand(path: PathBuf) -> PathBuf {
    if let Ok(rest) = path.strip_prefix("~") {
        if let Some(home) = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")) {
            return PathBuf::from(home).join(rest);
        }
    }
    path
}
fn model_suffix(model: &str) -> String {
    let compact: String = model
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .map(|c| c.to_ascii_lowercase())
        .collect();
    match compact.as_str() {
        "flashforgeadventurer5x" | "adventurer5x" | "flashforgead5x" | "ad5x" => {
            return "AD5X".into()
        }
        "flashforgeadventurer5m" | "adventurer5m" | "flashforgead5m" | "ad5m" => {
            return "AD5M".into()
        }
        "flashforgeadventurer5mpro" | "adventurer5mpro" | "flashforgead5mpro" | "ad5mpro" => {
            return "AD5MPro".into()
        }
        "flashforgecreator5pro" | "creator5pro" | "flashforgec5p" | "c5p" => return "C5P".into(),
        _ => {}
    }
    let mut suffix = String::new();
    for c in model.chars() {
        if c.is_ascii_alphanumeric() {
            suffix.push(c);
        } else if !suffix.is_empty() && !suffix.ends_with('_') {
            suffix.push('_');
        }
    }
    let suffix: String = suffix.trim_end_matches('_').chars().take(64).collect();
    if suffix.is_empty() {
        "Printer".into()
    } else {
        suffix
    }
}

fn main() -> std::process::ExitCode {
    let args = Args::parse();
    let reference = expand(args.reference);
    let suffix = if args.printer_suffix || args.output.is_none() {
        match converter_core::project::Profile::load(&reference) {
            Ok(profile) => model_suffix(&converter_core::settings::string(
                converter_core::settings::first(&profile.settings["printer_model"]),
            )),
            Err(e) => {
                eprintln!("ERROR: {e:#}");
                return std::process::ExitCode::FAILURE;
            }
        }
    } else {
        String::new()
    };
    if args.printer_suffix {
        println!("{suffix}");
        return std::process::ExitCode::SUCCESS;
    }
    let source = expand(args.source.expect("source required by clap"));
    let output = expand(args.output.unwrap_or_else(|| {
        let mut stem = source.file_stem().unwrap_or_default().to_os_string();
        stem.push(format!("_{suffix}.3mf"));
        source.with_file_name(stem)
    }));
    let materials = match parse_material_map(&args.map_material) {
        Ok(materials) => materials,
        Err(e) => {
            eprintln!("ERROR: {e:#}");
            return std::process::ExitCode::FAILURE;
        }
    };
    match convert_with_material_policy(
        &source,
        &reference,
        &output,
        Options {
            force_monochrome: args.force_monochrome,
        },
        &materials,
        args.strict_materials,
        |percent, message| {
            if args.progress {
                eprintln!("3MF_PROGRESS|{percent}|{message}");
            }
        },
    ) {
        Ok(report) => {
            if args.json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&report).expect("serializable report")
                );
            } else {
                println!("Saved: {}", output.display());
                for (k, n) in [
                    ("preserved", report.preserved.len()),
                    ("adapted", report.adapted.len()),
                    ("target_retained", report.target_retained.len()),
                    ("unsupported", report.unsupported.len()),
                    ("warnings", report.warnings.len()),
                ] {
                    println!("{k}: {n}");
                }
                for w in report.warnings {
                    println!("WARNING: {w}");
                }
                println!("Experimental output: inspect and reslice in OrcaSlicer before printing.");
            }
            std::process::ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("ERROR: {e:#}");
            std::process::ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::model_suffix;

    #[test]
    fn printer_model_filenames() {
        assert_eq!(model_suffix("Flashforge Adventurer 5X"), "AD5X");
        assert_eq!(model_suffix("Flashforge Adventurer 5M"), "AD5M");
        assert_eq!(model_suffix("Flashforge Adventurer 5M Pro"), "AD5MPro");
        assert_eq!(model_suffix("Flashforge Creator 5 Pro"), "C5P");
        assert_eq!(model_suffix("Bambu Lab A1"), "Bambu_Lab_A1");
        assert_eq!(model_suffix("../test/model"), "test_model");
    }
}

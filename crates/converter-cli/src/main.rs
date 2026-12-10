use clap::Parser;
use converter_core::{convert, Options};
use std::path::PathBuf;
#[derive(Parser)]
#[command(version, about = "Experimental native universal 3MF converter")]
struct Args {
    source: PathBuf,
    #[arg(long)]
    reference: PathBuf,
    #[arg(short, long)]
    output: Option<PathBuf>,
    #[arg(long)]
    progress: bool,
    #[arg(long)]
    force_monochrome: bool,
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
fn main() -> std::process::ExitCode {
    let args = Args::parse();
    let source = expand(args.source);
    let reference = expand(args.reference);
    let output = expand(args.output.unwrap_or_else(|| {
        let mut stem = source.file_stem().unwrap_or_default().to_os_string();
        stem.push("_Universal.3mf");
        source.with_file_name(stem)
    }));
    match convert(
        &source,
        &reference,
        &output,
        Options {
            force_monochrome: args.force_monochrome,
        },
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

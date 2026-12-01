mod model;
mod report;
mod review;
mod snapshot;

use model::{
    generate_work_id, read_json_file, work_file, write_json_file, CliError, ExpectedFile,
    ReviewFile, SpecDocument, WorkBundle, WorkRecord,
};
use report::{render_json, render_markdown};
use review::evaluate_review;
use snapshot::{capture_baseline, collect_live_snapshot, collect_snapshot, normalize_path_str};
use std::env;
use std::fs;
use std::path::PathBuf;
use std::process::ExitCode;

fn usage() -> &'static str {
    "FIDEL - Fidelity verification CLI

USAGE:
  fidel begin --instruction <FILE> --expected <FILE> [--spec <FILE>]... [--external-ref <ID>] [--session <ID>] [--artifact <FILE>]...
  fidel collect --work <WORK_ID> [--artifact <FILE>]...
  fidel check --work <WORK_ID> --review <FILE> [--format markdown|json]

EXIT CODES:
  0  PASS / command succeeded
  1  FAIL / unverified / stale verification result
  2  CLI execution error"
}

fn next_value(args: &[String], idx: &mut usize, flag: &str) -> Result<String, CliError> {
    *idx += 1;
    args.get(*idx)
        .cloned()
        .ok_or_else(|| CliError(format!("Missing value for {flag}")))
}

fn cmd_begin(args: &[String]) -> Result<ExitCode, CliError> {
    let mut instruction_path: Option<String> = None;
    let mut expected_path: Option<String> = None;
    let mut spec_paths: Vec<String> = Vec::new();
    let mut external_ref: Option<String> = None;
    let mut session: Option<String> = None;
    let mut artifact_paths: Vec<String> = Vec::new();

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--instruction" => instruction_path = Some(next_value(args, &mut i, "--instruction")?),
            "--expected" => expected_path = Some(next_value(args, &mut i, "--expected")?),
            "--spec" => spec_paths.push(next_value(args, &mut i, "--spec")?),
            "--external-ref" => external_ref = Some(next_value(args, &mut i, "--external-ref")?),
            "--session" => session = Some(next_value(args, &mut i, "--session")?),
            "--artifact" => artifact_paths.push(next_value(args, &mut i, "--artifact")?),
            "-h" | "--help" => {
                println!("{}", usage());
                return Ok(ExitCode::SUCCESS);
            }
            other => {
                return Err(CliError(format!("Unknown argument for begin: {other}")));
            }
        }
        i += 1;
    }

    let instruction_file =
        instruction_path.ok_or_else(|| CliError("Missing required --instruction <FILE>".into()))?;
    let expected_file =
        expected_path.ok_or_else(|| CliError("Missing required --expected <FILE>".into()))?;

    let instruction = fs::read_to_string(&instruction_file).map_err(|e| {
        CliError(format!(
            "Failed to read instruction file '{instruction_file}': {e}"
        ))
    })?;

    let expected: ExpectedFile = read_json_file(&PathBuf::from(&expected_file))?;
    expected.validate()?;

    let mut specs = Vec::new();
    for sp in spec_paths {
        let content = fs::read_to_string(&sp)
            .map_err(|e| CliError(format!("Failed to read spec file '{sp}': {e}")))?;
        specs.push(SpecDocument {
            path: normalize_path_str(&PathBuf::from(&sp)),
            content,
        });
    }

    let workdir = env::current_dir()
        .map_err(|e| CliError(format!("Failed to determine current directory: {e}")))?;

    let (baseline, target_artifacts) = capture_baseline(&workdir, &artifact_paths)?;

    let work_id = generate_work_id(instruction.as_bytes())?;
    let bundle_path = work_file(&work_id)?;

    let record = WorkRecord {
        work_id: work_id.clone(),
        external_ref,
        instruction_path: normalize_path_str(&PathBuf::from(&instruction_file)),
        instruction,
        specs,
        expected,
        implementer_session: session,
        baseline,
        target_artifacts,
    };

    let bundle = WorkBundle {
        work: record,
        snapshot: None,
        review: None,
        report: None,
        report_markdown: None,
    };
    write_json_file(&bundle_path, &bundle)?;

    println!("{work_id}");
    Ok(ExitCode::SUCCESS)
}

fn cmd_collect(args: &[String]) -> Result<ExitCode, CliError> {
    let mut work_id: Option<String> = None;
    let mut artifact_paths: Vec<String> = Vec::new();

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--work" => work_id = Some(next_value(args, &mut i, "--work")?),
            "--artifact" => artifact_paths.push(next_value(args, &mut i, "--artifact")?),
            "-h" | "--help" => {
                println!("{}", usage());
                return Ok(ExitCode::SUCCESS);
            }
            other => {
                return Err(CliError(format!("Unknown argument for collect: {other}")));
            }
        }
        i += 1;
    }

    let work_id = work_id.ok_or_else(|| CliError("Missing required --work <WORK_ID>".into()))?;
    let bundle_path = work_file(&work_id)?;
    let mut bundle: WorkBundle = read_json_file(&bundle_path)?;

    let snapshot = collect_snapshot(&bundle.work, &artifact_paths, false)?;
    let output = serde_json::json!({
        "work_id": snapshot.work_id,
        "snapshot": snapshot.snapshot_hash,
        "work_file": normalize_path_str(&bundle_path),
        "diffs": snapshot.diffs.len(),
        "artifacts": snapshot.artifacts.len(),
        "unverified": snapshot.unverified.len()
    });
    bundle.snapshot = Some(snapshot);
    write_json_file(&bundle_path, &bundle)?;

    println!("{}", serde_json::to_string_pretty(&output)?);
    Ok(ExitCode::SUCCESS)
}

fn cmd_check(args: &[String]) -> Result<ExitCode, CliError> {
    let mut work_id: Option<String> = None;
    let mut review_path: Option<String> = None;
    let mut format = "markdown".to_string();

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--work" => work_id = Some(next_value(args, &mut i, "--work")?),
            "--review" => review_path = Some(next_value(args, &mut i, "--review")?),
            "--format" => format = next_value(args, &mut i, "--format")?,
            "-h" | "--help" => {
                println!("{}", usage());
                return Ok(ExitCode::SUCCESS);
            }
            other => {
                return Err(CliError(format!("Unknown argument for check: {other}")));
            }
        }
        i += 1;
    }

    if format != "markdown" && format != "json" {
        return Err(CliError(format!(
            "Invalid --format '{format}' (expected 'markdown' or 'json')"
        )));
    }

    let work_id = work_id.ok_or_else(|| CliError("Missing required --work <WORK_ID>".into()))?;
    let review_file =
        review_path.ok_or_else(|| CliError("Missing required --review <FILE>".into()))?;

    let bundle_path = work_file(&work_id)?;
    let mut bundle: WorkBundle = read_json_file(&bundle_path)?;
    let saved_snapshot = bundle.snapshot.clone().ok_or_else(|| {
        CliError(format!(
            "Snapshot not found in '{}'. Run `fidel collect --work {work_id}` first.",
            bundle_path.display()
        ))
    })?;
    let review: ReviewFile = read_json_file(&PathBuf::from(&review_file))?;

    let live_snapshot = collect_live_snapshot(&bundle.work, &saved_snapshot)?;

    let (report_data, passed) =
        evaluate_review(&bundle.work, &saved_snapshot, &live_snapshot, &review);
    let report_md = render_markdown(&report_data);
    let report_json = render_json(&report_data)?;

    // Persist review and report into the single local data file (outside target repo)
    bundle.review = Some(review);
    bundle.report = Some(report_data);
    bundle.report_markdown = Some(report_md.clone());
    write_json_file(&bundle_path, &bundle)?;

    if format == "json" {
        print!("{report_json}");
    } else {
        print!("{report_md}");
    }

    if passed {
        Ok(ExitCode::SUCCESS)
    } else {
        Ok(ExitCode::from(1))
    }
}

fn run() -> Result<ExitCode, CliError> {
    let args: Vec<String> = env::args().skip(1).collect();
    let Some(cmd) = args.first() else {
        eprintln!("{}", usage());
        return Ok(ExitCode::from(2));
    };

    match cmd.as_str() {
        "begin" => cmd_begin(&args[1..]),
        "collect" => cmd_collect(&args[1..]),
        "check" => cmd_check(&args[1..]),
        "-h" | "--help" => {
            println!("{}", usage());
            Ok(ExitCode::SUCCESS)
        }
        other => Err(CliError(format!("Unknown subcommand: {other}"))),
    }
}

fn main() -> ExitCode {
    match run() {
        Ok(code) => code,
        Err(err) => {
            eprintln!("error: {err}");
            ExitCode::from(2)
        }
    }
}

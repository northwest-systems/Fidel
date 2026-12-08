mod model;
mod report;
mod review;
mod snapshot;

use model::{
    data_root_dir, generate_work_id, read_json_file, work_file, write_json_file, CliError,
    ExpectedFile, ReviewFile, SpecDocument, WorkBundle, WorkRecord,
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
  fidel begin --instruction <FILE> --expected <FILE> [--spec <FILE>]... [--path <PATH>]... [--external-ref <ID>] [--session <ID>] [--artifact <FILE>]...
  fidel collect --work <WORK_ID> [--artifact <FILE>]...
  fidel check --work <WORK_ID> --review <FILE> [--format markdown|json]
  fidel path [--work <WORK_ID>]

Run `fidel <SUBCOMMAND> --help` for subcommand details.

DATA LOCATION:
  Linux/WSL  ${XDG_DATA_HOME:-$HOME/.local/share}/fidel/<WORK_ID>.json
  macOS      ~/Library/Application Support/fidel/<WORK_ID>.json
  Windows    %LOCALAPPDATA%\\fidel\\<WORK_ID>.json

EXIT CODES:
  0  PASS / command succeeded
  1  FAIL / unverified / stale verification result
  2  CLI execution error"
}

fn usage_begin() -> &'static str {
    "FIDEL begin - Fix instruction, specs, expected items, and baseline before work

USAGE:
  fidel begin --instruction <FILE> --expected <FILE> [OPTIONS]

REQUIRED:
  --instruction <FILE>  Verbatim instruction file (store outside the target Git repo)
  --expected <FILE>     JSON file with {\"items\": [{\"id\", \"description\", \"basis\", \"verification\"}]}

OPTIONS:
  --spec <FILE>         Official specification file to snapshot (repeatable)
  --path <PATH>         Git path scope (file or directory, repeatable).
                        When set, begin/collect/check only inspect changes under these paths,
                        allowing parallel sessions to edit other paths in the same worktree.
                        When omitted, the entire Git worktree must be clean and is verified.
  --external-ref <ID>   External Ticket / Issue ID (e.g. TICKET-123)
  --session <ID>        Implementer session identifier (must differ from reviewer_session)
  --artifact <FILE>     Non-Git text deliverable to baseline and track (repeatable)
  -h, --help            Show this help

OUTPUT:
  Prints the generated <WORK_ID> to stdout and saves the work bundle to:
    Linux/WSL  ${XDG_DATA_HOME:-$HOME/.local/share}/fidel/<WORK_ID>.json
    macOS      ~/Library/Application Support/fidel/<WORK_ID>.json
    Windows    %LOCALAPPDATA%\\fidel\\<WORK_ID>.json
  Use `fidel path --work <WORK_ID>` to print the exact bundle path."
}

fn usage_collect() -> &'static str {
    "FIDEL collect - Capture actual Git diffs and text artifacts into a verifiable snapshot

USAGE:
  fidel collect --work <WORK_ID> [--artifact <FILE>]...

REQUIRED:
  --work <WORK_ID>      Work ID printed by `fidel begin`

OPTIONS:
  --artifact <FILE>     Additional text artifact to include (e.g. PR body; repeatable)
  -h, --help            Show this help

BEHAVIOR:
  - Captures committed, staged, unstaged, and untracked Git changes from the baseline commit
    (limited to --path scope if specified at `fidel begin`).
  - Updates the bundle file and prints summary JSON including `snapshot` hash and `work_file` path."
}

fn usage_check() -> &'static str {
    "FIDEL check - Validate independent Reviewer output against the collected snapshot

USAGE:
  fidel check --work <WORK_ID> --review <FILE> [--format markdown|json]

REQUIRED:
  --work <WORK_ID>      Work ID printed by `fidel begin`
  --review <FILE>       Reviewer JSON file (snapshot, reviewer_session, expected, actual, proposals, findings)

OPTIONS:
  --format <FMT>        Output format: markdown (default) or json
  -h, --help            Show this help

BEHAVIOR:
  - Verifies session separation, snapshot hash match, live staleness (within --path scope if set),
    Expected/Actual/Diff coverage, and absence of missing/unauthorized/unverified findings.

EXIT CODES:
  0  PASS
  1  FAIL / unverified / stale verification result
  2  CLI execution error"
}

fn usage_path() -> &'static str {
    "FIDEL path - Print the local data directory or bundle file path

USAGE:
  fidel path [--work <WORK_ID>]

OPTIONS:
  --work <WORK_ID>      Print the full path to <WORK_ID>.json (omit to print the data directory)
  -h, --help            Show this help"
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
    let mut scope_paths: Vec<String> = Vec::new();
    let mut external_ref: Option<String> = None;
    let mut session: Option<String> = None;
    let mut artifact_paths: Vec<String> = Vec::new();

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--instruction" => instruction_path = Some(next_value(args, &mut i, "--instruction")?),
            "--expected" => expected_path = Some(next_value(args, &mut i, "--expected")?),
            "--spec" => spec_paths.push(next_value(args, &mut i, "--spec")?),
            "--path" => scope_paths.push(next_value(args, &mut i, "--path")?),
            "--external-ref" => external_ref = Some(next_value(args, &mut i, "--external-ref")?),
            "--session" => session = Some(next_value(args, &mut i, "--session")?),
            "--artifact" => artifact_paths.push(next_value(args, &mut i, "--artifact")?),
            "-h" | "--help" => {
                println!("{}", usage_begin());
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

    let (baseline, target_artifacts, resolved_scope_paths) =
        capture_baseline(&workdir, &artifact_paths, &scope_paths)?;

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
        scope_paths: resolved_scope_paths,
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
                println!("{}", usage_collect());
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
        "scope_paths": bundle.work.scope_paths,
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
                println!("{}", usage_check());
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

fn cmd_path(args: &[String]) -> Result<ExitCode, CliError> {
    let mut work_id: Option<String> = None;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--work" => work_id = Some(next_value(args, &mut i, "--work")?),
            "-h" | "--help" => {
                println!("{}", usage_path());
                return Ok(ExitCode::SUCCESS);
            }
            other => {
                return Err(CliError(format!("Unknown argument for path: {other}")));
            }
        }
        i += 1;
    }

    let resolved = match work_id {
        Some(id) => work_file(&id)?,
        None => data_root_dir()?,
    };
    println!("{}", normalize_path_str(&resolved));
    Ok(ExitCode::SUCCESS)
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
        "path" => cmd_path(&args[1..]),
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

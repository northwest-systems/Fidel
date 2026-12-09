mod model;
mod report;
mod review;
mod snapshot;

use model::{
    data_root_dir, generate_work_id, read_json_file, work_file, write_json_file, AmendmentRecord,
    CliError, ExpectedFile, ReviewFile, SpecDocument, WorkBundle, WorkRecord,
};
use report::{render_delta_markdown, render_html, render_json, render_markdown};
use review::{apply_loop_guard, evaluate_review};
use snapshot::{
    capture_baseline, collect_live_snapshot, collect_snapshot, normalize_path_str,
    resolve_additional_scope_paths,
};
use std::collections::{BTreeSet, HashSet};
use std::env;
use std::fs;
use std::path::PathBuf;
use std::process::ExitCode;
use std::time::{SystemTime, UNIX_EPOCH};

fn usage() -> &'static str {
    "FIDEL - Fidelity verification CLI

USAGE:
  fidel begin --instruction <FILE> --expected <FILE> [--spec <FILE>]... [--path <PATH>]... [--external-ref <ID>] [--session <ID>] [--artifact <FILE>]...
  fidel amend --work <WORK_ID> --instruction <FILE> [--expected <FILE>] [--supersede <ID>]... [--path <PATH>]... [--spec <FILE>]...
  fidel collect --work <WORK_ID> [--artifact <FILE>]... [--test-note <TEXT>]...
  fidel show --work <WORK_ID> [--compact] [--since-last] [--diff <D-ID>]...
  fidel check --work <WORK_ID> --review <FILE> [--format markdown|json|delta|html]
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

fn usage_amend() -> &'static str {
    "FIDEL amend - Append a user-directed requirement addition or change without overwriting history

USAGE:
  fidel amend --work <WORK_ID> --instruction <FILE> [OPTIONS]

REQUIRED:
  --work <WORK_ID>      Work ID printed by `fidel begin`
  --instruction <FILE>  Verbatim user amendment/addition instruction (must be non-empty)

OPTIONS (at least one change required):
  --expected <FILE>     JSON file of additional Expected items (IDs must be new and unique)
  --supersede <ID>      Mark an active Expected ID as superseded by this amendment (repeatable)
  --path <PATH>         Expand Git --path scope for scoped works (repeatable; cannot narrow whole-repo scope)
  --spec <FILE>         Additional official specification file to snapshot (repeatable)
  -h, --help            Show this help

BEHAVIOR:
  - Preserves original instruction, original expected items, and base_commit verbatim.
  - Appends an immutable AMD-NNN record to `work.amendments[]` so the independent Reviewer can
    verify that every added/superseded requirement is grounded in the user's amendment instruction.
  - Invalidates any prior snapshot/review; run `fidel collect` and independent review again."
}

fn usage_collect() -> &'static str {
    "FIDEL collect - Capture actual Git diffs and text artifacts into a verifiable snapshot

USAGE:
  fidel collect --work <WORK_ID> [--artifact <FILE>]... [--test-note <TEXT>]...

REQUIRED:
  --work <WORK_ID>      Work ID printed by `fidel begin`

OPTIONS:
  --artifact <FILE>     Additional text artifact to include (e.g. PR body; repeatable)
  --test-note <TEXT>    Summary of already-executed verification/tests (repeatable)
  -h, --help            Show this help

BEHAVIOR:
  - Captures committed, staged, unstaged, and untracked Git changes from the baseline commit
    (limited to --path scope if specified at `fidel begin`).
  - Records prior snapshot file hashes so `fidel show --since-last` can emit delta-only diffs.
  - Updates the bundle file and prints summary JSON including `snapshot` hash and `work_file` path."
}

fn usage_show() -> &'static str {
    "FIDEL show - Render a compact, token-efficient review view of a work bundle

USAGE:
  fidel show --work <WORK_ID> [--compact] [--since-last] [--diff <D-ID>]...

REQUIRED:
  --work <WORK_ID>      Work ID printed by `fidel begin`

OPTIONS:
  --compact             Render unescaped compact Markdown/text (default)
  --since-last          Show full diffs only for files changed since the previous `fidel collect`;
                        unchanged files are listed as one-line summaries
  --diff <D-ID>         Restrict diff output to specific diff ID(s) (repeatable)
  -h, --help            Show this help"
}

fn usage_check() -> &'static str {
    "FIDEL check - Validate independent Reviewer output against the collected snapshot

USAGE:
  fidel check --work <WORK_ID> --review <FILE> [--format markdown|json|delta|html]

REQUIRED:
  --work <WORK_ID>      Work ID printed by `fidel begin`
  --review <FILE>       Reviewer JSON file (snapshot, reviewer_session, expected, actual, proposals, findings)

OPTIONS:
  --format <FMT>        Output format: markdown (default), json, delta (gaps only), or html (table UI)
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
    if instruction.trim().is_empty() {
        return Err(CliError(format!(
            "Instruction file '{instruction_file}' is empty"
        )));
    }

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
        amendments: Vec::new(),
    };

    let bundle = WorkBundle {
        work: record,
        snapshot: None,
        previous_snapshot_hashes: std::collections::BTreeMap::new(),
        test_notes: Vec::new(),
        review: None,
        report: None,
        report_markdown: None,
        review_attempts: 0,
        last_checked_snapshot: None,
        last_delta_keys: Vec::new(),
    };
    write_json_file(&bundle_path, &bundle)?;

    println!("{work_id}");
    Ok(ExitCode::SUCCESS)
}

fn cmd_amend(args: &[String]) -> Result<ExitCode, CliError> {
    let mut work_id: Option<String> = None;
    let mut instruction_path: Option<String> = None;
    let mut expected_path: Option<String> = None;
    let mut supersede_ids: Vec<String> = Vec::new();
    let mut scope_paths: Vec<String> = Vec::new();
    let mut spec_paths: Vec<String> = Vec::new();

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--work" => work_id = Some(next_value(args, &mut i, "--work")?),
            "--instruction" => instruction_path = Some(next_value(args, &mut i, "--instruction")?),
            "--expected" => expected_path = Some(next_value(args, &mut i, "--expected")?),
            "--supersede" => supersede_ids.push(next_value(args, &mut i, "--supersede")?),
            "--path" => scope_paths.push(next_value(args, &mut i, "--path")?),
            "--spec" => spec_paths.push(next_value(args, &mut i, "--spec")?),
            "-h" | "--help" => {
                println!("{}", usage_amend());
                return Ok(ExitCode::SUCCESS);
            }
            other => {
                return Err(CliError(format!("Unknown argument for amend: {other}")));
            }
        }
        i += 1;
    }

    let work_id = work_id.ok_or_else(|| CliError("Missing required --work <WORK_ID>".into()))?;
    let instruction_file =
        instruction_path.ok_or_else(|| CliError("Missing required --instruction <FILE>".into()))?;
    if expected_path.is_none()
        && supersede_ids.is_empty()
        && scope_paths.is_empty()
        && spec_paths.is_empty()
    {
        return Err(CliError(
            "amend requires at least one of --expected, --supersede, --path, or --spec".into(),
        ));
    }

    let instruction = fs::read_to_string(&instruction_file).map_err(|e| {
        CliError(format!(
            "Failed to read amendment instruction file '{instruction_file}': {e}"
        ))
    })?;
    if instruction.trim().is_empty() {
        return Err(CliError(
            "Amendment --instruction file must not be empty".into(),
        ));
    }

    let bundle_path = work_file(&work_id)?;
    let mut bundle: WorkBundle = read_json_file(&bundle_path)?;

    let existing_ids: HashSet<String> = bundle
        .work
        .all_expected_items()
        .into_iter()
        .map(|item| item.id.clone())
        .collect();
    let active_ids: HashSet<String> = bundle
        .work
        .active_expected_items()
        .into_iter()
        .map(|item| item.id.clone())
        .collect();

    let added_expected = if let Some(exp_file) = &expected_path {
        let parsed: ExpectedFile = read_json_file(&PathBuf::from(exp_file))?;
        parsed.validate()?;
        for item in &parsed.items {
            if existing_ids.contains(&item.id) {
                return Err(CliError(format!(
                    "Amendment expected item '{}' already exists; use a new ID and --supersede if replacing",
                    item.id
                )));
            }
        }
        parsed.items
    } else {
        Vec::new()
    };

    let mut dedup_supersede = Vec::new();
    let mut seen_supersede = HashSet::new();
    for id in supersede_ids {
        if !active_ids.contains(&id) {
            return Err(CliError(format!(
                "Cannot supersede '{id}': not an active Expected ID"
            )));
        }
        if seen_supersede.insert(id.clone()) {
            dedup_supersede.push(id);
        }
    }

    let added_scope_paths = if !scope_paths.is_empty() {
        if bundle.work.scope_paths.is_empty() {
            return Err(CliError(
                "Cannot add --path to a whole-repository work (would narrow verification scope mid-work)"
                    .into(),
            ));
        }
        let workdir = PathBuf::from(&bundle.work.baseline.workdir);
        let resolved = resolve_additional_scope_paths(
            &workdir,
            bundle.work.baseline.git_root.as_deref(),
            &scope_paths,
        )?;
        let mut merged: BTreeSet<String> = bundle.work.scope_paths.iter().cloned().collect();
        let mut newly_added = Vec::new();
        for p in resolved {
            if merged.insert(p.clone()) {
                newly_added.push(p);
            }
        }
        bundle.work.scope_paths = merged.into_iter().collect();
        newly_added
    } else {
        Vec::new()
    };

    let mut added_specs = Vec::new();
    for sp in spec_paths {
        let content = fs::read_to_string(&sp)
            .map_err(|e| CliError(format!("Failed to read spec file '{sp}': {e}")))?;
        added_specs.push(SpecDocument {
            path: normalize_path_str(&PathBuf::from(&sp)),
            content,
        });
    }

    let now_epoch = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|e| CliError(format!("System clock error: {e}")))?
        .as_secs();
    let amendment_id = format!("AMD-{:03}", bundle.work.amendments.len() + 1);
    bundle.work.amendments.push(AmendmentRecord {
        id: amendment_id.clone(),
        instruction_path: normalize_path_str(&PathBuf::from(&instruction_file)),
        instruction,
        added_expected,
        superseded_expected_ids: dedup_supersede.clone(),
        added_scope_paths: added_scope_paths.clone(),
        added_specs,
        created_at_epoch: now_epoch,
    });

    // Invalidate any prior snapshot/review so updated scope/requirements must be re-collected and re-reviewed.
    bundle.snapshot = None;
    bundle.previous_snapshot_hashes.clear();
    bundle.test_notes.clear();
    bundle.review = None;
    bundle.report = None;
    bundle.report_markdown = None;
    bundle.review_attempts = 0;
    bundle.last_checked_snapshot = None;
    bundle.last_delta_keys.clear();
    write_json_file(&bundle_path, &bundle)?;

    let output = serde_json::json!({
        "work_id": bundle.work.work_id,
        "amendment_id": amendment_id,
        "active_expected": bundle.work.active_expected_items().len(),
        "superseded": dedup_supersede,
        "scope_paths": bundle.work.scope_paths,
        "work_file": normalize_path_str(&bundle_path)
    });
    println!("{}", serde_json::to_string_pretty(&output)?);
    Ok(ExitCode::SUCCESS)
}

fn cmd_collect(args: &[String]) -> Result<ExitCode, CliError> {
    let mut work_id: Option<String> = None;
    let mut artifact_paths: Vec<String> = Vec::new();
    let mut test_notes: Vec<String> = Vec::new();

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--work" => work_id = Some(next_value(args, &mut i, "--work")?),
            "--artifact" => artifact_paths.push(next_value(args, &mut i, "--artifact")?),
            "--test-note" => test_notes.push(next_value(args, &mut i, "--test-note")?),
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
    if let Some(prev) = &bundle.snapshot {
        bundle.previous_snapshot_hashes = prev
            .diffs
            .iter()
            .map(|d| (d.path.clone(), d.content_sha256.clone()))
            .collect();
    }
    if !test_notes.is_empty() {
        bundle.test_notes = test_notes;
    }
    bundle.snapshot = Some(snapshot);
    bundle.review = None;
    bundle.report = None;
    bundle.report_markdown = None;
    write_json_file(&bundle_path, &bundle)?;

    println!("{}", serde_json::to_string_pretty(&output)?);
    Ok(ExitCode::SUCCESS)
}

fn cmd_show(args: &[String]) -> Result<ExitCode, CliError> {
    let mut work_id: Option<String> = None;
    let mut since_last = false;
    let mut filter_diffs: BTreeSet<String> = BTreeSet::new();

    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--work" => work_id = Some(next_value(args, &mut i, "--work")?),
            "--compact" => {}
            "--since-last" => since_last = true,
            "--diff" => {
                filter_diffs.insert(next_value(args, &mut i, "--diff")?);
            }
            "-h" | "--help" => {
                println!("{}", usage_show());
                return Ok(ExitCode::SUCCESS);
            }
            other => {
                return Err(CliError(format!("Unknown argument for show: {other}")));
            }
        }
        i += 1;
    }

    let work_id = work_id.ok_or_else(|| CliError("Missing required --work <WORK_ID>".into()))?;
    let bundle_path = work_file(&work_id)?;
    let bundle: WorkBundle = read_json_file(&bundle_path)?;

    let mut out = String::new();
    out.push_str(&format!("work_id: {}\n", bundle.work.work_id));
    if let Some(snap) = &bundle.snapshot {
        out.push_str(&format!("snapshot: {}\n", snap.snapshot_hash));
    } else {
        out.push_str("snapshot: (not collected)\n");
    }
    if let Some(sess) = &bundle.work.implementer_session {
        out.push_str(&format!("implementer_session: {sess}\n"));
    }
    if let Some(ext) = &bundle.work.external_ref {
        out.push_str(&format!("external_ref: {ext}\n"));
    }
    if !bundle.work.scope_paths.is_empty() {
        out.push_str(&format!(
            "scope_paths: {}\n",
            bundle.work.scope_paths.join(", ")
        ));
    }
    if !bundle.test_notes.is_empty() {
        out.push_str("test_notes:\n");
        for note in &bundle.test_notes {
            out.push_str(&format!("- {note}\n"));
        }
    }

    out.push_str("\n## Instruction\n");
    out.push_str(bundle.work.instruction.trim_end());
    out.push('\n');

    if !bundle.work.amendments.is_empty() {
        out.push_str("\n## Amendments\n");
        for amend in &bundle.work.amendments {
            out.push_str(&format!("### {}\n{}\n", amend.id, amend.instruction.trim_end()));
            if !amend.superseded_expected_ids.is_empty() {
                out.push_str(&format!(
                    "superseded: {}\n",
                    amend.superseded_expected_ids.join(", ")
                ));
            }
        }
    }

    if !bundle.work.specs.is_empty() {
        out.push_str("\n## Specs\n");
        for spec in &bundle.work.specs {
            out.push_str(&format!("### {}\n{}\n", spec.path, spec.content.trim_end()));
        }
    }

    out.push_str("\n## Expected\n");
    for item in bundle.work.active_expected_items() {
        out.push_str(&format!(
            "- {}: {} [basis: {}] [verify: {}]\n",
            item.id, item.description, item.basis, item.verification
        ));
    }
    let superseded = bundle.work.superseded_map();
    if !superseded.is_empty() {
        let list: Vec<String> = superseded
            .iter()
            .map(|(eid, amd)| format!("{eid} ({amd})"))
            .collect();
        out.push_str(&format!("superseded: {}\n", list.join(", ")));
    }

    if let Some(snap) = &bundle.snapshot {
        out.push_str(&format!("\n## Diffs ({})\n", snap.diffs.len()));
        let use_delta = since_last && !bundle.previous_snapshot_hashes.is_empty();
        let current_paths: BTreeSet<&str> = snap.diffs.iter().map(|d| d.path.as_str()).collect();
        for d in &snap.diffs {
            if !filter_diffs.is_empty() && !filter_diffs.contains(&d.id) {
                continue;
            }
            if use_delta
                && bundle
                    .previous_snapshot_hashes
                    .get(&d.path)
                    .is_some_and(|prev_hash| prev_hash == &d.content_sha256)
            {
                out.push_str(&format!("- {} [unchanged] {}\n", d.id, d.path));
                continue;
            }
            let tag = if use_delta {
                if bundle.previous_snapshot_hashes.contains_key(&d.path) {
                    "changed"
                } else {
                    "new"
                }
            } else {
                d.status.as_str()
            };
            out.push_str(&format!("### {} [{}] {}\n", d.id, tag, d.path));
            out.push_str(d.diff.trim_end());
            out.push('\n');
        }
        if use_delta {
            let removed: Vec<&String> = bundle
                .previous_snapshot_hashes
                .keys()
                .filter(|path| !current_paths.contains(path.as_str()))
                .collect();
            if !removed.is_empty() {
                out.push_str("removed_since_last:\n");
                for path in removed {
                    out.push_str(&format!("- {path}\n"));
                }
            }
        }
        if !snap.artifacts.is_empty() {
            out.push_str("\n## Artifacts\n");
            for art in &snap.artifacts {
                out.push_str(&format!("### {} {}\n{}\n", art.diff_id, art.path, art.content.trim_end()));
            }
        }
        if !snap.unverified.is_empty() {
            out.push_str("\n## Unverified\n");
            for u in &snap.unverified {
                out.push_str(&format!("- {} ({}): {}\n", u.path, u.source, u.reason));
            }
        }
    }

    print!("{out}");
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

    if !matches!(format.as_str(), "markdown" | "json" | "delta" | "html") {
        return Err(CliError(format!(
            "Invalid --format '{format}' (expected 'markdown', 'json', 'delta', or 'html')"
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

    let is_new_snapshot_check =
        bundle.last_checked_snapshot.as_deref() != Some(saved_snapshot.snapshot_hash.as_str());
    let attempt = if is_new_snapshot_check {
        bundle.review_attempts.saturating_add(1)
    } else {
        bundle.review_attempts.max(1)
    };
    let prev_delta_keys = if is_new_snapshot_check {
        bundle.last_delta_keys.clone()
    } else {
        Vec::new()
    };

    let (mut report_data, passed) =
        evaluate_review(&bundle.work, &saved_snapshot, &live_snapshot, &review);
    apply_loop_guard(&mut report_data, passed, attempt, &prev_delta_keys);
    let report_md = render_markdown(&report_data);
    let report_delta_md = render_delta_markdown(&report_data);
    let report_html = render_html(&report_data);
    let report_json = render_json(&report_data)?;

    // Persist review and report into the single local data file (outside target repo)
    if is_new_snapshot_check {
        bundle.review_attempts = attempt;
        bundle.last_checked_snapshot = Some(saved_snapshot.snapshot_hash.clone());
        bundle.last_delta_keys = if passed {
            Vec::new()
        } else {
            report_data.delta.delta_keys()
        };
    }
    bundle.review = Some(review);
    bundle.report = Some(report_data);
    bundle.report_markdown = Some(report_md.clone());
    write_json_file(&bundle_path, &bundle)?;

    if format == "json" {
        print!("{report_json}");
    } else if format == "delta" {
        print!("{report_delta_md}");
    } else if format == "html" {
        print!("{report_html}");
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
        "amend" => cmd_amend(&args[1..]),
        "collect" => cmd_collect(&args[1..]),
        "show" => cmd_show(&args[1..]),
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

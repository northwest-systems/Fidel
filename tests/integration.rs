use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

static TEST_COUNTER: AtomicU64 = AtomicU64::new(0);

struct TestEnv {
    root: PathBuf,
    repo: PathBuf,
    data_home: PathBuf,
    inputs: PathBuf,
}

impl TestEnv {
    fn new(name: &str, init_git: bool) -> Self {
        let seq = TEST_COUNTER.fetch_add(1, Ordering::Relaxed);
        let ts = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!(
            "fidel-test-{name}-{}-{ts}-{seq}",
            std::process::id()
        ));
        let repo = root.join("repo");
        let data_home = root.join("data_home");
        let inputs = root.join("inputs");

        fs::create_dir_all(&repo).unwrap();
        fs::create_dir_all(&data_home).unwrap();
        fs::create_dir_all(&inputs).unwrap();

        if init_git {
            run_git(&repo, &["init"]);
            run_git(&repo, &["config", "user.email", "test@example.com"]);
            run_git(&repo, &["config", "user.name", "Test User"]);
            fs::write(repo.join("app.txt"), "line1\nline2\n").unwrap();
            fs::write(repo.join("obsolete.txt"), "remove me\n").unwrap();
            run_git(&repo, &["add", "."]);
            run_git(&repo, &["commit", "-m", "initial commit"]);
        }

        Self {
            root,
            repo,
            data_home,
            inputs,
        }
    }

    fn write_input(&self, name: &str, content: &str) -> PathBuf {
        let p = self.inputs.join(name);
        fs::write(&p, content).unwrap();
        p
    }

    fn fidel(&self, args: &[&str]) -> Output {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_fidel"));
        cmd.current_dir(&self.repo);
        cmd.args(args);
        cmd.env("XDG_DATA_HOME", &self.data_home);
        cmd.env("LOCALAPPDATA", &self.data_home);
        cmd.env("HOME", &self.data_home);
        cmd.output().expect("failed to execute fidel binary")
    }

    fn fidel_data_dir(&self) -> PathBuf {
        #[cfg(target_os = "macos")]
        {
            self.data_home
                .join("Library")
                .join("Application Support")
                .join("fidel")
        }
        #[cfg(not(target_os = "macos"))]
        {
            self.data_home.join("fidel")
        }
    }

    fn work_file(&self, work_id: &str) -> PathBuf {
        self.fidel_data_dir().join(format!("{work_id}.json"))
    }

    fn begin_default(&self, instruction: &str, expected: Value, session: Option<&str>) -> String {
        let inst_path = self.write_input("instruction.md", instruction);
        let exp_path = self.write_input(
            "expected.json",
            &serde_json::to_string_pretty(&expected).unwrap(),
        );
        let mut args = vec![
            "begin",
            "--instruction",
            inst_path.to_str().unwrap(),
            "--expected",
            exp_path.to_str().unwrap(),
        ];
        if let Some(s) = session {
            args.push("--session");
            args.push(s);
        }
        let out = self.fidel(&args);
        assert_eq!(
            out.status.code(),
            Some(0),
            "fidel begin failed: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8_lossy(&out.stdout).trim().to_string()
    }

    fn collect_json(&self, work_id: &str, extra_artifacts: &[&Path]) -> Value {
        let mut args = vec![
            "collect".to_string(),
            "--work".to_string(),
            work_id.to_string(),
        ];
        for a in extra_artifacts {
            args.push("--artifact".to_string());
            args.push(a.to_str().unwrap().to_string());
        }
        let arg_refs: Vec<&str> = args.iter().map(String::as_str).collect();
        let out = self.fidel(&arg_refs);
        assert_eq!(
            out.status.code(),
            Some(0),
            "fidel collect failed: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        let bundle_path = self.work_file(work_id);
        let raw = fs::read_to_string(bundle_path).unwrap();
        let bundle: Value = serde_json::from_str(&raw).unwrap();
        bundle["snapshot"].clone()
    }

    fn check_with_review(&self, work_id: &str, review: Value) -> Output {
        let rev_path = self.write_input(
            "review.json",
            &serde_json::to_string_pretty(&review).unwrap(),
        );
        self.fidel(&[
            "check",
            "--work",
            work_id,
            "--review",
            rev_path.to_str().unwrap(),
        ])
    }
}

impl Drop for TestEnv {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn run_git(cwd: &Path, args: &[&str]) {
    let out = Command::new("git")
        .arg("-C")
        .arg(cwd)
        .args(args)
        .output()
        .expect("git execution failed");
    assert!(
        out.status.success(),
        "git {:?} failed: {}",
        args,
        String::from_utf8_lossy(&out.stderr)
    );
}

fn default_expected() -> Value {
    json!({
        "items": [
            {
                "id": "E-001",
                "description": "app.txtの2行目を更新する",
                "basis": "ユーザー指示原本",
                "verification": "app.txtの内容が更新されている"
            }
        ]
    })
}

#[test]
fn test_expected_items_fixed_before_work() {
    let env = TestEnv::new("expected_fixed", true);
    let expected = default_expected();
    let work_id = env.begin_default("app.txtを更新せよ", expected, Some("session-a"));

    // Mutate the original input expected.json after begin; saved work must remain fixed.
    let exp_input = env.inputs.join("expected.json");
    fs::write(&exp_input, r#"{"items":[]}"#).unwrap();

    let bundle_raw = fs::read_to_string(env.work_file(&work_id)).unwrap();
    let bundle_json: Value = serde_json::from_str(&bundle_raw).unwrap();
    let work_json = &bundle_json["work"];
    assert_eq!(work_json["expected"]["items"].as_array().unwrap().len(), 1);
    assert_eq!(work_json["expected"]["items"][0]["id"], "E-001");
    assert!(work_json["baseline"]["base_commit"].as_str().is_some());
}

#[test]
fn test_instruction_preserved_verbatim() {
    let env = TestEnv::new("instruction_verbatim", true);
    let instruction =
        "# 指示原本\n\n既存のコピー処理を修正すること。\n余計なUIを追加しないこと。\n";
    let spec_path = env.write_input("spec.md", "正式仕様 v1.0\n");
    let inst_path = env.write_input("instruction.md", instruction);
    let exp_path = env.write_input(
        "expected.json",
        &serde_json::to_string_pretty(&default_expected()).unwrap(),
    );

    let out = env.fidel(&[
        "begin",
        "--instruction",
        inst_path.to_str().unwrap(),
        "--expected",
        exp_path.to_str().unwrap(),
        "--spec",
        spec_path.to_str().unwrap(),
        "--external-ref",
        "REF-001",
        "--session",
        "session-a",
    ]);
    assert_eq!(out.status.code(), Some(0));
    let work_id = String::from_utf8_lossy(&out.stdout).trim().to_string();

    let bundle_raw = fs::read_to_string(env.work_file(&work_id)).unwrap();
    let bundle_json: Value = serde_json::from_str(&bundle_raw).unwrap();
    let work_json = &bundle_json["work"];
    assert_eq!(work_json["instruction"].as_str().unwrap(), instruction);
    assert_eq!(work_json["specs"][0]["content"], "正式仕様 v1.0\n");
    assert_eq!(work_json["external_ref"], "REF-001");
}

#[test]
fn test_collect_git_diffs_committed_staged_unstaged() {
    let env = TestEnv::new("git_diffs", true);
    let work_id = env.begin_default("複数変更を行う", default_expected(), Some("session-a"));

    // 1. Committed change
    fs::write(env.repo.join("committed.txt"), "committed\n").unwrap();
    run_git(&env.repo, &["add", "committed.txt"]);
    run_git(&env.repo, &["commit", "-m", "add committed"]);

    // 2. Staged change
    fs::write(env.repo.join("staged.txt"), "staged\n").unwrap();
    run_git(&env.repo, &["add", "staged.txt"]);

    // 3. Unstaged modification to tracked file
    fs::write(env.repo.join("app.txt"), "line1\nline2-updated\n").unwrap();

    // 4. Untracked file
    fs::write(env.repo.join("untracked.txt"), "hello untracked\n").unwrap();

    let snap = env.collect_json(&work_id, &[]);
    let diffs = snap["diffs"].as_array().unwrap();
    let paths: Vec<&str> = diffs.iter().map(|d| d["path"].as_str().unwrap()).collect();

    assert!(paths.contains(&"committed.txt"));
    assert!(paths.contains(&"staged.txt"));
    assert!(paths.contains(&"app.txt"));
    assert!(paths.contains(&"untracked.txt"));
    assert!(snap["snapshot_hash"]
        .as_str()
        .unwrap()
        .starts_with("sha256:"));
}

#[test]
fn test_collect_new_and_deleted_files() {
    let env = TestEnv::new("new_deleted", true);
    let work_id = env.begin_default("新規追加と削除", default_expected(), Some("session-a"));

    fs::write(env.repo.join("brand_new.txt"), "new content\n").unwrap();
    run_git(&env.repo, &["add", "brand_new.txt"]);
    fs::remove_file(env.repo.join("obsolete.txt")).unwrap();

    let snap = env.collect_json(&work_id, &[]);
    let diffs = snap["diffs"].as_array().unwrap();

    let added = diffs
        .iter()
        .find(|d| d["path"] == "brand_new.txt")
        .expect("missing new file diff");
    assert_eq!(added["status"], "added");

    let deleted = diffs
        .iter()
        .find(|d| d["path"] == "obsolete.txt")
        .expect("missing deleted file diff");
    assert_eq!(deleted["status"], "deleted");
}

#[test]
fn test_collect_text_artifact_such_as_pr_body_and_non_git_baseline() {
    // 1. PR body artifact alongside Git repo
    let env = TestEnv::new("pr_body", true);
    let work_id = env.begin_default("PR本文を作成する", default_expected(), Some("session-a"));
    let pr_body = env.write_input("pr-body.md", "## Summary\n- Fix copy action\n");

    let snap = env.collect_json(&work_id, &[&pr_body]);
    let artifacts = snap["artifacts"].as_array().unwrap();
    assert_eq!(artifacts.len(), 1);
    assert!(artifacts[0]["content"]
        .as_str()
        .unwrap()
        .contains("Fix copy action"));
    let diff_id = artifacts[0]["diff_id"].as_str().unwrap();
    assert!(snap["diffs"]
        .as_array()
        .unwrap()
        .iter()
        .any(|d| d["id"] == diff_id && d["source"] == "artifact"));

    // 2. Non-Git text deliverable with baseline saved at begin
    let non_git = TestEnv::new("non_git_doc", false);
    let doc = non_git.repo.join("doc.md");
    fs::write(&doc, "initial text\n").unwrap();
    let inst_path = non_git.write_input("instruction.md", "doc.mdを更新する");
    let exp_path = non_git.write_input(
        "expected.json",
        &serde_json::to_string_pretty(&default_expected()).unwrap(),
    );

    let out = non_git.fidel(&[
        "begin",
        "--instruction",
        inst_path.to_str().unwrap(),
        "--expected",
        exp_path.to_str().unwrap(),
        "--artifact",
        doc.to_str().unwrap(),
        "--session",
        "session-a",
    ]);
    assert_eq!(out.status.code(), Some(0));
    let ng_work_id = String::from_utf8_lossy(&out.stdout).trim().to_string();

    fs::write(&doc, "initial text\nadded line\n").unwrap();
    let ng_snap = non_git.collect_json(&ng_work_id, &[]);
    let ng_diffs = ng_snap["diffs"].as_array().unwrap();
    assert_eq!(ng_diffs.len(), 1);
    assert_eq!(ng_diffs[0]["status"], "modified");
    assert!(ng_diffs[0]["diff"]
        .as_str()
        .unwrap()
        .contains("+added line"));
}

#[test]
fn test_pass_when_all_requirements_satisfied() {
    let env = TestEnv::new("pass_all", true);
    let work_id = env.begin_default("app.txtを更新する", default_expected(), Some("session-a"));
    fs::write(env.repo.join("app.txt"), "line1\nline2-fixed\n").unwrap();

    let snap = env.collect_json(&work_id, &[]);
    let hash = snap["snapshot_hash"].as_str().unwrap().to_string();
    let diff_id = snap["diffs"][0]["id"].as_str().unwrap().to_string();

    let review = json!({
        "snapshot": hash,
        "reviewer_session": "session-b",
        "expected": [
            {
                "id": "E-001",
                "verdict": "satisfied",
                "actual_ids": ["A-001"],
                "reason": "指示された更新を確認"
            }
        ],
        "actual": [
            {
                "id": "A-001",
                "description": "app.txtの2行目を更新",
                "evidence": [diff_id],
                "expected_ids": ["E-001"],
                "basis": "E-001",
                "verdict": "authorized"
            }
        ],
        "proposals": [],
        "findings": []
    });

    let out = env.check_with_review(&work_id, review);
    assert_eq!(out.status.code(), Some(0));
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("# FIDEL Report"));
    assert!(stdout.contains("- Result: PASS"));

    // Verify all persisted data is consolidated into a single fidel/<WORK_ID>.json file
    let entries: Vec<String> = fs::read_dir(env.fidel_data_dir())
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(entries, vec![format!("{work_id}.json")]);

    let bundle_raw = fs::read_to_string(env.work_file(&work_id)).unwrap();
    let bundle: Value = serde_json::from_str(&bundle_raw).unwrap();
    assert!(bundle["work"].is_object());
    assert!(bundle["snapshot"].is_object());
    assert!(bundle["review"].is_object());
    assert_eq!(bundle["report"]["summary"]["result"], "PASS");
    assert!(bundle["report_markdown"]
        .as_str()
        .unwrap()
        .contains("# FIDEL Report"));
}

#[test]
fn test_fail_when_expected_item_missing() {
    let env = TestEnv::new("fail_missing", true);
    let work_id = env.begin_default("app.txtを更新する", default_expected(), Some("session-a"));
    let snap = env.collect_json(&work_id, &[]);

    let review = json!({
        "snapshot": snap["snapshot_hash"],
        "reviewer_session": "session-b",
        "expected": [
            {
                "id": "E-001",
                "verdict": "missing",
                "actual_ids": [],
                "reason": "未実装"
            }
        ],
        "actual": [],
        "proposals": [],
        "findings": []
    });

    let out = env.check_with_review(&work_id, review);
    assert_eq!(out.status.code(), Some(1));
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("- Missing: 1"));
    assert!(stdout.contains("- Result: FAIL"));
}

#[test]
fn test_fail_when_unauthorized_actual_change() {
    let env = TestEnv::new("fail_unauthorized_actual", true);
    let work_id = env.begin_default("app.txtを更新する", default_expected(), Some("session-a"));
    fs::write(env.repo.join("app.txt"), "line1\nline2-fixed\n").unwrap();
    fs::write(env.repo.join("extra_ui.txt"), "toast notification\n").unwrap();

    let snap = env.collect_json(&work_id, &[]);
    let diffs = snap["diffs"].as_array().unwrap();
    let app_diff = diffs.iter().find(|d| d["path"] == "app.txt").unwrap()["id"]
        .as_str()
        .unwrap();
    let extra_diff = diffs.iter().find(|d| d["path"] == "extra_ui.txt").unwrap()["id"]
        .as_str()
        .unwrap();

    let review = json!({
        "snapshot": snap["snapshot_hash"],
        "reviewer_session": "session-b",
        "expected": [
            {
                "id": "E-001",
                "verdict": "satisfied",
                "actual_ids": ["A-001"],
                "reason": "確認済み"
            }
        ],
        "actual": [
            {
                "id": "A-001",
                "description": "app.txtを更新",
                "evidence": [app_diff],
                "expected_ids": ["E-001"],
                "basis": "E-001",
                "verdict": "authorized"
            },
            {
                "id": "A-002",
                "description": "未承認の通知UIを追加",
                "evidence": [extra_diff],
                "expected_ids": [],
                "basis": null,
                "verdict": "unauthorized"
            }
        ],
        "proposals": [],
        "findings": []
    });

    let out = env.check_with_review(&work_id, review);
    assert_eq!(out.status.code(), Some(1));
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("- Unauthorized: 1"));
    assert!(stdout.contains("- Result: FAIL"));
}

#[test]
fn test_fail_when_unverified_diff_exists() {
    // Case 1: Diff exists in snapshot but is not covered by review.actual[].evidence
    let env = TestEnv::new("fail_unverified_diff", true);
    let work_id = env.begin_default("app.txtを更新する", default_expected(), Some("session-a"));
    fs::write(env.repo.join("app.txt"), "line1\nline2-fixed\n").unwrap();
    fs::write(env.repo.join("other.txt"), "not reviewed\n").unwrap();

    let snap = env.collect_json(&work_id, &[]);
    let app_diff = snap["diffs"]
        .as_array()
        .unwrap()
        .iter()
        .find(|d| d["path"] == "app.txt")
        .unwrap()["id"]
        .as_str()
        .unwrap();

    let review = json!({
        "snapshot": snap["snapshot_hash"],
        "reviewer_session": "session-b",
        "expected": [
            {
                "id": "E-001",
                "verdict": "satisfied",
                "actual_ids": ["A-001"],
                "reason": "確認済み"
            }
        ],
        "actual": [
            {
                "id": "A-001",
                "description": "app.txtを更新",
                "evidence": [app_diff],
                "expected_ids": ["E-001"],
                "basis": "E-001",
                "verdict": "authorized"
            }
        ],
        "proposals": [],
        "findings": []
    });

    let out = env.check_with_review(&work_id, review);
    assert_eq!(out.status.code(), Some(1));
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("未検証の差分が存在します"));
    assert!(stdout.contains("- Result: FAIL"));

    // Case 2: Binary file is recorded as unverified and causes FAIL
    let env_bin = TestEnv::new("fail_binary_unverified", true);
    let bin_work_id =
        env_bin.begin_default("app.txtを更新する", default_expected(), Some("session-a"));
    fs::write(env_bin.repo.join("app.txt"), "line1\nline2-fixed\n").unwrap();
    fs::write(env_bin.repo.join("icon.bin"), [0u8, 159, 146, 150, 0, 255]).unwrap();

    let bin_snap = env_bin.collect_json(&bin_work_id, &[]);
    assert_eq!(bin_snap["unverified"].as_array().unwrap().len(), 1);
    let bin_app_diff = bin_snap["diffs"][0]["id"].as_str().unwrap();

    let bin_review = json!({
        "snapshot": bin_snap["snapshot_hash"],
        "reviewer_session": "session-b",
        "expected": [
            {
                "id": "E-001",
                "verdict": "satisfied",
                "actual_ids": ["A-001"],
                "reason": "確認済み"
            }
        ],
        "actual": [
            {
                "id": "A-001",
                "description": "app.txtを更新",
                "evidence": [bin_app_diff],
                "expected_ids": ["E-001"],
                "basis": "E-001",
                "verdict": "authorized"
            }
        ],
        "proposals": [],
        "findings": []
    });

    let out_bin = env_bin.check_with_review(&bin_work_id, bin_review);
    assert_eq!(out_bin.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&out_bin.stdout).contains("- Result: FAIL"));
}

#[test]
fn test_fail_when_expected_item_unauthorized() {
    let env = TestEnv::new("fail_unauthorized_expected", true);
    let work_id = env.begin_default("app.txtを更新する", default_expected(), Some("session-a"));
    fs::write(env.repo.join("app.txt"), "line1\nline2-fixed\n").unwrap();
    let snap = env.collect_json(&work_id, &[]);
    let diff_id = snap["diffs"][0]["id"].as_str().unwrap();

    let review = json!({
        "snapshot": snap["snapshot_hash"],
        "reviewer_session": "session-b",
        "expected": [
            {
                "id": "E-001",
                "verdict": "unauthorized",
                "actual_ids": ["A-001"],
                "reason": "指示に存在しない仕様がExpectedに含まれている"
            }
        ],
        "actual": [
            {
                "id": "A-001",
                "description": "app.txtを更新",
                "evidence": [diff_id],
                "expected_ids": ["E-001"],
                "basis": "E-001",
                "verdict": "authorized"
            }
        ],
        "proposals": [],
        "findings": []
    });

    let out = env.check_with_review(&work_id, review);
    assert_eq!(out.status.code(), Some(1));
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("- Unauthorized: 1"));
    assert!(stdout.contains("- Result: FAIL"));
}

#[test]
fn test_fail_when_same_session_id() {
    let env = TestEnv::new("fail_same_session", true);
    let work_id = env.begin_default(
        "app.txtを更新する",
        default_expected(),
        Some("session-same"),
    );
    fs::write(env.repo.join("app.txt"), "line1\nline2-fixed\n").unwrap();
    let snap = env.collect_json(&work_id, &[]);
    let diff_id = snap["diffs"][0]["id"].as_str().unwrap();

    let review = json!({
        "snapshot": snap["snapshot_hash"],
        "reviewer_session": "session-same",
        "expected": [
            {
                "id": "E-001",
                "verdict": "satisfied",
                "actual_ids": ["A-001"],
                "reason": "自己レビュー"
            }
        ],
        "actual": [
            {
                "id": "A-001",
                "description": "app.txtを更新",
                "evidence": [diff_id],
                "expected_ids": ["E-001"],
                "basis": "E-001",
                "verdict": "authorized"
            }
        ],
        "proposals": [],
        "findings": []
    });

    let out = env.check_with_review(&work_id, review);
    assert_eq!(out.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&out.stdout).contains("セッション識別子が同一"));
}

#[test]
fn test_fail_when_reviewer_session_missing() {
    let env = TestEnv::new("fail_no_reviewer", true);
    let work_id = env.begin_default("app.txtを更新する", default_expected(), Some("session-a"));
    fs::write(env.repo.join("app.txt"), "line1\nline2-fixed\n").unwrap();
    let snap = env.collect_json(&work_id, &[]);
    let diff_id = snap["diffs"][0]["id"].as_str().unwrap();

    let review = json!({
        "snapshot": snap["snapshot_hash"],
        "reviewer_session": null,
        "expected": [
            {
                "id": "E-001",
                "verdict": "satisfied",
                "actual_ids": ["A-001"],
                "reason": "確認"
            }
        ],
        "actual": [
            {
                "id": "A-001",
                "description": "app.txtを更新",
                "evidence": [diff_id],
                "expected_ids": ["E-001"],
                "basis": "E-001",
                "verdict": "authorized"
            }
        ],
        "proposals": [],
        "findings": []
    });

    let out = env.check_with_review(&work_id, review);
    assert_eq!(out.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&out.stdout).contains("Reviewerのセッション識別情報が欠落"));
}

#[test]
fn test_fail_when_deliverable_modified_after_collect() {
    let env = TestEnv::new("fail_stale_after_collect", true);
    let work_id = env.begin_default("app.txtを更新する", default_expected(), Some("session-a"));
    fs::write(env.repo.join("app.txt"), "line1\nline2-fixed\n").unwrap();
    let snap = env.collect_json(&work_id, &[]);
    let diff_id = snap["diffs"][0]["id"].as_str().unwrap();

    // Tamper with deliverable AFTER collect
    fs::write(env.repo.join("app.txt"), "line1\nline2-tampered\n").unwrap();

    let review = json!({
        "snapshot": snap["snapshot_hash"],
        "reviewer_session": "session-b",
        "expected": [
            {
                "id": "E-001",
                "verdict": "satisfied",
                "actual_ids": ["A-001"],
                "reason": "確認"
            }
        ],
        "actual": [
            {
                "id": "A-001",
                "description": "app.txtを更新",
                "evidence": [diff_id],
                "expected_ids": ["E-001"],
                "basis": "E-001",
                "verdict": "authorized"
            }
        ],
        "proposals": [],
        "findings": []
    });

    let out = env.check_with_review(&work_id, review);
    assert_eq!(out.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&out.stdout).contains("検証後に成果物が変更されています"));
}

#[test]
fn test_proposals_alone_do_not_fail() {
    let env = TestEnv::new("proposals_ok", true);
    let work_id = env.begin_default("app.txtを更新する", default_expected(), Some("session-a"));
    fs::write(env.repo.join("app.txt"), "line1\nline2-fixed\n").unwrap();
    let snap = env.collect_json(&work_id, &[]);
    let diff_id = snap["diffs"][0]["id"].as_str().unwrap();

    let review = json!({
        "snapshot": snap["snapshot_hash"],
        "reviewer_session": "session-b",
        "expected": [
            {
                "id": "E-001",
                "verdict": "satisfied",
                "actual_ids": ["A-001"],
                "reason": "確認"
            }
        ],
        "actual": [
            {
                "id": "A-001",
                "description": "app.txtを更新",
                "evidence": [diff_id],
                "expected_ids": ["E-001"],
                "basis": "E-001",
                "verdict": "authorized"
            }
        ],
        "proposals": [
            {
                "description": "ショートカットキーの追加",
                "reason": "操作性の向上"
            }
        ],
        "findings": []
    });

    let out = env.check_with_review(&work_id, review);
    assert_eq!(out.status.code(), Some(0));
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("PROPOSED"));
    assert!(stdout.contains("- Proposals: 1"));
    assert!(stdout.contains("- Result: PASS"));
}

#[test]
fn test_reject_invalid_reference_ids() {
    let env = TestEnv::new("invalid_refs", true);
    let work_id = env.begin_default("app.txtを更新する", default_expected(), Some("session-a"));
    fs::write(env.repo.join("app.txt"), "line1\nline2-fixed\n").unwrap();
    let snap = env.collect_json(&work_id, &[]);

    let review = json!({
        "snapshot": snap["snapshot_hash"],
        "reviewer_session": "session-b",
        "expected": [
            {
                "id": "E-001",
                "verdict": "satisfied",
                "actual_ids": ["A-999"],
                "reason": "存在しないActual ID"
            },
            {
                "id": "E-999",
                "verdict": "satisfied",
                "actual_ids": ["A-001"],
                "reason": "存在しないExpected ID"
            }
        ],
        "actual": [
            {
                "id": "A-001",
                "description": "app.txtを更新",
                "evidence": ["D-999"],
                "expected_ids": ["E-999"],
                "basis": "E-999",
                "verdict": "authorized"
            }
        ],
        "proposals": [],
        "findings": []
    });

    let out = env.check_with_review(&work_id, review);
    assert_eq!(out.status.code(), Some(1));
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("不正なExpected参照ID"));
    assert!(stdout.contains("存在しないActual ID"));
    assert!(stdout.contains("存在しない差分ID"));
}

#[test]
fn test_reject_uncommitted_changes_before_begin() {
    let env = TestEnv::new("dirty_worktree", true);
    let dirty_content = "uncommitted edit\n";
    fs::write(env.repo.join("app.txt"), dirty_content).unwrap();

    let inst_path = env.write_input("instruction.md", "テスト指示");
    let exp_path = env.write_input(
        "expected.json",
        &serde_json::to_string_pretty(&default_expected()).unwrap(),
    );

    let out = env.fidel(&[
        "begin",
        "--instruction",
        inst_path.to_str().unwrap(),
        "--expected",
        exp_path.to_str().unwrap(),
        "--session",
        "session-a",
    ]);
    assert_eq!(out.status.code(), Some(2));
    // Verify FIDEL did NOT auto-stash, reset, or delete the user's change
    assert_eq!(
        fs::read_to_string(env.repo.join("app.txt")).unwrap(),
        dirty_content
    );
}

#[test]
fn test_verification_data_not_mixed_into_target_repo() {
    let env = TestEnv::new("no_repo_pollution", true);
    let work_id = env.begin_default("app.txtを更新する", default_expected(), Some("session-a"));
    fs::write(env.repo.join("app.txt"), "line1\nline2-fixed\n").unwrap();
    let snap = env.collect_json(&work_id, &[]);
    let diff_id = snap["diffs"][0]["id"].as_str().unwrap();

    let review = json!({
        "snapshot": snap["snapshot_hash"],
        "reviewer_session": "session-b",
        "expected": [
            {
                "id": "E-001",
                "verdict": "satisfied",
                "actual_ids": ["A-001"],
                "reason": "確認"
            }
        ],
        "actual": [
            {
                "id": "A-001",
                "description": "app.txtを更新",
                "evidence": [diff_id],
                "expected_ids": ["E-001"],
                "basis": "E-001",
                "verdict": "authorized"
            }
        ],
        "proposals": [],
        "findings": []
    });

    let out = env.check_with_review(&work_id, review);
    assert_eq!(out.status.code(), Some(0));

    // Check target repo contains ONLY expected tracked files, no persisted verification bundle
    let entries: Vec<String> = fs::read_dir(&env.repo)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    let bundle_name = format!("{work_id}.json");
    for forbidden in [
        bundle_name.as_str(),
        "work.json",
        "snapshot.json",
        "review.json",
        "report.md",
        "report.json",
        "fidel",
    ] {
        assert!(
            !entries.iter().any(|e| e == forbidden),
            "verification data leaked into target repo: {forbidden}"
        );
    }
    // Also verify app.txt itself was not appended with report content
    assert_eq!(
        fs::read_to_string(env.repo.join("app.txt")).unwrap(),
        "line1\nline2-fixed\n"
    );
}

#[test]
fn test_works_standalone_without_external_task_tracker() {
    let env = TestEnv::new("standalone", true);
    let work_id = env.begin_default(
        "外部タスク管理ツールなしで動作する",
        default_expected(),
        Some("session-a"),
    );
    fs::write(env.repo.join("app.txt"), "line1\nline2-standalone\n").unwrap();
    let snap = env.collect_json(&work_id, &[]);
    let diff_id = snap["diffs"][0]["id"].as_str().unwrap();

    let review = json!({
        "snapshot": snap["snapshot_hash"],
        "reviewer_session": "session-b",
        "expected": [
            {
                "id": "E-001",
                "verdict": "satisfied",
                "actual_ids": ["A-001"],
                "reason": "単独動作を確認"
            }
        ],
        "actual": [
            {
                "id": "A-001",
                "description": "app.txtを更新",
                "evidence": [diff_id],
                "expected_ids": ["E-001"],
                "basis": "E-001",
                "verdict": "authorized"
            }
        ],
        "proposals": [],
        "findings": []
    });

    let rev_path = env.write_input(
        "review.json",
        &serde_json::to_string_pretty(&review).unwrap(),
    );
    let out = env.fidel(&[
        "check",
        "--work",
        &work_id,
        "--review",
        rev_path.to_str().unwrap(),
        "--format",
        "json",
    ]);
    assert_eq!(out.status.code(), Some(0));
    let json_report: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(json_report["summary"]["result"], "PASS");
    assert!(json_report["external_ref"].is_null());
}

#[test]
fn test_scoped_paths_isolate_parallel_session_changes_across_begin_collect_and_check() {
    let env = TestEnv::new("scoped_parallel", true);

    // Another session already has uncommitted and untracked changes outside our scope
    fs::write(env.repo.join("other.txt"), "parallel session edit\n").unwrap();
    fs::write(env.repo.join("other_untracked.txt"), "parallel untracked\n").unwrap();

    let inst_path = env.write_input("instruction.md", "app.txtを更新しplanned_new.txtを追加する");
    let exp_path = env.write_input(
        "expected.json",
        &serde_json::to_string_pretty(&default_expected()).unwrap(),
    );

    let begin_out = env.fidel(&[
        "begin",
        "--instruction",
        inst_path.to_str().unwrap(),
        "--expected",
        exp_path.to_str().unwrap(),
        "--path",
        "app.txt",
        "--path",
        "planned_new.txt",
        "--session",
        "session-a",
    ]);
    assert_eq!(
        begin_out.status.code(),
        Some(0),
        "scoped begin should ignore dirty files outside --path: {}",
        String::from_utf8_lossy(&begin_out.stderr)
    );
    let work_id = String::from_utf8_lossy(&begin_out.stdout)
        .trim()
        .to_string();

    // Implementer edits only scoped files while another session keeps mutating & committing elsewhere
    fs::write(env.repo.join("app.txt"), "line1\nline2-scoped\n").unwrap();
    fs::write(env.repo.join("planned_new.txt"), "new scoped file\n").unwrap();

    fs::write(env.repo.join("other.txt"), "parallel edit 2\n").unwrap();
    fs::write(env.repo.join("other_committed.txt"), "parallel commit\n").unwrap();
    run_git(&env.repo, &["add", "other_committed.txt"]);
    run_git(&env.repo, &["commit", "-m", "parallel session commit"]);

    let snap = env.collect_json(&work_id, &[]);
    let diffs = snap["diffs"].as_array().unwrap();
    let diff_paths: Vec<&str> = diffs.iter().map(|d| d["path"].as_str().unwrap()).collect();
    assert_eq!(diff_paths, vec!["app.txt", "planned_new.txt"]);

    // Another session mutates out-of-scope files AFTER collect — check must NOT become stale
    fs::write(env.repo.join("other.txt"), "parallel edit after collect\n").unwrap();
    fs::write(env.repo.join("other_after.txt"), "after collect\n").unwrap();

    let diff_ids: Vec<&str> = diffs.iter().map(|d| d["id"].as_str().unwrap()).collect();
    let review = json!({
        "snapshot": snap["snapshot_hash"],
        "reviewer_session": "session-b",
        "expected": [
            {
                "id": "E-001",
                "verdict": "satisfied",
                "actual_ids": ["A-001"],
                "reason": "スコープ内変更を確認"
            }
        ],
        "actual": [
            {
                "id": "A-001",
                "description": "app.txtとplanned_new.txtを更新",
                "evidence": diff_ids,
                "expected_ids": ["E-001"],
                "basis": "E-001",
                "verdict": "authorized"
            }
        ],
        "proposals": [],
        "findings": []
    });
    let rev_path = env.write_input(
        "review.json",
        &serde_json::to_string_pretty(&review).unwrap(),
    );
    let pass_out = env.fidel(&[
        "check",
        "--work",
        &work_id,
        "--review",
        rev_path.to_str().unwrap(),
        "--format",
        "json",
    ]);
    assert_eq!(
        pass_out.status.code(),
        Some(0),
        "out-of-scope edits after collect must not invalidate check: {}",
        String::from_utf8_lossy(&pass_out.stdout)
    );
    let pass_report: Value = serde_json::from_slice(&pass_out.stdout).unwrap();
    assert_eq!(pass_report["summary"]["result"], "PASS");

    // Mutating an IN-SCOPE file after collect must still fail as stale
    fs::write(env.repo.join("app.txt"), "line1\nline2-tampered\n").unwrap();
    let stale_out = env.fidel(&[
        "check",
        "--work",
        &work_id,
        "--review",
        rev_path.to_str().unwrap(),
        "--format",
        "json",
    ]);
    assert_eq!(stale_out.status.code(), Some(1));
    let stale_report: Value = serde_json::from_slice(&stale_out.stdout).unwrap();
    assert_eq!(stale_report["summary"]["result"], "FAIL");
    assert!(stale_report["findings"]
        .as_array()
        .unwrap()
        .iter()
        .any(|f| f["issue"].as_str().unwrap().contains("失効")));
}

#[test]
fn test_scoped_begin_rejects_dirty_in_scope_and_outside_repo_paths() {
    let env = TestEnv::new("scoped_reject", true);
    fs::write(env.repo.join("app.txt"), "dirty inside scope\n").unwrap();

    let inst_path = env.write_input("instruction.md", "テスト");
    let exp_path = env.write_input(
        "expected.json",
        &serde_json::to_string_pretty(&default_expected()).unwrap(),
    );

    let dirty_in_scope = env.fidel(&[
        "begin",
        "--instruction",
        inst_path.to_str().unwrap(),
        "--expected",
        exp_path.to_str().unwrap(),
        "--path",
        "app.txt",
        "--session",
        "session-a",
    ]);
    assert_eq!(dirty_in_scope.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&dirty_in_scope.stderr).contains("app.txt"));

    let outside = env.fidel(&[
        "begin",
        "--instruction",
        inst_path.to_str().unwrap(),
        "--expected",
        exp_path.to_str().unwrap(),
        "--path",
        "../outside.txt",
        "--session",
        "session-a",
    ]);
    assert_eq!(outside.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&outside.stderr).contains("outside the git repository"));
}

#[test]
fn test_subcommand_help_is_specific_and_path_command_prints_work_file() {
    let env = TestEnv::new("help_and_path", true);

    for (sub, marker) in [
        ("begin", "FIDEL begin"),
        ("collect", "FIDEL collect"),
        ("check", "FIDEL check"),
        ("path", "FIDEL path"),
    ] {
        let out = env.fidel(&[sub, "--help"]);
        assert_eq!(out.status.code(), Some(0));
        let text = String::from_utf8_lossy(&out.stdout);
        assert!(text.contains(marker), "{sub} --help output was:\n{text}");
    }

    let root_out = env.fidel(&["path"]);
    assert_eq!(root_out.status.code(), Some(0));
    let expected_dir = env.fidel_data_dir().to_string_lossy().replace('\\', "/");
    assert_eq!(
        String::from_utf8_lossy(&root_out.stdout).trim(),
        expected_dir
    );

    let work_id = env.begin_default("パス確認", default_expected(), Some("session-a"));
    let file_out = env.fidel(&["path", "--work", &work_id]);
    assert_eq!(file_out.status.code(), Some(0));
    let expected_file = env.work_file(&work_id).to_string_lossy().replace('\\', "/");
    assert_eq!(
        String::from_utf8_lossy(&file_out.stdout).trim(),
        expected_file
    );
}

#[test]
fn test_amend_adds_and_supersedes_requirements_mid_work_without_losing_baseline() {
    let env = TestEnv::new("amend_mid_work", true);
    fs::write(env.repo.join("extra.txt"), "extra baseline\n").unwrap();
    run_git(&env.repo, &["add", "extra.txt"]);
    run_git(&env.repo, &["commit", "-m", "add extra.txt"]);

    let inst_path = env.write_input("instruction.md", "app.txtを更新する");
    let exp_path = env.write_input(
        "expected.json",
        &serde_json::to_string_pretty(&default_expected()).unwrap(),
    );
    let begin_out = env.fidel(&[
        "begin",
        "--instruction",
        inst_path.to_str().unwrap(),
        "--expected",
        exp_path.to_str().unwrap(),
        "--path",
        "app.txt",
        "--session",
        "session-a",
    ]);
    assert_eq!(begin_out.status.code(), Some(0));
    let work_id = String::from_utf8_lossy(&begin_out.stdout)
        .trim()
        .to_string();

    // Implementer starts editing app.txt (worktree is now dirty!)
    fs::write(env.repo.join("app.txt"), "line1\nline2-v1\n").unwrap();
    let _snap1 = env.collect_json(&work_id, &[]);

    // Mid-work, user changes E-001 and adds extra.txt update!
    let amend_inst = env.write_input(
        "amend-1.md",
        "追加指示: app.txtはline2-v2にし、extra.txtも更新してください",
    );
    let amend_exp = env.write_input(
        "amend-1-expected.json",
        &serde_json::to_string_pretty(&json!({
            "items": [
                {
                    "id": "E-002",
                    "description": "app.txtをline2-v2へ更新する",
                    "basis": "amend-1.md",
                    "verification": "diff確認"
                },
                {
                    "id": "E-003",
                    "description": "extra.txtを更新する",
                    "basis": "amend-1.md",
                    "verification": "diff確認"
                }
            ]
        }))
        .unwrap(),
    );
    let amend_out = env.fidel(&[
        "amend",
        "--work",
        &work_id,
        "--instruction",
        amend_inst.to_str().unwrap(),
        "--expected",
        amend_exp.to_str().unwrap(),
        "--supersede",
        "E-001",
        "--path",
        "extra.txt",
    ]);
    assert_eq!(
        amend_out.status.code(),
        Some(0),
        "amend failed: {}",
        String::from_utf8_lossy(&amend_out.stderr)
    );
    let amend_json: Value = serde_json::from_slice(&amend_out.stdout).unwrap();
    assert_eq!(amend_json["amendment_id"], "AMD-001");
    assert_eq!(amend_json["active_expected"], 2);

    // Original instruction and E-001 remain preserved verbatim; old snapshot was invalidated
    let bundle_after_amend: Value =
        serde_json::from_str(&fs::read_to_string(env.work_file(&work_id)).unwrap()).unwrap();
    assert_eq!(
        bundle_after_amend["work"]["instruction"],
        "app.txtを更新する"
    );
    assert_eq!(
        bundle_after_amend["work"]["expected"]["items"][0]["id"],
        "E-001"
    );
    assert!(bundle_after_amend["snapshot"].is_null());

    // Implementer completes amended changes
    fs::write(env.repo.join("app.txt"), "line1\nline2-v2\n").unwrap();
    fs::write(env.repo.join("extra.txt"), "extra updated\n").unwrap();
    let snap2 = env.collect_json(&work_id, &[]);
    let diffs = snap2["diffs"].as_array().unwrap();
    assert_eq!(diffs.len(), 2);

    let review = json!({
        "snapshot": snap2["snapshot_hash"],
        "reviewer_session": "session-b",
        "expected": [
            {"id": "E-002", "verdict": "satisfied", "actual_ids": ["A-001"], "reason": "amend-1.md確認"},
            {"id": "E-003", "verdict": "satisfied", "actual_ids": ["A-002"], "reason": "amend-1.md確認"}
        ],
        "actual": [
            {"id": "A-001", "description": "app.txt更新", "evidence": [diffs[0]["id"]], "expected_ids": ["E-002"], "basis": "E-002", "verdict": "authorized"},
            {"id": "A-002", "description": "extra.txt更新", "evidence": [diffs[1]["id"]], "expected_ids": ["E-003"], "basis": "E-003", "verdict": "authorized"}
        ],
        "proposals": [],
        "findings": []
    });
    let rev_path = env.write_input(
        "review.json",
        &serde_json::to_string_pretty(&review).unwrap(),
    );
    let check_out = env.fidel(&[
        "check",
        "--work",
        &work_id,
        "--review",
        rev_path.to_str().unwrap(),
    ]);
    assert_eq!(
        check_out.status.code(),
        Some(0),
        "amended check failed:\n{}",
        String::from_utf8_lossy(&check_out.stdout)
    );
    let md = String::from_utf8_lossy(&check_out.stdout);
    assert!(md.contains("## Amendments"), "{md}");
    assert!(md.contains("### AMD-001"), "{md}");
    assert!(md.contains("SUPERSEDED (AMD-001)"), "{md}");
}

#[test]
fn test_amend_rejects_duplicate_ids_unknown_supersede_and_scope_narrowing() {
    let env = TestEnv::new("amend_guards", true);
    let work_id = env.begin_default("初期指示", default_expected(), Some("session-a"));
    let amend_inst = env.write_input("amend.md", "追加指示");

    // 1. Duplicate ID E-001 must be rejected
    let dup_exp = env.write_input(
        "dup.json",
        &serde_json::to_string_pretty(&default_expected()).unwrap(),
    );
    let dup_out = env.fidel(&[
        "amend",
        "--work",
        &work_id,
        "--instruction",
        amend_inst.to_str().unwrap(),
        "--expected",
        dup_exp.to_str().unwrap(),
    ]);
    assert_eq!(dup_out.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&dup_out.stderr).contains("already exists"));

    // 2. Unknown --supersede ID must be rejected
    let bad_sup = env.fidel(&[
        "amend",
        "--work",
        &work_id,
        "--instruction",
        amend_inst.to_str().unwrap(),
        "--supersede",
        "E-999",
    ]);
    assert_eq!(bad_sup.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&bad_sup.stderr).contains("not an active Expected ID"));

    // 3. Adding --path to a whole-repo work (scope narrowing loophole) must be rejected
    let narrow = env.fidel(&[
        "amend",
        "--work",
        &work_id,
        "--instruction",
        amend_inst.to_str().unwrap(),
        "--path",
        "app.txt",
    ]);
    assert_eq!(narrow.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&narrow.stderr).contains("narrow verification scope"));

    // 4. `amend --help` shows dedicated help
    let help = env.fidel(&["amend", "--help"]);
    assert_eq!(help.status.code(), Some(0));
    assert!(String::from_utf8_lossy(&help.stdout).contains("FIDEL amend"));
}

#[test]
fn test_required_delta_reports_only_missing_excess_and_keep_satisfied() {
    let env = TestEnv::new("required_delta", true);
    let expected = json!({
        "items": [
            {
                "id": "E-001",
                "description": "app.txtの2行目を更新する",
                "basis": "指示原本1",
                "verification": "app.txtの差分を確認"
            },
            {
                "id": "E-002",
                "description": "READMEを作成する",
                "basis": "指示原本2",
                "verification": "README.mdの存在を確認"
            }
        ]
    });
    let work_id = env.begin_default(
        "app.txtを更新しREADMEを作成する",
        expected,
        Some("session-a"),
    );

    // Satisfy E-001, omit E-002 (missing), add unrequested extra.txt (excess)
    fs::write(env.repo.join("app.txt"), "line1\nline2-ok\n").unwrap();
    fs::write(env.repo.join("extra.txt"), "unrequested feature\n").unwrap();

    let snap = env.collect_json(&work_id, &[]);
    let diffs = snap["diffs"].as_array().unwrap();
    let app_diff = diffs.iter().find(|d| d["path"] == "app.txt").unwrap()["id"]
        .as_str()
        .unwrap();
    let extra_diff = diffs.iter().find(|d| d["path"] == "extra.txt").unwrap()["id"]
        .as_str()
        .unwrap();

    let review = json!({
        "snapshot": snap["snapshot_hash"],
        "reviewer_session": "session-b",
        "expected": [
            {"id": "E-001", "verdict": "satisfied", "actual_ids": ["A-001"], "reason": "ok"},
            {"id": "E-002", "verdict": "missing", "actual_ids": [], "reason": "README.mdが未作成"}
        ],
        "actual": [
            {
                "id": "A-001",
                "description": "app.txtの2行目を更新",
                "evidence": [app_diff],
                "expected_ids": ["E-001"],
                "basis": "E-001",
                "verdict": "authorized"
            },
            {
                "id": "A-002",
                "description": "未承認のextra.txtを追加",
                "evidence": [extra_diff],
                "expected_ids": [],
                "basis": null,
                "verdict": "unauthorized"
            }
        ],
        "proposals": [],
        "findings": []
    });
    let rev_path = env.write_input(
        "review-delta.json",
        &serde_json::to_string_pretty(&review).unwrap(),
    );

    // 1. --format delta prints ONLY missing / excess / keep_satisfied (no Comparison table)
    let delta_out = env.fidel(&[
        "check",
        "--work",
        &work_id,
        "--review",
        rev_path.to_str().unwrap(),
        "--format",
        "delta",
    ]);
    assert_eq!(delta_out.status.code(), Some(1));
    let delta_md = String::from_utf8_lossy(&delta_out.stdout);
    assert!(delta_md.contains("# FIDEL Delta (FAIL / attempt 1)"), "{delta_md}");
    assert!(delta_md.contains("### 不足（追加が必要）"), "{delta_md}");
    assert!(delta_md.contains("`E-002`: READMEを作成する"), "{delta_md}");
    assert!(
        delta_md.contains("### 過剰（削除・Proposal分離・または amend が必要）"),
        "{delta_md}"
    );
    assert!(
        delta_md.contains(&format!("extra.txt ({extra_diff})")),
        "{delta_md}"
    );
    assert!(delta_md.contains("### 充足済み（変更不要）"), "{delta_md}");
    assert!(delta_md.contains("- E-001"), "{delta_md}");
    assert!(!delta_md.contains("## Comparison"), "{delta_md}");

    // 2. --format json includes structured delta object
    let json_out = env.fidel(&[
        "check",
        "--work",
        &work_id,
        "--review",
        rev_path.to_str().unwrap(),
        "--format",
        "json",
    ]);
    assert_eq!(json_out.status.code(), Some(1));
    let parsed: Value = serde_json::from_slice(&json_out.stdout).unwrap();
    assert_eq!(parsed["delta"]["missing"].as_array().unwrap().len(), 1);
    assert_eq!(parsed["delta"]["missing"][0]["id"], "E-002");
    assert_eq!(parsed["delta"]["excess"].as_array().unwrap().len(), 1);
    assert_eq!(parsed["delta"]["excess"][0]["id"], "A-002");
    assert_eq!(
        parsed["delta"]["excess"][0]["files"][0],
        format!("extra.txt ({extra_diff})")
    );
    assert_eq!(parsed["delta"]["keep_satisfied"], json!(["E-001"]));

    // 3. Full markdown report also leads with ## Required Delta on FAIL
    let md_out = env.fidel(&[
        "check",
        "--work",
        &work_id,
        "--review",
        rev_path.to_str().unwrap(),
    ]);
    assert_eq!(md_out.status.code(), Some(1));
    let full_md = String::from_utf8_lossy(&md_out.stdout);
    assert!(full_md.contains("## Required Delta"), "{full_md}");
    assert!(full_md.contains("## Comparison"), "{full_md}");

    // 4. --format html renders standalone comparison table UI
    let html_out = env.fidel(&[
        "check",
        "--work",
        &work_id,
        "--review",
        rev_path.to_str().unwrap(),
        "--format",
        "html",
    ]);
    assert_eq!(html_out.status.code(), Some(1));
    let html = String::from_utf8_lossy(&html_out.stdout);
    assert!(html.contains("<table>"), "{html}");
    assert!(html.contains("FIDEL Report"), "{html}");
    assert!(html.contains("extra.txt"), "{html}");
}

#[test]
fn test_loop_guard_superseded_strictness_and_structural_error_delta() {
    let env = TestEnv::new("loop_and_guards", true);

    // 1. Empty instruction file is rejected at begin
    let empty_inst = env.write_input("empty.md", "   \n");
    let exp_path = env.write_input(
        "exp.json",
        &serde_json::to_string_pretty(&default_expected()).unwrap(),
    );
    let empty_out = env.fidel(&[
        "begin",
        "--instruction",
        empty_inst.to_str().unwrap(),
        "--expected",
        exp_path.to_str().unwrap(),
        "--session",
        "session-a",
    ]);
    assert_eq!(empty_out.status.code(), Some(2));

    // 2. Repeated identical delta across 2 snapshots triggers mechanical escalation banner
    let work_id = env.begin_default("app.txtを更新する", default_expected(), Some("session-a"));
    fs::write(env.repo.join("app.txt"), "line1\nattempt1\n").unwrap();
    let snap1 = env.collect_json(&work_id, &[]);
    let rev1 = json!({
        "snapshot": snap1["snapshot_hash"],
        "reviewer_session": "session-b",
        "expected": [{"id": "E-001", "verdict": "missing", "actual_ids": [], "reason": "条件未達"}],
        "actual": [{
            "id": "A-001",
            "description": "不十分な更新",
            "evidence": [snap1["diffs"][0]["id"]],
            "expected_ids": ["E-001"],
            "basis": "E-001",
            "verdict": "authorized"
        }],
        "proposals": [],
        "findings": []
    });
    let r1 = env.write_input("r1.json", &serde_json::to_string_pretty(&rev1).unwrap());
    let out1 = env.fidel(&[
        "check",
        "--work",
        &work_id,
        "--review",
        r1.to_str().unwrap(),
        "--format",
        "delta",
    ]);
    assert_eq!(out1.status.code(), Some(1));
    assert!(!String::from_utf8_lossy(&out1.stdout).contains("停止・人間確認が必要"));

    // Second collect with different file content -> same missing E-001 delta -> escalation notice!
    fs::write(env.repo.join("app.txt"), "line1\nattempt2\n").unwrap();
    let snap2 = env.collect_json(&work_id, &[]);
    let rev2 = json!({
        "snapshot": snap2["snapshot_hash"],
        "reviewer_session": "session-b",
        "expected": [{"id": "E-001", "verdict": "missing", "actual_ids": [], "reason": "依然未達"}],
        "actual": [{
            "id": "A-001",
            "description": "依然不十分",
            "evidence": [snap2["diffs"][0]["id"]],
            "expected_ids": ["E-001"],
            "basis": "E-001",
            "verdict": "authorized"
        }],
        "proposals": [],
        "findings": []
    });
    let r2 = env.write_input("r2.json", &serde_json::to_string_pretty(&rev2).unwrap());
    let out2 = env.fidel(&[
        "check",
        "--work",
        &work_id,
        "--review",
        r2.to_str().unwrap(),
        "--format",
        "delta",
    ]);
    assert_eq!(out2.status.code(), Some(1));
    let delta2 = String::from_utf8_lossy(&out2.stdout);
    assert!(delta2.contains("停止・人間確認が必要"), "{delta2}");
    assert!(delta2.contains("同一の差分が再発"), "{delta2}");

    // 3. Structural error (unlinked authorized actual) MUST appear in --format delta (never falsely PASS)
    let rev_bad = json!({
        "snapshot": snap2["snapshot_hash"],
        "reviewer_session": "session-b",
        "expected": [{"id": "E-001", "verdict": "satisfied", "actual_ids": [], "reason": "ok"}],
        "actual": [{
            "id": "A-001",
            "description": "紐づけ無しActual",
            "evidence": [snap2["diffs"][0]["id"]],
            "expected_ids": [],
            "basis": "none",
            "verdict": "authorized"
        }],
        "proposals": [],
        "findings": []
    });
    let rbad = env.write_input(
        "rbad.json",
        &serde_json::to_string_pretty(&rev_bad).unwrap(),
    );
    let out_bad = env.fidel(&[
        "check",
        "--work",
        &work_id,
        "--review",
        rbad.to_str().unwrap(),
        "--format",
        "delta",
    ]);
    assert_eq!(out_bad.status.code(), Some(1));
    let delta_bad = String::from_utf8_lossy(&out_bad.stdout);
    assert!(!delta_bad.contains("（PASS）"), "{delta_bad}");
    assert!(
        delta_bad.contains("有効なExpectedと紐づいていません"),
        "{delta_bad}"
    );
}

#[test]
fn test_show_compact_since_last_diff_filter_and_test_notes() {
    let env = TestEnv::new("show_compact", true);
    let work_id = env.begin_default("2ファイルを更新する", default_expected(), Some("session-a"));

    fs::write(env.repo.join("app.txt"), "line1\nupdated-a\n").unwrap();
    fs::write(env.repo.join("extra.txt"), "initial-extra\n").unwrap();

    // First collect with --test-note
    let c1 = env.fidel(&[
        "collect",
        "--work",
        &work_id,
        "--test-note",
        "cargo test: 26 passed, 0 failed",
    ]);
    assert!(c1.status.success(), "{}", String::from_utf8_lossy(&c1.stderr));

    // fidel show --compact renders unescaped diffs + test_notes and is smaller than raw JSON bundle
    let show1 = env.fidel(&["show", "--work", &work_id, "--compact"]);
    assert!(show1.status.success(), "{}", String::from_utf8_lossy(&show1.stderr));
    let out1 = String::from_utf8_lossy(&show1.stdout);
    assert!(out1.contains("test_notes:\n- cargo test: 26 passed, 0 failed"), "{out1}");
    assert!(out1.contains("## Instruction"), "{out1}");
    assert!(out1.contains("## Expected"), "{out1}");
    assert!(out1.contains("updated-a"), "{out1}");
    assert!(out1.contains("initial-extra"), "{out1}");
    let path_out = env.fidel(&["path", "--work", &work_id]);
    assert!(path_out.status.success());
    let bundle_path = String::from_utf8_lossy(&path_out.stdout).trim().to_string();
    let bundle_bytes = fs::read(&bundle_path).unwrap().len();
    assert!(show1.stdout.len() < bundle_bytes, "compact={} bundle={}", show1.stdout.len(), bundle_bytes);

    // --diff D-001 limits output to D-001 only
    let show_one = env.fidel(&["show", "--work", &work_id, "--diff", "D-001"]);
    assert!(show_one.status.success());
    let out_one = String::from_utf8_lossy(&show_one.stdout);
    assert!(out_one.contains("### D-001"), "{out_one}");
    assert!(!out_one.contains("### D-002"), "{out_one}");

    // Modify only extra.txt and re-collect -> --since-last shows unchanged 1-liner for app.txt and full diff only for extra.txt
    fs::write(env.repo.join("extra.txt"), "updated-extra\n").unwrap();
    let c2 = env.fidel(&["collect", "--work", &work_id]);
    assert!(c2.status.success());

    let show_delta = env.fidel(&["show", "--work", &work_id, "--since-last"]);
    assert!(show_delta.status.success());
    let out_delta = String::from_utf8_lossy(&show_delta.stdout);
    assert!(out_delta.contains("[unchanged] app.txt"), "{out_delta}");
    assert!(!out_delta.contains("+updated-a"), "{out_delta}");
    assert!(out_delta.contains("[changed] extra.txt"), "{out_delta}");
    assert!(out_delta.contains("+updated-extra"), "{out_delta}");
    assert!(show_delta.stdout.len() < show1.stdout.len());
}

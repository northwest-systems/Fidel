use crate::model::{
    ActualVerdict, ComparisonRow, DeltaItem, DiffEntry, ExpectedVerdict, FindingEntry, ReportData,
    ReportDelta, ReportFinding, ReportSummary, ReviewActualItem, ReviewExpectedItem, ReviewFile,
    SnapshotRecord, WorkRecord,
};
use std::collections::{BTreeMap, BTreeSet};

fn resolve_diff_files(evidence: &[String], diff_map: &BTreeMap<&str, &DiffEntry>) -> Vec<String> {
    let mut files = Vec::new();
    for did in evidence {
        let label = match diff_map.get(did.as_str()) {
            Some(d) => format!("{} ({})", d.path, d.id),
            None => did.clone(),
        };
        if !files.contains(&label) {
            files.push(label);
        }
    }
    files
}

pub fn evaluate_review(
    work: &WorkRecord,
    saved_snapshot: &SnapshotRecord,
    live_snapshot: &SnapshotRecord,
    review: &ReviewFile,
) -> (ReportData, bool) {
    let mut findings: Vec<ReportFinding> = Vec::new();
    let mut delta = ReportDelta::default();
    let mut passed = true;

    let mut satisfied_count: usize = 0;
    let mut missing_count: usize = 0;
    let mut unauthorized_count: usize = 0;
    let mut unverified_count: usize = 0;

    // 1. Session separation checks (Section 5.3, 11, 17)
    let impl_session = work
        .implementer_session
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let rev_session = review
        .reviewer_session
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());

    match (impl_session, rev_session) {
        (None, None) => {
            passed = false;
            unverified_count += 1;
            let f = ReportFinding {
                issue: "ImplementerおよびReviewerのセッション識別情報が欠落しています".to_string(),
                basis: "独立セッションによる検証が必須".to_string(),
                target: "work / review".to_string(),
                action: "Implementerと独立したReviewerの異なるセッション識別子を記録して再検証する"
                    .to_string(),
            };
            delta.unresolved.push(DeltaItem {
                id: "SESSION".to_string(),
                summary: f.issue.clone(),
                files: Vec::new(),
                reason: f.basis.clone(),
                action: f.action.clone(),
            });
            findings.push(f);
        }
        (None, Some(_)) => {
            passed = false;
            unverified_count += 1;
            let f = ReportFinding {
                issue: "Implementerのセッション識別情報が欠落しています".to_string(),
                basis: "独立セッションの比較にImplementerのセッション識別情報が必要".to_string(),
                target: "work.implementer_session".to_string(),
                action: "fidel begin時に--sessionでImplementerセッション識別子を指定する"
                    .to_string(),
            };
            delta.unresolved.push(DeltaItem {
                id: "SESSION".to_string(),
                summary: f.issue.clone(),
                files: Vec::new(),
                reason: f.basis.clone(),
                action: f.action.clone(),
            });
            findings.push(f);
        }
        (Some(_), None) => {
            passed = false;
            unverified_count += 1;
            let f = ReportFinding {
                issue: "Reviewerのセッション識別情報が欠落しています".to_string(),
                basis: "独立したReviewerの検証結果が必須".to_string(),
                target: "review.reviewer_session".to_string(),
                action: "独立したReviewerセッションで検証を実施しreviewer_sessionを記録する"
                    .to_string(),
            };
            delta.unresolved.push(DeltaItem {
                id: "SESSION".to_string(),
                summary: f.issue.clone(),
                files: Vec::new(),
                reason: f.basis.clone(),
                action: f.action.clone(),
            });
            findings.push(f);
        }
        (Some(imp), Some(rev)) => {
            if imp == rev {
                passed = false;
                unverified_count += 1;
                let f = ReportFinding {
                    issue: format!("ImplementerとReviewerのセッション識別子が同一です ({imp})"),
                    basis: "同一セッションでの自己レビューは禁止".to_string(),
                    target: "work / review".to_string(),
                    action: "Implementerとは別の独立したReviewerセッションで再検証する".to_string(),
                };
                delta.unresolved.push(DeltaItem {
                    id: "SESSION".to_string(),
                    summary: f.issue.clone(),
                    files: Vec::new(),
                    reason: f.basis.clone(),
                    action: f.action.clone(),
                });
                findings.push(f);
            }
        }
    }

    // 2. Snapshot hash and post-verification tampering checks (Section 6.3, 10, 17)
    if review.snapshot != saved_snapshot.snapshot_hash {
        passed = false;
        unverified_count += 1;
        let f = ReportFinding {
            issue: "review.jsonのsnapshotハッシュがcollect時のスナップショットと一致しません"
                .to_string(),
            basis: format!(
                "expected={}, review={}",
                saved_snapshot.snapshot_hash, review.snapshot
            ),
            target: "review.snapshot".to_string(),
            action: "最新のsnapshotを対象に独立レビューを再実施する".to_string(),
        };
        delta.unresolved.push(DeltaItem {
            id: "SNAPSHOT".to_string(),
            summary: f.issue.clone(),
            files: Vec::new(),
            reason: f.basis.clone(),
            action: f.action.clone(),
        });
        findings.push(f);
    }

    if live_snapshot.snapshot_hash != saved_snapshot.snapshot_hash {
        passed = false;
        unverified_count += 1;
        let f = ReportFinding {
            issue: "検証後に成果物が変更されています（検証結果が失効しました）".to_string(),
            basis: format!(
                "collected={}, current={}",
                saved_snapshot.snapshot_hash, live_snapshot.snapshot_hash
            ),
            target: work.baseline.workdir.clone(),
            action: "fidel collectを再実行し、更新された成果物に対して独立レビューを再実施する"
                .to_string(),
        };
        delta.unresolved.push(DeltaItem {
            id: "STALE".to_string(),
            summary: f.issue.clone(),
            files: Vec::new(),
            reason: f.basis.clone(),
            action: f.action.clone(),
        });
        findings.push(f);
    }

    // 3. Build reference lookup tables (including append-only amendments)
    let all_expected = work.all_expected_items();
    let superseded_map = work.superseded_map();
    let active_expected = work.active_expected_items();
    let active_expected_ids: BTreeSet<&str> = active_expected
        .iter()
        .map(|item| item.id.as_str())
        .collect();

    let expected_map: BTreeMap<&str, _> = all_expected
        .iter()
        .map(|item| (item.id.as_str(), *item))
        .collect();

    let diff_map: BTreeMap<&str, _> = saved_snapshot
        .diffs
        .iter()
        .map(|d| (d.id.as_str(), d))
        .collect();

    let mut actual_map: BTreeMap<&str, &ReviewActualItem> = BTreeMap::new();
    for item in &review.actual {
        if item.id.trim().is_empty() {
            passed = false;
            unverified_count += 1;
            let f = ReportFinding {
                issue: "review.jsonのactualに空のIDが含まれています".to_string(),
                basis: "全Actual項目には一意なIDが必要".to_string(),
                target: "review.json (actual)".to_string(),
                action: "有効な一意のActual IDを付与する".to_string(),
            };
            delta.unresolved.push(DeltaItem {
                id: "SCHEMA".to_string(),
                summary: f.issue.clone(),
                files: Vec::new(),
                reason: f.basis.clone(),
                action: f.action.clone(),
            });
            findings.push(f);
            continue;
        }
        if actual_map.insert(item.id.as_str(), item).is_some() {
            passed = false;
            unverified_count += 1;
            let f = ReportFinding {
                issue: format!("review.jsonのactualに重複IDが含まれています: {}", item.id),
                basis: "Actual IDは一意である必要がある".to_string(),
                target: format!("review.json (actual: {})", item.id),
                action: "重複するActual IDを修正する".to_string(),
            };
            delta.unresolved.push(DeltaItem {
                id: item.id.clone(),
                summary: f.issue.clone(),
                files: Vec::new(),
                reason: f.basis.clone(),
                action: f.action.clone(),
            });
            findings.push(f);
        }
    }

    // 4. Validate review.expected entries & reference IDs
    let mut reviewed_expected_map: BTreeMap<&str, &ReviewExpectedItem> = BTreeMap::new();
    let mut active_linked_actual_ids: BTreeSet<&str> = BTreeSet::new();
    let mut unauthorized_expected_actual_ids: BTreeSet<&str> = BTreeSet::new();
    for re in &review.expected {
        if !expected_map.contains_key(re.id.as_str()) {
            passed = false;
            unverified_count += 1;
            let f = ReportFinding {
                issue: format!("不正なExpected参照IDが含まれています: {}", re.id),
                basis: "保存済みworkに存在しないExpected IDは参照できない".to_string(),
                target: format!("review.expected ({})", re.id),
                action: "保存済みworkの想定実装項目IDと一致させる".to_string(),
            };
            delta.unresolved.push(DeltaItem {
                id: re.id.clone(),
                summary: f.issue.clone(),
                files: Vec::new(),
                reason: f.basis.clone(),
                action: f.action.clone(),
            });
            findings.push(f);
            continue;
        }

        if reviewed_expected_map.insert(re.id.as_str(), re).is_some() {
            passed = false;
            unverified_count += 1;
            let f = ReportFinding {
                issue: format!("review.jsonのexpectedに重複IDが含まれています: {}", re.id),
                basis: "各Expected項目は1回のみ判定する".to_string(),
                target: format!("review.json (expected: {})", re.id),
                action: "重複するExpected判定を解消する".to_string(),
            };
            delta.unresolved.push(DeltaItem {
                id: re.id.clone(),
                summary: f.issue.clone(),
                files: Vec::new(),
                reason: f.basis.clone(),
                action: f.action.clone(),
            });
            findings.push(f);
            continue;
        }

        for aid in &re.actual_ids {
            if !actual_map.contains_key(aid.as_str()) {
                passed = false;
                unverified_count += 1;
                let f = ReportFinding {
                    issue: format!(
                        "Expected '{}' が存在しないActual ID '{}' を参照しています",
                        re.id, aid
                    ),
                    basis: "review.jsonのactualに存在しないIDは参照できない".to_string(),
                    target: format!("review.json (expected: {})", re.id),
                    action: "存在するActual IDへ修正する".to_string(),
                };
                delta.unresolved.push(DeltaItem {
                    id: re.id.clone(),
                    summary: f.issue.clone(),
                    files: Vec::new(),
                    reason: f.basis.clone(),
                    action: f.action.clone(),
                });
                findings.push(f);
            }
        }

        // Superseded Expected items may only be flagged `unauthorized` (Reviewer veto on bogus amendments);
        // marking a superseded item as satisfied/missing/uncertain is invalid and must not inflate summary counts.
        if let Some(amd_id) = superseded_map.get(re.id.as_str()) {
            if re.verdict != ExpectedVerdict::Unauthorized {
                passed = false;
                unverified_count += 1;
                let f = ReportFinding {
                    issue: format!(
                        "廃止済みExpected項目 '{}' ({amd_id}) に不要な判定 ({:?}) が含まれています",
                        re.id, re.verdict
                    ),
                    basis: "superseded項目は有効なExpected判定対象外（改訂自体を否認する場合のみunauthorized）"
                        .to_string(),
                    target: format!("review.expected ({})", re.id),
                    action: "有効なExpected項目のみをreview.expectedで判定する".to_string(),
                };
                delta.unresolved.push(DeltaItem {
                    id: re.id.clone(),
                    summary: f.issue.clone(),
                    files: Vec::new(),
                    reason: f.basis.clone(),
                    action: f.action.clone(),
                });
                findings.push(f);
                continue;
            }
        } else {
            for aid in &re.actual_ids {
                if actual_map.contains_key(aid.as_str()) {
                    active_linked_actual_ids.insert(aid.as_str());
                }
            }
        }

        let exp_item = expected_map.get(re.id.as_str()).copied();
        match re.verdict {
            ExpectedVerdict::Satisfied => {
                satisfied_count += 1;
                delta.keep_satisfied.push(re.id.clone());
            }
            ExpectedVerdict::Missing => {
                passed = false;
                missing_count += 1;
                let basis = exp_item.map(|e| e.basis.clone()).unwrap_or_default();
                let desc = exp_item
                    .map(|e| e.description.clone())
                    .unwrap_or_else(|| re.id.clone());
                let action = exp_item
                    .filter(|e| !e.verification.trim().is_empty())
                    .map(|e| format!("{} を満たす最小限の変更のみ追加する", e.verification))
                    .unwrap_or_else(|| "指示された要求のみ最小限で追加実装する".to_string());
                let reason = if re.reason.trim().is_empty() {
                    "未実装".to_string()
                } else {
                    re.reason.clone()
                };
                delta.missing.push(DeltaItem {
                    id: re.id.clone(),
                    summary: desc,
                    files: Vec::new(),
                    reason: reason.clone(),
                    action: action.clone(),
                });
                findings.push(ReportFinding {
                    issue: format!("想定実装項目が未実装です: {} ({})", re.id, reason),
                    basis,
                    target: re.id.clone(),
                    action,
                });
            }
            ExpectedVerdict::Unauthorized => {
                passed = false;
                unauthorized_count += 1;
                let basis = exp_item.map(|e| e.basis.clone()).unwrap_or_default();
                let desc = exp_item
                    .map(|e| e.description.clone())
                    .unwrap_or_else(|| re.id.clone());
                let mut linked_evidence = Vec::new();
                for aid in &re.actual_ids {
                    if let Some(ra) = actual_map.get(aid.as_str()) {
                        unauthorized_expected_actual_ids.insert(ra.id.as_str());
                        for did in &ra.evidence {
                            if !linked_evidence.contains(did) {
                                linked_evidence.push(did.clone());
                            }
                        }
                    }
                }
                let files = resolve_diff_files(&linked_evidence, &diff_map);
                let reason = if re.reason.trim().is_empty() {
                    "指示原本に根拠のない仕様".to_string()
                } else {
                    re.reason.clone()
                };
                let action = "未承認仕様の実装を取り除き、必要であればProposalへ分離するかユーザー承認を得る"
                    .to_string();
                delta.excess.push(DeltaItem {
                    id: re.id.clone(),
                    summary: desc,
                    files,
                    reason: reason.clone(),
                    action: action.clone(),
                });
                findings.push(ReportFinding {
                    issue: format!(
                        "想定実装項目に未承認の仕様が含まれています: {} ({})",
                        re.id, reason
                    ),
                    basis,
                    target: re.id.clone(),
                    action,
                });
            }
            ExpectedVerdict::Uncertain => {
                passed = false;
                unverified_count += 1;
                let desc = exp_item
                    .map(|e| e.description.clone())
                    .unwrap_or_else(|| re.id.clone());
                let reason = if re.reason.trim().is_empty() {
                    "uncertain".to_string()
                } else {
                    re.reason.clone()
                };
                let action = "検証根拠を明確にして再検証する".to_string();
                delta.unresolved.push(DeltaItem {
                    id: re.id.clone(),
                    summary: desc,
                    files: Vec::new(),
                    reason: reason.clone(),
                    action: action.clone(),
                });
                findings.push(ReportFinding {
                    issue: format!("想定実装項目の検証が未確定です: {} ({})", re.id, reason),
                    basis: exp_item.map(|e| e.basis.clone()).unwrap_or_default(),
                    target: re.id.clone(),
                    action,
                });
            }
        }
    }

    // Check coverage of all active Expected items (original + amended, excluding superseded)
    for exp in &active_expected {
        if !reviewed_expected_map.contains_key(exp.id.as_str()) {
            passed = false;
            unverified_count += 1;
            let action = "すべての有効な想定実装項目をreview.jsonで判定する".to_string();
            delta.unresolved.push(DeltaItem {
                id: exp.id.clone(),
                summary: format!("未判定の想定実装項目: {}", exp.description),
                files: Vec::new(),
                reason: "review.json に判定が含まれていない".to_string(),
                action: action.clone(),
            });
            findings.push(ReportFinding {
                issue: format!("想定実装項目が検証結果に含まれていません: {}", exp.id),
                basis: exp.basis.clone(),
                target: exp.id.clone(),
                action,
            });
        }
    }

    // 5. Validate review.actual entries, reference IDs, and diff coverage
    let mut covered_diffs: BTreeSet<&str> = BTreeSet::new();
    for ra in &review.actual {
        for did in &ra.evidence {
            if !diff_map.contains_key(did.as_str()) {
                passed = false;
                unverified_count += 1;
                let f = ReportFinding {
                    issue: format!(
                        "Actual '{}' が存在しない差分ID '{}' を参照しています",
                        ra.id, did
                    ),
                    basis: "保存済みsnapshotに存在しない差分IDは参照できない".to_string(),
                    target: format!("review.actual ({})", ra.id),
                    action: "保存済みsnapshotの有効な差分IDへ修正する".to_string(),
                };
                delta.unresolved.push(DeltaItem {
                    id: ra.id.clone(),
                    summary: f.issue.clone(),
                    files: Vec::new(),
                    reason: f.basis.clone(),
                    action: f.action.clone(),
                });
                findings.push(f);
            } else {
                covered_diffs.insert(did.as_str());
            }
        }

        let mut has_active_expected_link = active_linked_actual_ids.contains(ra.id.as_str());
        for eid in &ra.expected_ids {
            if !expected_map.contains_key(eid.as_str()) {
                passed = false;
                unverified_count += 1;
                let f = ReportFinding {
                    issue: format!(
                        "Actual '{}' が存在しないExpected ID '{}' を参照しています",
                        ra.id, eid
                    ),
                    basis: "保存済みworkに存在しないExpected IDは参照できない".to_string(),
                    target: format!("review.actual ({})", ra.id),
                    action: "保存済みworkの有効なExpected IDへ修正する".to_string(),
                };
                delta.unresolved.push(DeltaItem {
                    id: ra.id.clone(),
                    summary: f.issue.clone(),
                    files: Vec::new(),
                    reason: f.basis.clone(),
                    action: f.action.clone(),
                });
                findings.push(f);
            } else if let Some(amd_id) = superseded_map.get(eid.as_str()) {
                passed = false;
                unverified_count += 1;
                let f = ReportFinding {
                    issue: format!(
                        "Actual '{}' が廃止済みExpected ID '{}' ({amd_id}) を参照しています",
                        ra.id, eid
                    ),
                    basis: "supersededされたExpected IDは実装根拠として参照できない".to_string(),
                    target: format!("review.actual ({})", ra.id),
                    action: "有効なExpected IDへ修正するか、不要な変更を削除する".to_string(),
                };
                delta.unresolved.push(DeltaItem {
                    id: ra.id.clone(),
                    summary: f.issue.clone(),
                    files: resolve_diff_files(&ra.evidence, &diff_map),
                    reason: f.basis.clone(),
                    action: f.action.clone(),
                });
                findings.push(f);
            } else if active_expected_ids.contains(eid.as_str()) {
                has_active_expected_link = true;
            }
        }

        let resolved_files = resolve_diff_files(&ra.evidence, &diff_map);
        let target_label = if resolved_files.is_empty() {
            ra.id.clone()
        } else {
            format!("{} ({})", ra.id, resolved_files.join(", "))
        };

        match ra.verdict {
            ActualVerdict::Authorized => {
                if !has_active_expected_link {
                    passed = false;
                    unverified_count += 1;
                    let f = ReportFinding {
                        issue: format!(
                            "Authorized判定のActual '{}' が有効なExpectedと紐づいていません",
                            ra.id
                        ),
                        basis: "承認済み変更は有効なExpected項目と対応づく必要がある".to_string(),
                        target: target_label,
                        action: "対応するExpected IDを紐づけるか、根拠がなければunauthorizedとする"
                            .to_string(),
                    };
                    delta.unresolved.push(DeltaItem {
                        id: ra.id.clone(),
                        summary: f.issue.clone(),
                        files: resolved_files,
                        reason: f.basis.clone(),
                        action: f.action.clone(),
                    });
                    findings.push(f);
                }
            }
            ActualVerdict::Unauthorized => {
                passed = false;
                if !unauthorized_expected_actual_ids.contains(ra.id.as_str()) {
                    unauthorized_count += 1;
                    let reason = ra
                        .basis
                        .clone()
                        .unwrap_or_else(|| "指示原本および正式仕様に根拠なし".to_string());
                    let action = "この変更を削除（元に戻す）し、改善案ならProposalへ分離。ユーザー追加指示なら amend で記録する"
                        .to_string();
                    delta.excess.push(DeltaItem {
                        id: ra.id.clone(),
                        summary: ra.description.clone(),
                        files: resolved_files,
                        reason: reason.clone(),
                        action: action.clone(),
                    });
                    findings.push(ReportFinding {
                        issue: format!(
                            "未承認の変更が含まれています: {} - {}",
                            ra.id, ra.description
                        ),
                        basis: reason,
                        target: target_label,
                        action,
                    });
                }
            }
            ActualVerdict::Uncertain => {
                passed = false;
                unverified_count += 1;
                let reason = ra.basis.clone().unwrap_or_else(|| "根拠未確定".to_string());
                let action = "根拠を確認して独立レビューを再実施する".to_string();
                delta.unresolved.push(DeltaItem {
                    id: ra.id.clone(),
                    summary: ra.description.clone(),
                    files: resolved_files,
                    reason: reason.clone(),
                    action: action.clone(),
                });
                findings.push(ReportFinding {
                    issue: format!(
                        "実実装項目の適合性が未確定です: {} - {}",
                        ra.id, ra.description
                    ),
                    basis: reason,
                    target: target_label,
                    action,
                });
            }
        }
    }

    // Check coverage of all collected diffs in snapshot.json
    for d in &saved_snapshot.diffs {
        if !covered_diffs.contains(d.id.as_str()) {
            passed = false;
            unverified_count += 1;
            let action = "該当差分をActual項目として抽出し適合性を判定する".to_string();
            delta.unresolved.push(DeltaItem {
                id: d.id.clone(),
                summary: format!("未検証の差分: {}", d.path),
                files: vec![format!("{} ({})", d.path, d.id)],
                reason: "review.json の actual.evidence に含まれていない".to_string(),
                action: action.clone(),
            });
            findings.push(ReportFinding {
                issue: format!("未検証の差分が存在します: {} ({})", d.id, d.path),
                basis: "全差分がreview.jsonのactual.evidenceで検証される必要がある".to_string(),
                target: format!("{} ({})", d.id, d.path),
                action,
            });
        }
    }

    // Check snapshot unverified items (e.g., binaries, unreadable files)
    for u in &saved_snapshot.unverified {
        passed = false;
        unverified_count += 1;
        let action = "未検証対象を確認し、不要であれば除外・削除する".to_string();
        delta.unresolved.push(DeltaItem {
            id: "UNVERIFIED".to_string(),
            summary: format!("未検証の成果物: {}", u.path),
            files: vec![u.path.clone()],
            reason: u.reason.clone(),
            action: action.clone(),
        });
        findings.push(ReportFinding {
            issue: format!("未検証の成果物が存在します: {} ({})", u.path, u.reason),
            basis: "意味的な確認が困難または取得できない成果物は未検証として扱う".to_string(),
            target: u.path.clone(),
            action,
        });
    }

    // 6. Include reviewer findings (any finding fails completion per Section 7.4 & 10)
    for (idx, entry) in review.findings.iter().enumerate() {
        passed = false;
        unverified_count += 1;
        let f = match entry {
            FindingEntry::Structured(sf) => ReportFinding {
                issue: sf.issue.clone(),
                basis: sf.basis.clone(),
                target: sf.target.clone(),
                action: sf.action.clone(),
            },
            FindingEntry::Text(text) => ReportFinding {
                issue: text.clone(),
                basis: "Reviewer finding".to_string(),
                target: "-".to_string(),
                action: "指摘事項を修正し再検証する".to_string(),
            },
        };
        delta.unresolved.push(DeltaItem {
            id: format!("F-{:03}", idx + 1),
            summary: f.issue.clone(),
            files: if f.target.trim().is_empty() || f.target.trim() == "-" {
                Vec::new()
            } else {
                vec![f.target.clone()]
            },
            reason: f.basis.clone(),
            action: f.action.clone(),
        });
        findings.push(f);
    }

    // 7. Build Comparison table rows (Section 9)
    let mut comparison: Vec<ComparisonRow> = Vec::new();
    let mut linked_actual_ids: BTreeSet<&str> = BTreeSet::new();

    for exp in &all_expected {
        let rev_exp = reviewed_expected_map.get(exp.id.as_str()).copied();
        let expected_cell = format!("[{}] {} (basis: {})", exp.id, exp.description, exp.basis);

        if let Some(amd_id) = superseded_map.get(exp.id.as_str()) {
            if let Some(re) = rev_exp {
                if re.verdict == ExpectedVerdict::Unauthorized {
                    comparison.push(ComparisonRow {
                        expected: expected_cell,
                        actual: "-".to_string(),
                        proposal: "-".to_string(),
                        verdict: "UNAUTHORIZED".to_string(),
                        expected_ref: Some(exp.id.clone()),
                        actual_ref: None,
                        evidence_refs: Vec::new(),
                    });
                    continue;
                }
            }
            comparison.push(ComparisonRow {
                expected: expected_cell,
                actual: "-".to_string(),
                proposal: "-".to_string(),
                verdict: format!("SUPERSEDED ({amd_id})"),
                expected_ref: Some(exp.id.clone()),
                actual_ref: None,
                evidence_refs: Vec::new(),
            });
            continue;
        }

        let (actual_cell, actual_ref, evidence_refs, verdict_str) = match rev_exp {
            Some(re) => {
                let mut actual_parts = Vec::new();
                let mut ev_refs = Vec::new();
                let mut first_actual_ref = None;

                for aid in &re.actual_ids {
                    if let Some(ra) = actual_map.get(aid.as_str()) {
                        linked_actual_ids.insert(ra.id.as_str());
                        if first_actual_ref.is_none() {
                            first_actual_ref = Some(ra.id.clone());
                        }
                        for ev in &ra.evidence {
                            if !ev_refs.contains(ev) {
                                ev_refs.push(ev.clone());
                            }
                        }
                        let ev_suffix = if ra.evidence.is_empty() {
                            String::new()
                        } else {
                            format!(" [{}]", ra.evidence.join(", "))
                        };
                        actual_parts.push(format!("[{}] {}{}", ra.id, ra.description, ev_suffix));
                    }
                }

                let actual_text = if actual_parts.is_empty() {
                    if re.verdict == ExpectedVerdict::Missing {
                        "未実施".to_string()
                    } else {
                        "-".to_string()
                    }
                } else {
                    actual_parts.join("; ")
                };

                let verdict = match re.verdict {
                    ExpectedVerdict::Satisfied => "PASS",
                    ExpectedVerdict::Missing => "MISSING",
                    ExpectedVerdict::Unauthorized => "UNAUTHORIZED",
                    ExpectedVerdict::Uncertain => "UNVERIFIED",
                };

                (actual_text, first_actual_ref, ev_refs, verdict.to_string())
            }
            None => (
                "未検証".to_string(),
                None,
                Vec::new(),
                "UNVERIFIED".to_string(),
            ),
        };

        comparison.push(ComparisonRow {
            expected: expected_cell,
            actual: actual_cell,
            proposal: "-".to_string(),
            verdict: verdict_str,
            expected_ref: Some(exp.id.clone()),
            actual_ref,
            evidence_refs,
        });
    }

    // Remaining Actual items not already linked under an Expected row
    for ra in &review.actual {
        if linked_actual_ids.contains(ra.id.as_str()) && ra.verdict == ActualVerdict::Authorized {
            continue;
        }
        let ev_suffix = if ra.evidence.is_empty() {
            String::new()
        } else {
            format!(" [{}]", ra.evidence.join(", "))
        };
        let actual_cell = format!("[{}] {}{}", ra.id, ra.description, ev_suffix);
        let expected_cell = if ra.expected_ids.is_empty() {
            "-".to_string()
        } else {
            ra.expected_ids.join(", ")
        };
        let verdict = match ra.verdict {
            ActualVerdict::Authorized => "PASS",
            ActualVerdict::Unauthorized => "UNAUTHORIZED",
            ActualVerdict::Uncertain => "UNVERIFIED",
        };
        comparison.push(ComparisonRow {
            expected: expected_cell,
            actual: actual_cell,
            proposal: "-".to_string(),
            verdict: verdict.to_string(),
            expected_ref: ra.expected_ids.first().cloned(),
            actual_ref: Some(ra.id.clone()),
            evidence_refs: ra.evidence.clone(),
        });
    }

    // Proposals (presence alone does NOT fail verification per Section 10 & 17)
    for prop in &review.proposals {
        let proposal_cell = if prop.reason.trim().is_empty() {
            prop.description.clone()
        } else {
            format!("{} ({})", prop.description, prop.reason)
        };
        comparison.push(ComparisonRow {
            expected: "-".to_string(),
            actual: "-".to_string(),
            proposal: proposal_cell,
            verdict: "PROPOSED".to_string(),
            expected_ref: None,
            actual_ref: None,
            evidence_refs: Vec::new(),
        });
    }

    let summary = ReportSummary {
        expected: active_expected.len(),
        actual: review.actual.len(),
        satisfied: satisfied_count,
        missing: missing_count,
        unauthorized: unauthorized_count,
        unverified: unverified_count,
        proposals: review.proposals.len(),
        result: if passed {
            "PASS".to_string()
        } else {
            "FAIL".to_string()
        },
    };

    let mut specs: Vec<String> = work.specs.iter().map(|s| s.path.clone()).collect();
    for amend in &work.amendments {
        for s in &amend.added_specs {
            if !specs.contains(&s.path) {
                specs.push(s.path.clone());
            }
        }
    }

    let report = ReportData {
        work_id: work.work_id.clone(),
        external_ref: work.external_ref.clone(),
        instruction: work.instruction.clone(),
        amendments: work.amendments.clone(),
        specs,
        comparison,
        findings,
        delta,
        summary,
    };

    (report, passed)
}

pub fn apply_loop_guard(
    report: &mut ReportData,
    passed: bool,
    attempt: u32,
    prev_delta_keys: &[String],
) {
    report.delta.attempt = attempt;
    if passed {
        report.delta.repeated_delta = false;
        report.delta.escalation_notice = None;
        return;
    }
    let current_keys = report.delta.delta_keys();
    let repeated =
        !prev_delta_keys.is_empty() && !current_keys.is_empty() && current_keys == prev_delta_keys;
    report.delta.repeated_delta = repeated;
    if repeated {
        report.delta.escalation_notice = Some(format!(
            "試行 {attempt} 回目で前回と同一の差分が再発しました。自動ループを停止し、以下の Required Delta を人間へ提示して判断（追加修正 / fidel amend / 取り消し）を仰いでください。"
        ));
    } else if attempt >= 3 {
        report.delta.escalation_notice = Some(format!(
            "自動手戻り上限（試行 {attempt} 回目）に達しました。これ以上ループせず停止し、以下の Required Delta を人間へ提示して判断を仰いでください。"
        ));
    } else {
        report.delta.escalation_notice = None;
    }
}

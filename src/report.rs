use crate::model::{CliError, DeltaItem, ReportData};

fn escape_cell(value: &str) -> String {
    value
        .replace('\r', "")
        .replace('\n', " ")
        .replace('|', "\\|")
}

fn push_delta_items(out: &mut String, items: &[DeltaItem]) {
    if items.is_empty() {
        out.push_str("- なし\n");
        return;
    }
    for item in items {
        let files_suffix = if item.files.is_empty() {
            String::new()
        } else {
            format!(" [{}]", item.files.join(", "))
        };
        out.push_str(&format!(
            "- `{}`: {}{}\n",
            item.id, item.summary, files_suffix
        ));
        if !item.reason.trim().is_empty() {
            out.push_str(&format!("  - 理由: {}\n", item.reason));
        }
        if !item.action.trim().is_empty() {
            out.push_str(&format!("  - 対応: {}\n", item.action));
        }
    }
}

fn escape_html(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

fn push_delta_body(out: &mut String, report: &ReportData) {
    if let Some(notice) = &report.delta.escalation_notice {
        out.push_str(&format!("> **停止・人間確認が必要**: {notice}\n\n"));
    }
    out.push_str("### 不足（追加が必要）\n\n");
    push_delta_items(out, &report.delta.missing);
    out.push('\n');

    out.push_str("### 過剰（削除・Proposal分離・または amend が必要）\n\n");
    push_delta_items(out, &report.delta.excess);
    out.push('\n');

    if !report.delta.unresolved.is_empty() {
        out.push_str("### 未確定・手続き不備\n\n");
        push_delta_items(out, &report.delta.unresolved);
        out.push('\n');
    }

    if !report.delta.keep_satisfied.is_empty() {
        out.push_str(&format!(
            "### 充足済み（変更不要）\n\n- {}\n\n",
            report.delta.keep_satisfied.join(", ")
        ));
    }
}

pub fn render_delta_markdown(report: &ReportData) -> String {
    let mut out = String::new();
    let attempt_label = if report.delta.attempt > 0 {
        format!(" / attempt {}", report.delta.attempt)
    } else {
        String::new()
    };
    out.push_str(&format!(
        "# FIDEL Delta ({}{})\n\n",
        report.summary.result, attempt_label
    ));
    if report.summary.result == "PASS" && !report.delta.has_gaps() {
        out.push_str("- 追加・削除が必要な差分はありません（PASS）。\n");
        if !report.delta.keep_satisfied.is_empty() {
            out.push_str(&format!(
                "- 充足済み: {}\n",
                report.delta.keep_satisfied.join(", ")
            ));
        }
        return out;
    }
    push_delta_body(&mut out, report);
    out.push_str(&format!(
        "- Summary: Result={} (missing={}, excess={}, unresolved={}, satisfied={})\n",
        report.summary.result,
        report.delta.missing.len(),
        report.delta.excess.len(),
        report.delta.unresolved.len(),
        report.delta.keep_satisfied.len()
    ));
    out
}

pub fn render_html(report: &ReportData) -> String {
    let mut out = String::new();
    let badge_class = if report.summary.result == "PASS" {
        "pass"
    } else {
        "fail"
    };
    out.push_str("<!doctype html>\n<html lang=\"ja\">\n<head>\n<meta charset=\"utf-8\">\n");
    out.push_str(&format!(
        "<title>FIDEL Report - {}</title>\n",
        escape_html(&report.work_id)
    ));
    out.push_str("<style>\nbody{font-family:system-ui,-apple-system,sans-serif;margin:24px;background:#0f1117;color:#e6edf3;line-height:1.5}h1,h2,h3{margin:16px 0 8px}.meta{display:flex;flex-wrap:wrap;gap:8px;margin-bottom:16px}.pill{display:inline-block;padding:2px 8px;border-radius:999px;font-size:12px;font-weight:600;background:#21262d}.pass{background:#1a472a;color:#7ee787}.fail,.unauthorized,.missing{background:#490202;color:#ff7b72}.unverified{background:#4d2d00;color:#ffa657}.proposed,.superseded{background:#1f2937;color:#93c5fd}.alert{border:1px solid #f85149;background:#2d1215;padding:12px;border-radius:6px;margin:12px 0}.grid{display:grid;grid-template-columns:repeat(auto-fit,minmax(260px,1fr));gap:12px;margin:12px 0}.card{border:1px solid #30363d;border-radius:6px;padding:12px;background:#161b22}table{width:100%;border-collapse:collapse;margin-top:8px;font-size:13px}th,td{border:1px solid #30363d;padding:8px;text-align:left;vertical-align:top}th{background:#161b22}code{background:#21262d;padding:1px 4px;border-radius:4px}\n</style>\n</head>\n<body>\n");
    out.push_str(&format!(
        "<h1>FIDEL Report <span class=\"pill {badge_class}\">{}</span></h1>\n",
        escape_html(&report.summary.result)
    ));
    out.push_str("<div class=\"meta\">");
    out.push_str(&format!(
        "<span class=\"pill\">Work: {}</span>",
        escape_html(&report.work_id)
    ));
    if let Some(ext) = &report.external_ref {
        out.push_str(&format!(
            "<span class=\"pill\">Ref: {}</span>",
            escape_html(ext)
        ));
    }
    if report.delta.attempt > 0 {
        out.push_str(&format!(
            "<span class=\"pill\">Attempt: {}</span>",
            report.delta.attempt
        ));
    }
    out.push_str(&format!(
        "<span class=\"pill\">Expected: {}</span><span class=\"pill\">Satisfied: {}</span><span class=\"pill\">Missing: {}</span><span class=\"pill\">Unauthorized: {}</span><span class=\"pill\">Unverified: {}</span><span class=\"pill\">Proposals: {}</span>",
        report.summary.expected,
        report.summary.satisfied,
        report.summary.missing,
        report.summary.unauthorized,
        report.summary.unverified,
        report.summary.proposals
    ));
    out.push_str("</div>\n");

    if let Some(notice) = &report.delta.escalation_notice {
        out.push_str(&format!(
            "<div class=\"alert\"><strong>停止・人間確認が必要:</strong> {}</div>\n",
            escape_html(notice)
        ));
    }

    if report.delta.has_gaps() || !report.delta.keep_satisfied.is_empty() {
        out.push_str("<h2>Required Delta</h2>\n<div class=\"grid\">");
        let render_list = |title: &str, items: &[DeltaItem]| -> String {
            let mut s = format!("<div class=\"card\"><h3>{title}</h3>");
            if items.is_empty() {
                s.push_str("<p>なし</p>");
            } else {
                s.push_str("<ul>");
                for it in items {
                    let files = if it.files.is_empty() {
                        String::new()
                    } else {
                        format!(" [{}]", escape_html(&it.files.join(", ")))
                    };
                    s.push_str(&format!(
                        "<li><code>{}</code>: {}{}",
                        escape_html(&it.id),
                        escape_html(&it.summary),
                        files
                    ));
                    if !it.reason.trim().is_empty() {
                        s.push_str(&format!(
                            "<br><small>理由: {}</small>",
                            escape_html(&it.reason)
                        ));
                    }
                    s.push_str("</li>");
                }
                s.push_str("</ul>");
            }
            s.push_str("</div>");
            s
        };
        out.push_str(&render_list("不足（追加が必要）", &report.delta.missing));
        out.push_str(&render_list(
            "過剰（削除・Proposal・amend）",
            &report.delta.excess,
        ));
        if !report.delta.unresolved.is_empty() {
            out.push_str(&render_list("未確定・手続き不備", &report.delta.unresolved));
        }
        if !report.delta.keep_satisfied.is_empty() {
            out.push_str(&format!(
                "<div class=\"card\"><h3>充足済み（変更不要）</h3><p>{}</p></div>",
                escape_html(&report.delta.keep_satisfied.join(", "))
            ));
        }
        out.push_str("</div>\n");
    }

    out.push_str("<h2>Comparison</h2>\n<table><thead><tr><th>Expected</th><th>Actual</th><th>Proposal</th><th>Verdict</th></tr></thead><tbody>\n");
    for row in &report.comparison {
        let vc = row.verdict.to_ascii_lowercase();
        let pill_cls = if vc == "pass" {
            "pass"
        } else if vc.starts_with("superseded") {
            "superseded"
        } else if vc == "proposed" {
            "proposed"
        } else if vc == "unverified" {
            "unverified"
        } else {
            "fail"
        };
        out.push_str(&format!(
            "<tr><td>{}</td><td>{}</td><td>{}</td><td><span class=\"pill {pill_cls}\">{}</span></td></tr>\n",
            escape_html(&row.expected),
            escape_html(&row.actual),
            escape_html(&row.proposal),
            escape_html(&row.verdict),
        ));
    }
    out.push_str("</tbody></table>\n</body>\n</html>\n");
    out
}

pub fn render_markdown(report: &ReportData) -> String {
    let mut out = String::new();
    out.push_str("# FIDEL Report\n\n");

    if report.delta.has_gaps() {
        out.push_str("## Required Delta\n\n");
        push_delta_body(&mut out, report);
    }

    out.push_str("## Instruction\n\n");
    out.push_str(report.instruction.trim_end());
    out.push_str("\n\n");

    if !report.amendments.is_empty() {
        out.push_str("## Amendments\n\n");
        for amend in &report.amendments {
            out.push_str(&format!("### {}\n\n", amend.id));
            out.push_str(amend.instruction.trim_end());
            out.push_str("\n\n");
            if !amend.added_expected.is_empty() {
                let ids: Vec<&str> = amend.added_expected.iter().map(|i| i.id.as_str()).collect();
                out.push_str(&format!("- Added Expected: {}\n", ids.join(", ")));
            }
            if !amend.superseded_expected_ids.is_empty() {
                out.push_str(&format!(
                    "- Superseded Expected: {}\n",
                    amend.superseded_expected_ids.join(", ")
                ));
            }
            if !amend.added_scope_paths.is_empty() {
                out.push_str(&format!(
                    "- Added Scope Paths: {}\n",
                    amend.added_scope_paths.join(", ")
                ));
            }
            out.push('\n');
        }
    }

    out.push_str("## Comparison\n\n");
    out.push_str("| Expected | Actual | Proposal | Verdict |\n");
    out.push_str("| --- | --- | --- | --- |\n");
    for row in &report.comparison {
        out.push_str(&format!(
            "| {} | {} | {} | {} |\n",
            escape_cell(&row.expected),
            escape_cell(&row.actual),
            escape_cell(&row.proposal),
            escape_cell(&row.verdict),
        ));
    }
    out.push('\n');

    out.push_str("## Findings\n\n");
    if report.findings.is_empty() {
        out.push_str("- なし\n\n");
    } else {
        for f in &report.findings {
            out.push_str(&format!("- 不適合内容: {}\n", f.issue));
            if !f.basis.trim().is_empty() {
                out.push_str(&format!("  - 根拠: {}\n", f.basis));
            }
            if !f.target.trim().is_empty() {
                out.push_str(&format!("  - 対象箇所: {}\n", f.target));
            }
            if !f.action.trim().is_empty() {
                out.push_str(&format!("  - 必要な修正: {}\n", f.action));
            }
        }
        out.push('\n');
    }

    out.push_str("## Summary\n\n");
    out.push_str(&format!("- Expected: {}\n", report.summary.expected));
    out.push_str(&format!("- Actual: {}\n", report.summary.actual));
    out.push_str(&format!("- Satisfied: {}\n", report.summary.satisfied));
    out.push_str(&format!("- Missing: {}\n", report.summary.missing));
    out.push_str(&format!(
        "- Unauthorized: {}\n",
        report.summary.unauthorized
    ));
    out.push_str(&format!("- Unverified: {}\n", report.summary.unverified));
    out.push_str(&format!("- Proposals: {}\n", report.summary.proposals));
    out.push_str(&format!("- Result: {}\n", report.summary.result));

    out
}

pub fn render_json(report: &ReportData) -> Result<String, CliError> {
    let json = serde_json::to_string_pretty(report)?;
    Ok(format!("{json}\n"))
}

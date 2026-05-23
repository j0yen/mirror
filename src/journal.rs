//! Markdown journal writer.
//!
//! Output shape (per AC3, locked):
//!
//! ```markdown
//! # Mirror — week of <DATE_LO> to <DATE_HI>
//!
//! ## Mean scores by tool
//! | Tool | calls graded | mean |
//! | ... | ... | ... |
//!
//! ## Patterns surfaced (>=2 occurrences)
//! ...
//!
//! ## Worst 3
//! ...
//!
//! ## Best 3
//! ...
//!
//! ## Patterns I should consider committing to recall as feedback memory
//! (advisory only — mirror never writes)
//! ```

#![allow(
    clippy::as_conversions,
    clippy::cast_lossless,
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss,
    clippy::missing_const_for_fn,
    clippy::similar_names,
    clippy::too_many_arguments,
    clippy::too_many_lines,
    clippy::doc_markdown
)]

use std::collections::BTreeMap;
use std::fmt::Write as _;

use crate::aggregate::{Item, Pattern, ToolStats};
use crate::week::IsoWeek;

/// Build the markdown journal body. Returns a `String` so callers can
/// inspect / hash / write it themselves.
#[must_use]
pub fn render(
    week: IsoWeek,
    stats: &[ToolStats],
    patterns_list: &[Pattern],
    worst: &[Item],
    best: &[Item],
    sampling_count: usize,
) -> String {
    let mut s = String::new();
    let (lo_secs, hi_secs) = week.bounds_unix();
    let _ = writeln!(
        s,
        "# Mirror — week of {} to {}",
        unix_to_iso_date(lo_secs),
        unix_to_iso_date(hi_secs),
    );
    let _ = writeln!(s);
    let _ = writeln!(s, "Week: {}.", week.format());
    let _ = writeln!(s, "Sampled items graded: {sampling_count}.");
    let _ = writeln!(s);

    let _ = writeln!(s, "## Mean scores by tool");
    let _ = writeln!(s);
    let _ = writeln!(s, "| Tool | calls graded | mean |");
    let _ = writeln!(s, "|------|--------------|------|");
    if stats.is_empty() {
        let _ = writeln!(s, "| _none_ | 0 | — |");
    } else {
        for ts in stats {
            let mean = ts
                .mean_score
                .map_or_else(|| "—".to_string(), |m| format!("{m:.1}"));
            let _ = writeln!(s, "| {} | {} | {} |", escape_md(&ts.tool), ts.graded, mean);
        }
    }
    let _ = writeln!(s);

    let _ = writeln!(s, "## Patterns surfaced (>=2 occurrences)");
    let _ = writeln!(s);
    if patterns_list.is_empty() {
        let _ = writeln!(s, "_No patterns reached the 2-occurrence threshold this week._");
    } else {
        for (i, p) in patterns_list.iter().enumerate() {
            let _ = writeln!(
                s,
                "{}. **{}** ({} occurrences): {}",
                i + 1,
                escape_md(&p.label),
                p.count,
                escape_md(&p.description),
            );
        }
    }
    let _ = writeln!(s);

    let _ = writeln!(s, "## Worst 3");
    let _ = writeln!(s);
    if worst.is_empty() {
        let _ = writeln!(s, "_No graded items this week._");
    } else {
        for it in worst {
            write_item(&mut s, it);
        }
    }
    let _ = writeln!(s);

    let _ = writeln!(s, "## Best 3");
    let _ = writeln!(s);
    if best.is_empty() {
        let _ = writeln!(s, "_No graded items this week._");
    } else {
        for it in best {
            write_item(&mut s, it);
        }
    }
    let _ = writeln!(s);

    let _ = writeln!(s, "## Patterns I should consider committing to recall as feedback memory");
    let _ = writeln!(s);
    let _ = writeln!(
        s,
        "_Advisory only — mirror never writes to recall. The user (or a Claude session with explicit consent) decides which, if any, of the patterns above to lift into memory._"
    );

    s
}

fn write_item(s: &mut String, it: &Item) {
    let verdict = it.grade.verdict.label();
    let score = it.grade.score.map_or_else(|| "—".to_string(), |n| n.to_string());
    let alt = it
        .grade
        .alternative
        .as_deref()
        .unwrap_or("");
    let _ = writeln!(
        s,
        "- `{}` (session `{}` turn {}) — verdict: **{}**, score: {}",
        escape_md(&it.event.tool),
        escape_md(&it.event.session_id),
        it.event.turn_index,
        verdict,
        score,
    );
    if !it.grade.rationale.is_empty() {
        let _ = writeln!(s, "  > {}", escape_md(&it.grade.rationale));
    }
    if !alt.is_empty() {
        let _ = writeln!(s, "  - alternative: {}", escape_md(alt));
    }
}

fn escape_md(s: &str) -> String {
    // Minimal escaping: backticks and pipes in table cells.
    s.replace('|', r"\|").replace('\n', " ")
}

/// Render a YYYY-MM-DD label for a Unix timestamp (UTC).
fn unix_to_iso_date(secs: i64) -> String {
    let days = secs.div_euclid(86_400);
    let (y, m, d) = civil_from_days(days);
    format!("{y:04}-{m:02}-{d:02}")
}

fn civil_from_days(days: i64) -> (i32, u32, u32) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    #[allow(clippy::cast_sign_loss)]
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    #[allow(clippy::cast_possible_wrap, clippy::cast_possible_truncation)]
    let y = yoe as i32 + (era as i32) * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    #[allow(clippy::cast_possible_truncation)]
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    #[allow(clippy::cast_possible_truncation)]
    let m = if mp < 10 { (mp + 3) as u32 } else { (mp - 9) as u32 };
    let y = if m <= 2 { y + 1 } else { y };
    (y, m, d)
}

/// Tiny sanity helper for callers that want a deterministic count summary.
#[must_use]
pub fn verdict_counts(items: &[Item]) -> BTreeMap<String, u32> {
    let mut m: BTreeMap<String, u32> = BTreeMap::new();
    for it in items {
        *m.entry(it.grade.verdict.label().to_string()).or_insert(0) += 1;
    }
    m
}

#[cfg(test)]
#[allow(clippy::expect_used, clippy::unwrap_used, clippy::indexing_slicing, clippy::panic)]
mod tests {
    use super::*;
    use crate::grade::{Grade, Verdict};
    use crate::transcript::ToolEvent;
    use std::path::PathBuf;

    fn it(tool: &str, score: u8, verdict: Verdict) -> Item {
        Item {
            event: ToolEvent {
                session_path: PathBuf::from("/tmp/x.jsonl"),
                session_id: "x".to_string(),
                line_index: 0,
                turn_index: 0,
                tool: tool.to_string(),
                args_digest: "0".to_string(),
                result_status: "ok".to_string(),
                had_error: false,
            },
            grade: Grade {
                verdict,
                score: Some(score),
                alternative: None,
                rationale: "ok".to_string(),
            },
        }
    }

    #[test]
    fn render_contains_required_headers() {
        let week = IsoWeek { year: 2026, week: 21 };
        let items = vec![it("Bash", 7, Verdict::Ok)];
        let stats = crate::aggregate::tool_stats(&items);
        let pats: Vec<Pattern> = vec![];
        let body = render(week, &stats, &pats, &items, &items, items.len());
        assert!(body.contains("# Mirror — week of"));
        assert!(body.contains("## Mean scores by tool"));
        assert!(body.contains("## Patterns surfaced (>=2 occurrences)"));
        assert!(body.contains("## Worst 3"));
        assert!(body.contains("## Best 3"));
    }
}

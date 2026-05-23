//! Aggregation: cross-item statistics for the journal.

#![allow(
    clippy::as_conversions,
    clippy::cast_lossless,
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::doc_markdown,
    clippy::float_arithmetic,
    clippy::missing_const_for_fn,
    clippy::module_name_repetitions,
    clippy::redundant_clone,
    clippy::similar_names,
    clippy::too_long_first_doc_paragraph
)]

use std::collections::BTreeMap;

use crate::grade::{Grade, Verdict};
use crate::transcript::ToolEvent;

/// Per-tool aggregate.
#[derive(Debug, Clone)]
pub struct ToolStats {
    /// Tool name.
    pub tool: String,
    /// Number of graded items.
    pub graded: u32,
    /// Mean numeric score across non-error grades. `None` if no scored items.
    pub mean_score: Option<f64>,
}

/// One pattern occurrence.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pattern {
    /// Short pattern label, e.g. "verbose-when-terse".
    pub label: String,
    /// Number of occurrences.
    pub count: u32,
    /// Brief description.
    pub description: String,
}

/// Per-item record (event + its grade), used by aggregation and journal.
#[derive(Debug, Clone)]
pub struct Item {
    /// Source event.
    pub event: ToolEvent,
    /// Grade emitted by the grader.
    pub grade: Grade,
}

/// Compute mean score per tool, sorted by tool name for stable output.
#[must_use]
pub fn tool_stats(items: &[Item]) -> Vec<ToolStats> {
    let mut by_tool: BTreeMap<String, Vec<u8>> = BTreeMap::new();
    let mut graded_count: BTreeMap<String, u32> = BTreeMap::new();
    for it in items {
        *graded_count.entry(it.event.tool.clone()).or_insert(0) += 1;
        if let Some(s) = it.grade.score {
            by_tool.entry(it.event.tool.clone()).or_default().push(s);
        }
    }
    let mut out: Vec<ToolStats> = Vec::new();
    for (tool, n) in &graded_count {
        let scores = by_tool.get(tool);
        let mean = scores.and_then(|v| {
            if v.is_empty() {
                None
            } else {
                let sum: u32 = v.iter().map(|&s| u32::from(s)).sum();
                #[allow(clippy::cast_precision_loss)]
                let m = f64::from(sum) / v.len() as f64;
                Some(m)
            }
        });
        out.push(ToolStats { tool: tool.clone(), graded: *n, mean_score: mean });
    }
    out
}

/// Surface patterns that occurred 2+ times. v0.1 patterns are derived from
/// grader `alternative` strings: any normalized alternative seen 2+ times
/// becomes a pattern. Patterns are sorted by descending count, then label.
#[must_use]
pub fn patterns(items: &[Item]) -> Vec<Pattern> {
    let mut counts: BTreeMap<String, u32> = BTreeMap::new();
    for it in items {
        if let Some(alt) = &it.grade.alternative {
            let key = normalize_alt(alt);
            if !key.is_empty() {
                *counts.entry(key).or_insert(0) += 1;
            }
        }
    }
    let mut out: Vec<Pattern> = counts
        .into_iter()
        .filter(|(_, n)| *n >= 2)
        .map(|(label, count)| Pattern {
            label: label.clone(),
            count,
            description: format!("grader suggested alternative observed {count} times"),
        })
        .collect();
    out.sort_by(|a, b| b.count.cmp(&a.count).then(a.label.cmp(&b.label)));
    out
}

fn normalize_alt(s: &str) -> String {
    // Lowercase, collapse whitespace; truncate at 80 chars.
    let lc: String = s.to_lowercase().split_whitespace().collect::<Vec<_>>().join(" ");
    lc.chars().take(80).collect()
}

/// Return the `n` items with the lowest scores (Wrong > SubOptimal > Ok).
/// Items with a `None` score sort to the bottom of "worst" since we can't
/// confidently call them worst — we still surface them as observations.
#[must_use]
pub fn worst(items: &[Item], n: usize) -> Vec<Item> {
    let mut v: Vec<Item> = items.to_vec();
    v.sort_by(|a, b| score_for_sort(&a.grade).cmp(&score_for_sort(&b.grade)));
    v.into_iter().take(n).collect()
}

/// Return the `n` items with the highest scores.
#[must_use]
pub fn best(items: &[Item], n: usize) -> Vec<Item> {
    let mut v: Vec<Item> = items.to_vec();
    v.sort_by(|a, b| score_for_sort(&b.grade).cmp(&score_for_sort(&a.grade)));
    v.into_iter().take(n).collect()
}

fn score_for_sort(g: &Grade) -> i32 {
    match g.verdict {
        Verdict::Wrong => i32::from(g.score.unwrap_or(0)),
        Verdict::SubOptimal => 100 + i32::from(g.score.unwrap_or(5)),
        Verdict::Ok => 200 + i32::from(g.score.unwrap_or(10)),
        // Null grades sit in the middle so they neither dominate worst nor best.
        Verdict::GraderError => 50,
    }
}

#[cfg(test)]
#[allow(clippy::expect_used, clippy::unwrap_used, clippy::indexing_slicing, clippy::panic)]
mod tests {
    use super::*;
    use crate::grade::Grade;
    use std::path::PathBuf;

    fn mkitem(tool: &str, score: Option<u8>, verdict: Verdict, alt: Option<&str>) -> Item {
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
                score,
                alternative: alt.map(str::to_string),
                rationale: String::new(),
            },
        }
    }

    #[test]
    fn means_and_sort() {
        let items = vec![
            mkitem("Bash", Some(7), Verdict::Ok, None),
            mkitem("Bash", Some(9), Verdict::Ok, None),
            mkitem("Read", Some(8), Verdict::Ok, None),
        ];
        let stats = tool_stats(&items);
        assert_eq!(stats[0].tool, "Bash");
        assert!((stats[0].mean_score.unwrap_or(0.0) - 8.0).abs() < 1e-9);
    }

    #[test]
    fn patterns_threshold() {
        let items = vec![
            mkitem("Bash", Some(7), Verdict::SubOptimal, Some("use Grep")),
            mkitem("Bash", Some(7), Verdict::SubOptimal, Some("use Grep")),
            mkitem("Bash", Some(7), Verdict::SubOptimal, Some("use Glob")),
        ];
        let p = patterns(&items);
        assert_eq!(p.len(), 1);
        assert_eq!(p[0].count, 2);
    }
}

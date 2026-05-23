//! Sampling: deterministic selection of tool-call events for grading.
//!
//! Strategy (per PRD §4.1):
//!   * always include every event with `had_error == true` (non-zero exit
//!     or thrown error),
//!   * plus up to N random tool-call events from the rest,
//!   * total bounded by `sample_cap` (defaults to 30, matching PRD).

#![allow(clippy::missing_const_for_fn, clippy::module_name_repetitions)]

use crate::rng::Rng;
use crate::transcript::ToolEvent;

/// Sampling configuration.
#[derive(Debug, Clone)]
pub struct SampleConfig {
    /// Random seed for reproducible sampling.
    pub seed: u64,
    /// Number of random non-error events to draw (default 10).
    pub random_n: usize,
    /// Maximum total sampled items (default 30).
    pub sample_cap: usize,
}

impl Default for SampleConfig {
    fn default() -> Self {
        Self { seed: 0, random_n: 10, sample_cap: 30 }
    }
}

/// Sample events from a stable-ordered input. Returns events in their
/// original `(session_id, line_index)` order for byte-stable output.
#[must_use]
pub fn sample(events: &[ToolEvent], cfg: &SampleConfig) -> Vec<ToolEvent> {
    // Split into error and non-error pools.
    let mut errors: Vec<ToolEvent> = events.iter().filter(|e| e.had_error).cloned().collect();
    let nonerrors: Vec<ToolEvent> = events.iter().filter(|e| !e.had_error).cloned().collect();

    // Randomly pick random_n from nonerrors using a seeded shuffle.
    let mut shuffled = nonerrors;
    let mut rng = Rng::new(cfg.seed);
    rng.shuffle(&mut shuffled);
    let take = cfg.random_n.min(shuffled.len());
    let sampled_random = shuffled.into_iter().take(take).collect::<Vec<_>>();

    // Combine, dedup by (session_id, line_index), trim to sample_cap.
    let mut combined: Vec<ToolEvent> = Vec::with_capacity(errors.len() + sampled_random.len());
    combined.append(&mut errors);
    combined.extend(sampled_random);
    combined.sort_by(|a, b| {
        a.session_id
            .cmp(&b.session_id)
            .then(a.line_index.cmp(&b.line_index))
    });
    combined.dedup_by(|a, b| a.session_id == b.session_id && a.line_index == b.line_index);
    if combined.len() > cfg.sample_cap {
        combined.truncate(cfg.sample_cap);
    }
    combined
}

#[cfg(test)]
#[allow(clippy::expect_used, clippy::unwrap_used, clippy::indexing_slicing, clippy::panic)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn ev(id: &str, line: u32, tool: &str, err: bool) -> ToolEvent {
        ToolEvent {
            session_path: PathBuf::from(format!("/tmp/{id}.jsonl")),
            session_id: id.to_string(),
            line_index: line,
            turn_index: line,
            tool: tool.to_string(),
            args_digest: "0000000000000000".to_string(),
            result_status: if err { "error".to_string() } else { "ok".to_string() },
            had_error: err,
        }
    }

    #[test]
    fn always_includes_errors() {
        let evs = vec![
            ev("a", 0, "Bash", false),
            ev("a", 1, "Bash", true),
            ev("a", 2, "Bash", false),
            ev("a", 3, "Bash", true),
        ];
        let cfg = SampleConfig { seed: 1, random_n: 0, sample_cap: 30 };
        let out = sample(&evs, &cfg);
        assert_eq!(out.len(), 2);
        assert!(out.iter().all(|e| e.had_error));
    }

    #[test]
    fn determinism() {
        let evs: Vec<_> = (0..50).map(|i| ev("a", i, "Bash", false)).collect();
        let cfg = SampleConfig { seed: 42, random_n: 5, sample_cap: 30 };
        let a = sample(&evs, &cfg);
        let b = sample(&evs, &cfg);
        assert_eq!(a, b);
    }

    #[test]
    fn respects_cap() {
        let evs: Vec<_> = (0..100).map(|i| ev("a", i, "Bash", i % 2 == 0)).collect();
        let cfg = SampleConfig { seed: 1, random_n: 10, sample_cap: 12 };
        let out = sample(&evs, &cfg);
        assert!(out.len() <= 12);
    }
}

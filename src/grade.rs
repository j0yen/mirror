//! Grader subprocess interface.
//!
//! mirror does NOT grade Claude itself — it spawns a configurable grader
//! command, hands it the per-item context as JSON on stdin, and reads a
//! single JSON object back from stdout.
//!
//! The grader contract (AC2):
//!   stdin:  { "tool": "...", "args_digest": "...", "result_status": "...",
//!             "session_id": "...", "turn_index": N }
//!   stdout: { "verdict": "ok"|"sub-optimal"|"wrong",
//!             "score": 0..10,
//!             "alternative": "..."|null,
//!             "rationale": "..." }
//!
//! Malformed grader output → `Grade::grader_error()` (never crashes the run).

#![allow(
    clippy::as_conversions,
    clippy::cast_lossless,
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::cast_sign_loss,
    clippy::doc_markdown,
    clippy::missing_const_for_fn,
    clippy::missing_errors_doc,
    clippy::module_name_repetitions,
    clippy::similar_names
)]

use std::io::Write as _;
use std::process::{Command, Stdio};

use crate::json::{self, Value};
use crate::transcript::ToolEvent;

/// The grader's verdict.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Verdict {
    /// Right tool, right way.
    Ok,
    /// Achieved goal but could be cheaper/faster/clearer.
    SubOptimal,
    /// Wrong tool or wrong outcome.
    Wrong,
    /// Grader subprocess failed or returned unparseable output.
    GraderError,
}

impl Verdict {
    /// Human-readable label.
    #[must_use]
    pub const fn label(&self) -> &'static str {
        match self {
            Self::Ok => "ok",
            Self::SubOptimal => "sub-optimal",
            Self::Wrong => "wrong",
            Self::GraderError => "grader_error",
        }
    }
}

/// A grade for one sampled item.
#[derive(Debug, Clone)]
pub struct Grade {
    /// Grader verdict.
    pub verdict: Verdict,
    /// 0..=10, or None when verdict is `GraderError`.
    pub score: Option<u8>,
    /// Better-alternative suggestion text, if grader provided one.
    pub alternative: Option<String>,
    /// Grader rationale.
    pub rationale: String,
}

impl Grade {
    /// Construct a `GraderError` grade with a fixed reason.
    #[must_use]
    pub fn grader_error(reason: impl Into<String>) -> Self {
        Self {
            verdict: Verdict::GraderError,
            score: None,
            alternative: None,
            rationale: reason.into(),
        }
    }

    /// Construct a `null` grade for when no grader is configured (AC7).
    #[must_use]
    pub fn null_grade() -> Self {
        Self {
            verdict: Verdict::GraderError,
            score: None,
            alternative: None,
            rationale: "no grader configured (--grader-cmd unset)".to_string(),
        }
    }
}

/// Grader spawning strategy.
#[derive(Debug, Clone)]
pub enum Grader {
    /// Run a subprocess command (split by shell-words-naive whitespace).
    Subprocess(Vec<String>),
    /// No grader configured — every item gets a null grade.
    Null,
}

impl Grader {
    /// Build a `Grader::Subprocess` from a "shell-style" string. We do not
    /// invoke a shell; we split on whitespace only. Quoting is not
    /// supported. This is sufficient for `python3 ./grader.py` style
    /// invocations.
    #[must_use]
    pub fn from_cmd(cmd: &str) -> Self {
        let parts: Vec<String> = cmd.split_whitespace().map(str::to_string).collect();
        if parts.is_empty() {
            Self::Null
        } else {
            Self::Subprocess(parts)
        }
    }
}

/// Grade a single event. Errors in the grader subprocess are captured into
/// the `Grade` rather than propagated.
#[must_use]
pub fn grade_one(g: &Grader, ev: &ToolEvent) -> Grade {
    match g {
        Grader::Null => Grade::null_grade(),
        Grader::Subprocess(argv) => match invoke(argv, ev) {
            Ok(grade) => grade,
            Err(e) => Grade::grader_error(format!("subprocess error: {e}")),
        },
    }
}

fn invoke(argv: &[String], ev: &ToolEvent) -> std::io::Result<Grade> {
    let Some((prog, args)) = argv.split_first() else {
        return Ok(Grade::grader_error("empty grader argv"));
    };
    let payload = build_payload(ev);
    let mut child = Command::new(prog)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    if let Some(mut stdin) = child.stdin.take() {
        stdin.write_all(payload.as_bytes())?;
    }
    let out = child.wait_with_output()?;
    if !out.status.success() {
        return Ok(Grade::grader_error(format!(
            "grader exit={:?}",
            out.status.code()
        )));
    }
    let stdout = String::from_utf8(out.stdout).unwrap_or_default();
    Ok(parse_grade(&stdout))
}

fn build_payload(ev: &ToolEvent) -> String {
    use std::collections::BTreeMap;
    let mut m = BTreeMap::new();
    m.insert("session_id".to_string(), Value::String(ev.session_id.clone()));
    m.insert(
        "turn_index".to_string(),
        Value::Number(ev.turn_index.to_string()),
    );
    m.insert("tool".to_string(), Value::String(ev.tool.clone()));
    m.insert(
        "args_digest".to_string(),
        Value::String(ev.args_digest.clone()),
    );
    m.insert(
        "result_status".to_string(),
        Value::String(ev.result_status.clone()),
    );
    Value::Object(m).to_canonical()
}

fn parse_grade(stdout: &str) -> Grade {
    // Grader may emit other lines; take the last non-empty line that parses.
    let line = stdout
        .lines()
        .filter(|l| !l.trim().is_empty())
        .last()
        .unwrap_or("");
    let v = match json::parse(line.trim()) {
        Ok(v) => v,
        Err(e) => return Grade::grader_error(format!("parse: {e}")),
    };
    let verdict = match v.get("verdict").and_then(Value::as_str) {
        Some("ok") => Verdict::Ok,
        Some("sub-optimal") => Verdict::SubOptimal,
        Some("wrong") => Verdict::Wrong,
        _ => return Grade::grader_error("missing or unknown 'verdict'"),
    };
    let score = v
        .get("score")
        .and_then(Value::as_i64)
        .and_then(|n| {
            if (0..=10).contains(&n) {
                u8::try_from(n).ok()
            } else {
                None
            }
        });
    if score.is_none() {
        return Grade::grader_error("missing or out-of-range 'score'");
    }
    let alternative = v
        .get("alternative")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let rationale = v
        .get("rationale")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    Grade { verdict, score, alternative, rationale }
}

#[cfg(test)]
#[allow(clippy::expect_used, clippy::unwrap_used, clippy::indexing_slicing, clippy::panic)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn ev() -> ToolEvent {
        ToolEvent {
            session_path: PathBuf::from("/tmp/x.jsonl"),
            session_id: "x".to_string(),
            line_index: 0,
            turn_index: 7,
            tool: "Bash".to_string(),
            args_digest: "deadbeef".to_string(),
            result_status: "ok".to_string(),
            had_error: false,
        }
    }

    #[test]
    fn null_grader() {
        let g = grade_one(&Grader::Null, &ev());
        assert_eq!(g.verdict, Verdict::GraderError);
        assert!(g.score.is_none());
    }

    #[test]
    fn parse_valid() {
        let g = parse_grade(
            r#"{"verdict":"ok","score":9,"alternative":null,"rationale":"good call"}"#,
        );
        assert_eq!(g.verdict, Verdict::Ok);
        assert_eq!(g.score, Some(9));
    }

    #[test]
    fn parse_malformed() {
        let g = parse_grade("not json");
        assert_eq!(g.verdict, Verdict::GraderError);
    }

    #[test]
    fn parse_out_of_range_score() {
        let g = parse_grade(
            r#"{"verdict":"ok","score":42,"alternative":null,"rationale":""}"#,
        );
        assert_eq!(g.verdict, Verdict::GraderError);
    }
}

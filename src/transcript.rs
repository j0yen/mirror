//! Claude Code session-JSONL transcript reader.
//!
//! Claude Code records each session as a JSONL file, one JSON record per
//! line. mirror reads these and surfaces tool-call events (and adjacent
//! turn context) for sampling.
//!
//! The shape we care about per record is loose:
//! ```text
//! { "type": "...", "tool": "...", "tool_input": {...}, "turn": N,
//!   "result": {"status": "...", "exit": N|null}, ... }
//! ```
//! We tolerate missing fields and other record shapes — anything that
//! doesn't expose a `tool` key is silently skipped.

#![allow(
    clippy::as_conversions,
    clippy::cast_lossless,
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::cast_sign_loss,
    clippy::derive_partial_eq_without_eq,
    clippy::manual_let_else,
    clippy::missing_const_for_fn,
    clippy::missing_errors_doc,
    clippy::module_name_repetitions,
    clippy::option_if_let_else,
    clippy::similar_names,
    clippy::too_many_lines
)]

use std::fs;
use std::io;
use std::io::Read as _;
use std::path::{Path, PathBuf};

use crate::json::{self, Value};

/// One tool-call event extracted from a session JSONL.
#[derive(Debug, Clone, PartialEq)]
pub struct ToolEvent {
    /// File path of the source JSONL.
    pub session_path: PathBuf,
    /// Stable identifier for the session (file stem).
    pub session_id: String,
    /// 0-indexed line offset within the session file.
    pub line_index: u32,
    /// 0-indexed turn number if surfaced by the record; otherwise the line index.
    pub turn_index: u32,
    /// Tool name (the value of the `tool` key).
    pub tool: String,
    /// Canonical-JSON digest of the tool input arguments.
    pub args_digest: String,
    /// Result status if surfaced: "ok", "error", "non-zero-exit", or empty.
    pub result_status: String,
    /// True if `result.exit` was nonzero or `result.status` contained "error".
    pub had_error: bool,
}

/// Read all JSONL files under `dir` (non-recursive single level for v0.1) and
/// return tool events whose file mtime lies within the inclusive Unix-time
/// bounds.
///
/// # Errors
///
/// Returns an io error when the sessions directory cannot be read; per-file
/// read errors are surfaced as a single combined error.
pub fn collect_in_week(
    dir: &Path,
    bounds_unix: (i64, i64),
) -> io::Result<Vec<ToolEvent>> {
    let (lo, hi) = bounds_unix;
    let mut events: Vec<ToolEvent> = Vec::new();
    walk(dir, &mut |path: &Path| -> io::Result<()> {
        if path.extension().and_then(|e| e.to_str()) != Some("jsonl") {
            return Ok(());
        }
        let meta = fs::metadata(path)?;
        let mtime_unix = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map_or(0, |d| {
                #[allow(clippy::cast_possible_wrap)]
                {
                    d.as_secs() as i64
                }
            });
        if mtime_unix < lo || mtime_unix > hi {
            return Ok(());
        }
        let mut content = String::new();
        fs::File::open(path)?.read_to_string(&mut content)?;
        let session_id = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("unknown")
            .to_string();
        for (i, line) in content.lines().enumerate() {
            let line = line.trim();
            if line.is_empty() {
                continue;
            }
            let v = match json::parse(line) {
                Ok(v) => v,
                Err(_) => continue, // tolerate malformed records
            };
            if let Some(ev) = to_event(&v, path, &session_id, i) {
                events.push(ev);
            }
        }
        Ok(())
    })?;
    // Stable order: by (session_id, line_index) for deterministic sampling.
    events.sort_by(|a, b| {
        a.session_id
            .cmp(&b.session_id)
            .then(a.line_index.cmp(&b.line_index))
    });
    Ok(events)
}

fn walk<F>(dir: &Path, visit: &mut F) -> io::Result<()>
where
    F: FnMut(&Path) -> io::Result<()>,
{
    if !dir.exists() {
        return Ok(());
    }
    let mut stack: Vec<PathBuf> = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        for entry in fs::read_dir(&d)? {
            let entry = entry?;
            let path = entry.path();
            let ft = entry.file_type()?;
            if ft.is_dir() {
                stack.push(path);
            } else if ft.is_file() {
                visit(&path)?;
            }
        }
    }
    Ok(())
}

fn to_event(
    v: &Value,
    path: &Path,
    session_id: &str,
    line_index: usize,
) -> Option<ToolEvent> {
    let tool = v.get("tool").and_then(Value::as_str)?.to_string();
    let args = v.get("tool_input").cloned().unwrap_or(Value::Null);
    let args_digest = digest(&args);
    let result = v.get("result");
    let (result_status, had_error) = match result {
        Some(r) => {
            let status = r
                .get("status")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let exit = r.get("exit").and_then(Value::as_i64);
            let error = r.get("error").and_then(Value::as_str);
            let had_error = matches!(exit, Some(n) if n != 0)
                || status.contains("error")
                || error.is_some();
            (status, had_error)
        }
        None => (String::new(), false),
    };
    let turn_index = v
        .get("turn")
        .and_then(Value::as_i64)
        .and_then(|n| u32::try_from(n).ok())
        .unwrap_or_else(|| u32::try_from(line_index).unwrap_or(u32::MAX));
    let li = u32::try_from(line_index).unwrap_or(u32::MAX);
    Some(ToolEvent {
        session_path: path.to_path_buf(),
        session_id: session_id.to_string(),
        line_index: li,
        turn_index,
        tool,
        args_digest,
        result_status,
        had_error,
    })
}

/// Short stable digest over a JSON value. Uses FNV-1a 64 over the
/// canonical-JSON byte stream. Not cryptographic — we just need determinism.
fn digest(v: &Value) -> String {
    let canon = v.to_canonical();
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in canon.as_bytes() {
        h ^= u64::from(*b);
        h = h.wrapping_mul(0x100_0000_01b3);
    }
    format!("{h:016x}")
}

#[cfg(test)]
#[allow(clippy::expect_used, clippy::unwrap_used, clippy::indexing_slicing, clippy::panic)]
mod tests {
    use super::*;
    use std::io::Write as _;

    fn write_session(dir: &Path, name: &str, lines: &[&str]) -> PathBuf {
        let p = dir.join(name);
        let mut f = std::fs::File::create(&p).expect("create");
        for line in lines {
            writeln!(f, "{line}").expect("write");
        }
        p
    }

    #[test]
    fn parses_minimal_event() {
        let td = tempfile::tempdir().expect("td");
        write_session(
            td.path(),
            "sess-a.jsonl",
            &[
                r#"{"type":"tool","tool":"Bash","turn":1,"tool_input":{"command":"ls"},"result":{"status":"ok","exit":0}}"#,
                r#"{"type":"tool","tool":"Read","turn":2,"tool_input":{"path":"/tmp/x"},"result":{"status":"error","exit":1}}"#,
                "not-json",
                r#"{"type":"message","content":"hello"}"#,
            ],
        );
        let now: i64 = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| i64::try_from(d.as_secs()).unwrap_or(0))
            .unwrap_or(0);
        let events = collect_in_week(td.path(), (now - 60, now + 60)).expect("collect");
        assert_eq!(events.len(), 2);
        assert_eq!(events[0].tool, "Bash");
        assert!(!events[0].had_error);
        assert!(events[1].had_error);
    }

    #[test]
    fn digest_is_canonical() {
        let a = json::parse(r#"{"b":2,"a":1}"#).expect("parse");
        let b = json::parse(r#"{"a":1,"b":2}"#).expect("parse");
        assert_eq!(digest(&a), digest(&b));
    }
}

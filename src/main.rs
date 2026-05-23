//! mirror — CLI entry point.
//!
//! Subcommands:
//!   * `mirror run`       — sample, grade, aggregate, write journal.
//!   * `mirror show`      — print the journal for a given week.
//!   * `mirror patterns`  — placeholder for cross-week pattern surfacing
//!     (PRD Phase 1; v0.1 acknowledges and exits 0 with a notice).
//!
//! Argument parsing is hand-rolled (no `clap`) to keep `max_deps <= 12`.

#![allow(
    clippy::print_stdout,
    clippy::print_stderr,
    clippy::missing_errors_doc,
    clippy::module_name_repetitions,
    clippy::option_if_let_else,
    clippy::single_match_else,
    clippy::too_many_lines,
    clippy::unnecessary_wraps
)]

use std::collections::BTreeMap;
use std::env;
use std::fs;
use std::io::Write as _;
use std::path::PathBuf;
use std::process::ExitCode;

use mirror::aggregate::{self, Item};
use mirror::grade::{self, Grader};
use mirror::journal;
use mirror::json::Value;
use mirror::sample::{self, SampleConfig};
use mirror::transcript;
use mirror::week::{self, IsoWeek};

fn main() -> ExitCode {
    let args: Vec<String> = env::args().collect();
    match run(&args) {
        Ok(code) => code,
        Err(e) => {
            let mut stderr = std::io::stderr().lock();
            let _ = writeln!(stderr, "mirror: {e}");
            ExitCode::from(1)
        }
    }
}

fn run(args: &[String]) -> Result<ExitCode, String> {
    let sub = args.get(1).map_or("", String::as_str);
    match sub {
        "run" => cmd_run(args.get(2..).unwrap_or(&[])),
        "show" => cmd_show(args.get(2..).unwrap_or(&[])),
        "patterns" => cmd_patterns(args.get(2..).unwrap_or(&[])),
        "-h" | "--help" | "help" | "" => {
            print_help();
            Ok(ExitCode::from(0))
        }
        other => Err(format!("unknown subcommand '{other}' (try `mirror help`)")),
    }
}

fn print_help() {
    let mut out = std::io::stdout().lock();
    let _ = writeln!(
        out,
        "mirror — weekly self-evaluator for Claude tool calls\n\
\n\
USAGE:\n  \
  mirror run [--week YYYY-WW] [--sessions-dir DIR] [--out DIR] [--out-md PATH] [--grader-cmd CMD] [--seed N]\n  \
  mirror show [--week YYYY-WW] [--out-md PATH] [--journal-dir DIR]\n  \
  mirror patterns\n\
\n\
Phase 0: sampling, per-item grading, journal write. See PRD-self-evaluator.md."
    );
}

#[derive(Debug)]
struct RunOpts {
    week: IsoWeek,
    sessions_dir: PathBuf,
    out_dir: PathBuf,
    out_md: Option<PathBuf>,
    grader_cmd: Option<String>,
    seed: u64,
}

fn parse_run_opts(args: &[String]) -> Result<RunOpts, String> {
    let mut week_label: Option<String> = None;
    let mut sessions_dir: Option<PathBuf> = None;
    let mut out_dir: Option<PathBuf> = None;
    let mut out_md: Option<PathBuf> = None;
    let mut grader_cmd: Option<String> = None;
    let mut seed: u64 = 0;
    let mut i = 0;
    while i < args.len() {
        let arg = args.get(i).ok_or("internal index error")?;
        match arg.as_str() {
            "--week" => {
                week_label = Some(arg_val(args, i + 1, "--week")?);
                i += 2;
            }
            "--sessions-dir" => {
                sessions_dir = Some(PathBuf::from(arg_val(args, i + 1, "--sessions-dir")?));
                i += 2;
            }
            "--out" => {
                out_dir = Some(PathBuf::from(arg_val(args, i + 1, "--out")?));
                i += 2;
            }
            "--out-md" => {
                out_md = Some(PathBuf::from(arg_val(args, i + 1, "--out-md")?));
                i += 2;
            }
            "--grader-cmd" => {
                grader_cmd = Some(arg_val(args, i + 1, "--grader-cmd")?);
                i += 2;
            }
            "--seed" => {
                let raw = arg_val(args, i + 1, "--seed")?;
                seed = raw.parse().map_err(|_| format!("invalid --seed: {raw}"))?;
                i += 2;
            }
            other => return Err(format!("unknown flag '{other}'")),
        }
    }
    let week = match week_label {
        Some(s) => IsoWeek::parse(&s)?,
        None => week::now(),
    };
    let sessions_dir = sessions_dir
        .or_else(|| Some(default_sessions_dir()))
        .ok_or("missing --sessions-dir")?;
    let out_dir = out_dir.unwrap_or_else(|| PathBuf::from("./target/mirror"));
    let grader_cmd = grader_cmd.or_else(|| env::var("MIRROR_GRADER_CMD").ok());
    Ok(RunOpts { week, sessions_dir, out_dir, out_md, grader_cmd, seed })
}

fn arg_val(args: &[String], i: usize, flag: &str) -> Result<String, String> {
    args.get(i)
        .cloned()
        .ok_or_else(|| format!("flag {flag} requires a value"))
}

fn default_sessions_dir() -> PathBuf {
    let home = env::var("HOME").unwrap_or_else(|_| "/tmp".to_string());
    PathBuf::from(home).join(".claude/projects/-home-jsy")
}

fn default_journal_dir() -> PathBuf {
    let home = env::var("HOME").unwrap_or_else(|_| "/tmp".to_string());
    PathBuf::from(home).join("brain/mirror")
}

fn cmd_run(args: &[String]) -> Result<ExitCode, String> {
    let opts = parse_run_opts(args)?;
    // 1. Collect events
    let bounds = opts.week.bounds_unix();
    let events = transcript::collect_in_week(&opts.sessions_dir, bounds)
        .map_err(|e| format!("collect: {e}"))?;
    // 2. Sample deterministically
    let cfg = SampleConfig { seed: opts.seed, ..SampleConfig::default() };
    let sampled = sample::sample(&events, &cfg);
    // 3. Persist sampling.json
    fs::create_dir_all(&opts.out_dir).map_err(|e| format!("mkdir out: {e}"))?;
    let sampling_path = opts.out_dir.join("sampling.json");
    let manifest = build_manifest(opts.week, &sampled);
    fs::write(&sampling_path, manifest).map_err(|e| format!("write sampling.json: {e}"))?;
    // 4. Grade
    let grader = match opts.grader_cmd.as_deref() {
        Some(cmd) if !cmd.trim().is_empty() => Grader::from_cmd(cmd),
        _ => {
            let mut err = std::io::stderr().lock();
            let _ = writeln!(
                err,
                "mirror: no grader configured (--grader-cmd unset and MIRROR_GRADER_CMD empty); writing journal with null grades"
            );
            Grader::Null
        }
    };
    let items: Vec<Item> = sampled
        .iter()
        .map(|ev| Item { event: ev.clone(), grade: grade::grade_one(&grader, ev) })
        .collect();
    // 5. Aggregate + render
    let stats = aggregate::tool_stats(&items);
    let pats = aggregate::patterns(&items);
    let worst = aggregate::worst(&items, 3);
    let best = aggregate::best(&items, 3);
    let body = journal::render(opts.week, &stats, &pats, &worst, &best, items.len());
    let md_path = opts.out_md.clone().unwrap_or_else(|| {
        default_journal_dir().join(format!("{}.md", opts.week.format()))
    });
    if let Some(parent) = md_path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("mkdir journal: {e}"))?;
    }
    fs::write(&md_path, body).map_err(|e| format!("write journal: {e}"))?;
    // 6. One-line summary on stdout (machine-friendly).
    let mut out = std::io::stdout().lock();
    let _ = writeln!(
        out,
        "mirror — week of {}: {} sampled, {} patterns flagged. {}",
        opts.week.format(),
        items.len(),
        pats.len(),
        md_path.display(),
    );
    Ok(ExitCode::from(0))
}

fn cmd_show(args: &[String]) -> Result<ExitCode, String> {
    let mut week_label: Option<String> = None;
    let mut out_md: Option<PathBuf> = None;
    let mut journal_dir: Option<PathBuf> = None;
    let mut i = 0;
    while i < args.len() {
        let arg = args.get(i).ok_or("internal index error")?;
        match arg.as_str() {
            "--week" => {
                week_label = Some(arg_val(args, i + 1, "--week")?);
                i += 2;
            }
            "--out-md" => {
                out_md = Some(PathBuf::from(arg_val(args, i + 1, "--out-md")?));
                i += 2;
            }
            "--journal-dir" => {
                journal_dir = Some(PathBuf::from(arg_val(args, i + 1, "--journal-dir")?));
                i += 2;
            }
            other => return Err(format!("unknown flag '{other}'")),
        }
    }
    let week = match week_label {
        Some(s) => IsoWeek::parse(&s)?,
        None => week::now(),
    };
    let path = out_md.unwrap_or_else(|| {
        journal_dir.unwrap_or_else(default_journal_dir).join(format!("{}.md", week.format()))
    });
    match fs::read_to_string(&path) {
        Ok(s) => {
            let mut out = std::io::stdout().lock();
            let _ = out.write_all(s.as_bytes());
            Ok(ExitCode::from(0))
        }
        Err(_) => {
            let mut err = std::io::stderr().lock();
            let _ = writeln!(err, "mirror: no journal at {}", path.display());
            Ok(ExitCode::from(2))
        }
    }
}

fn cmd_patterns(_args: &[String]) -> Result<ExitCode, String> {
    let mut out = std::io::stdout().lock();
    let _ = writeln!(
        out,
        "mirror: cross-week patterns is Phase 1; not implemented in v0.1"
    );
    Ok(ExitCode::from(0))
}

fn build_manifest(week: IsoWeek, sampled: &[mirror::transcript::ToolEvent]) -> String {
    let mut root: BTreeMap<String, Value> = BTreeMap::new();
    root.insert(
        "schema".to_string(),
        Value::String("mirror.sampling.v1".to_string()),
    );
    root.insert("week".to_string(), Value::String(week.format()));
    root.insert(
        "sampled_count".to_string(),
        Value::Number(sampled.len().to_string()),
    );
    let items: Vec<Value> = sampled
        .iter()
        .map(|ev| {
            let mut m: BTreeMap<String, Value> = BTreeMap::new();
            m.insert(
                "session_id".to_string(),
                Value::String(ev.session_id.clone()),
            );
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
            Value::Object(m)
        })
        .collect();
    root.insert("items".to_string(), Value::Array(items));
    let mut s = Value::Object(root).to_canonical();
    s.push('\n');
    s
}

//! mirror — weekly self-evaluator for Claude tool calls.
//!
//! The library exposes the sampling, grading, aggregation, and journal-write
//! primitives used by the `mirror` CLI. Every IO-doing function takes its
//! filesystem roots as parameters so unit tests can drive the full pipeline
//! against tempdirs.
//!
//! Phase 0 scope (per agent/intent-card.json):
//! * read Claude Code session JSONLs for an ISO week,
//! * sample up to 10 tool-call events plus all error events,
//! * invoke a grader subprocess per item,
//! * write a markdown journal to `~/brain/mirror/<week>.md`.
//!
//! No network IO. No automatic memory mutations. mirror never invokes the
//! recall CLI's write subcommand or modifies the user's memory files;
//! AC5 is the compile-time enforcement of that promise.

#![cfg_attr(not(test), forbid(unsafe_code))]

pub mod aggregate;
pub mod grade;
pub mod journal;
pub mod json;
pub mod rng;
pub mod sample;
pub mod transcript;
pub mod week;

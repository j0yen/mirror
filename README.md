# mirror

> Claude has no feedback loop on whether it is getting better at its tool use and response habits on this laptop.

## Install

### One-liner

```sh
curl -fsSL https://raw.githubusercontent.com/j0yen/mirror/main/install.sh | bash
```

### Manual

```sh
git clone --depth 1 https://github.com/j0yen/mirror.git
cd mirror
./install.sh
```

Installs the `mirror` binary via `cargo install --path . --locked`. Requires `cargo` / `rustc 1.85+` and `git`. Built binary lands in `~/.cargo/bin/`.

## Why

Claude has no feedback loop on whether it is getting better at its tool use and response habits on this laptop. Build a weekly meta-skill (`mirror`) that samples ~30 tool-call items from the past week's Claude Code session JSONLs, grades each via a separate grader process so Claude does not self-grade, aggregates findings, and writes a markdown journal to ~/brain/mirror/YYYY-WW.md that surfaces patterns (sub-optimal tool choice, verbosity, missed memory updates).

## Build

```sh
cargo build --release
```

Produces `target/release/mirror`. Symlink into `~/.local/bin/` if you want it on `$PATH`.

## Usage

```sh
mirror --help
```

## Audience

Joe Yen (jyen.tech@gmail.com). Single-laptop personal use. Runs the `mirror` CLI weekly (manually or via cron) and reads the markdown output. Phase 0 = sampling + per-item grading + journal write; phases 1-4 are out of scope for v0.1.

## Acceptance criteria

This project was scaffolded from a PRD via the `autobuilder` pipeline. The MUST-level acceptance criteria are:

- **AC1**: `mirror run --week YYYY-WW --sessions-dir <dir> --out <path>` reads JSONL session files for the given ISO week, samples up to 10 tool-call events plus all events with non-zero exit/error, and writes a stable JSON sampling manifest to <ou...
- **AC2**: `mirror run` invokes a grader (a configurable command read from --grader-cmd or env MIRROR_GRADER_CMD) once per sampled item, passing the item context on stdin as JSON and parsing a strict JSON response with shape {verdict: ok|sub-optima...
- **AC3**: After grading completes, `mirror run` writes a markdown journal to ~/brain/mirror/<week>.md (path overridable via --out-md) that contains: (a) a `Mean scores by tool` table, (b) a `Patterns surfaced (>=2 occurrences)` section, (c) a `Wor...
- **AC4**: Sampling is deterministic given a seed: `mirror run --seed N` produces byte-identical sampling.json across two runs over the same input directory.
- **AC5**: `mirror` refuses to write recall memories or call out to recall itself: there is no code path that invokes `recall write` or modifies files under ~/.claude/projects/-home-jsy/memory/. Enforced by a compile-time string search test in test...

Each AC has a matching integration test under `tests/acceptance_ac<n>.rs`.

## Provenance

Built via the [`autobuilder`](https://github.com/j0yen/autobuilder) pipeline (PRD intake -> intent-card -> scaffold -> iterate-and-prove). Originally consolidated as a subdir of the [`wintermute`](https://github.com/j0yen/wintermute) monorepo; this standalone repo is a fresh-init snapshot for easier consumption and distribution.

## License

Licensed under either of:

- Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE))
- MIT license ([LICENSE-MIT](LICENSE-MIT))

at your option.

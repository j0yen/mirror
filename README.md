# mirror

A weekly self-evaluator for Claude's tool use: it samples a week of tool calls from the Claude Code session logs, has a *separate* grader judge each one, and writes a Markdown journal of the patterns it finds.

## Why it exists

Working on one laptop day after day, Claude has no way to tell whether its tool-call habits are getting better or worse. Each session ends and the evidence scrolls away. The problem with closing that loop the obvious way — having the model grade itself — is that self-grading is exactly the judgment you can't trust the model to make about its own work.

`mirror` separates the two roles. It samples the week's tool calls and hands each one to a grader process it does not control, then aggregates the verdicts into a journal you read. The thing being evaluated never scores itself, and by hard constraint it never writes back to memory — so an evaluation run can't quietly edit the record it's evaluating.

## Install

```sh
curl -fsSL https://raw.githubusercontent.com/j0yen/mirror/main/install.sh | bash
```

Or from a clone:

```sh
git clone --depth 1 https://github.com/j0yen/mirror.git
cd mirror
./install.sh
```

`install.sh` runs `cargo install --path . --locked`, putting the `mirror` binary in `~/.cargo/bin/`. Requires `cargo` / `rustc 1.85+` and `git`.

## Quickstart

```sh
mirror run --week 2026-24 --grader-cmd 'my-grader' --seed 1
```

This reads the JSONL session files for ISO week 2026-24 (default sessions dir `~/.claude/projects/-home-jsy`), samples up to ten tool-call events plus every event that errored, writes a `sampling.json` manifest, grades each sampled item, and writes a Markdown journal to `~/brain/mirror/2026-24.md`. It prints a one-line summary: how many items were sampled, how many patterns were flagged, and the journal path.

Read a week's journal:

```sh
mirror show --week 2026-24
```

The journal has three parts: mean scores by tool, patterns that recur at least twice, and the worst and best individual calls of the week.

## How it works

- **Sampling is deterministic.** `--seed N` makes two runs over the same input produce byte-identical `sampling.json`. The grading on top is only as deterministic as your grader, but the evidence selection isn't a source of noise.
- **The grader is external.** Set it with `--grader-cmd` or `MIRROR_GRADER_CMD`. `mirror` invokes it once per sampled item, passing the item context as JSON on stdin and parsing a strict JSON verdict (`ok` / `sub-optimal` / `error`) back. With no grader configured, it still writes the journal, with null grades — so you get the sampling even before the grader exists.
- **It cannot touch memory.** There is no code path that runs `recall write` or modifies files under the memory directory; a compile-time test enforces it.

## Status

Phase 0: sampling, per-item grading, and journal write — each MUST-level acceptance criterion has a matching integration test. Cross-week pattern surfacing (`mirror patterns`) is Phase 1; in this version the subcommand acknowledges itself and exits 0 rather than pretending to do the work.

## Where it fits

A personal-improvement loop alongside the `wintermute` agent tooling: `mirror` reads the same Claude Code session JSONLs other tools observe, but its job is retrospective judgment, not capture. It reads transcripts and writes a journal; it does not feed back into the agent's memory.

## Provenance

Built via the [`autobuilder`](https://github.com/j0yen/autobuilder) pipeline — PRD intake to intent-card to scaffold to iterate-and-prove. Argument parsing is hand-rolled rather than using `clap`, to keep the dependency count low. Originally a subdirectory of the `wintermute` monorepo; this is a standalone snapshot.

## License

Apache-2.0 or MIT, at your option ([LICENSE-APACHE](LICENSE-APACHE), [LICENSE-MIT](LICENSE-MIT)).

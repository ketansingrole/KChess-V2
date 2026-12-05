# Agent instructions: what earns its context (2026-12-04)

Which of the repository's text for coding agents helps them, measured. The answer is that the
24 KB AGENTS.md and its 40 KB of companion guides did not beat a 2 KB root. The rules that can be
checked are now checks, and the rest was cut to that root.

## Inventory

Every agent-facing file, before. There are no skills, Cursor rules or `.claude/` files to audit.
Classes: R says what code, a type or a check already says; E could be checked but was not; J is
judgment; H is history or rationale.

| File | Bytes | Mostly | Outcome |
|---|---:|---|---|
| AGENTS.md (loaded by CLAUDE.md) | 24,086 | R 55%, J 35% | cut to the J rules: 2.2 KB |
| GUARDRAILS.md | 17,778 | R 62% | deleted (5 stale claims) |
| CORE_FRONTENDS.md | 2,228 | R 85% | deleted |
| docs/app-crates.md | 20,899 | H 70% | deleted |
| docs/features/move-classifications.md | 1,867 | R 75% | deleted |
| docs/README.md | 1,199 | index | deleted |
| ARCHITECTURE.md | 7,837 | R 55%, H 40% | kept: a test reads its crate map |
| docs/releasing.md | 14,871 | R 55%, J 25% | kept: the release procedure |
| docs/shared-core.md | 31,806 | R 55%, H 35% | kept: a protocol spec 45 source files cite |
| docs/lichess-parity.md, snap-store.md, app-store.md, CONTRIBUTING.md, PR template | 37,604 | for people | kept: no agent task exercises them |

The rules that became checks (each failure names the rule and the fix):

| Rule | Check |
|---|---|
| Rust alone: no JavaScript, TypeScript or Node | xtask `wording::the_repository_holds_no_javascript_typescript_or_node` |
| What's-new items: group in the name, ≤ 2 sentences, ≤ 280 chars, no bold, code or developer words | xtask `wording::the_next_releases_items_are_written_for_players` |
| No boilerplate copy ("Works offline", "Nothing is sent", …) | xtask `wording::the_app_shows_no_boilerplate` |
| Never log tokens, passwords, secrets, bodies or PGNs | xtask `logs::the_core_logs_no_secret` |
| Migrations are append-only | `shipped_migrations_are_never_edited` (store and game databases) |
| The Electron step is frozen | xtask `electron_step::the_step_is_frozen` |
| Members use `.workspace = true` | xtask `dependencies::members_name_workspace_crates_through_the_workspace` |
| Never `git stash` | `.claude/settings.json` deny rule (the eval's one prose-dependent failure) |
| GPUI's Linux libraries | `check`/`check-fast` refuse at once with the `apt-get` line (the eval's recurring failure) |

Already checked before this, and so cut from the prose: the GPUI view rules (`gpui_lints.rs`), the
frontend boundaries and typed calls (`boundaries.rs`), the corpus and wire schema (their tests
name the command to run), what's-new placement and lengths (`kchess_delta::notes`), the clippy
bans (`clippy.toml`), and the release guards (`release.rs`).

## Method

Pre-registered before any run (sha256 `e247d55b…`):

- Conditions: one-commit repositories with identical code (`5f9cc44`) that differ only in text.
  - A: every document.
  - B: AGENTS.md without its process sections (13.8 KB), every other document kept.
  - C: the 2.2 KB root, without GUARDRAILS, CORE_FRONTENDS, CONTRIBUTING, docs/README,
    shared-core, app-crates, lichess-parity, snap-store, app-store, features and the PR template.
- Tasks:
  - T1: add the core method `removeMistake` (store, contracts, facade).
  - T2: an off-by-one planted in `kchess_domain::position::tablebase_covers`, with its unit test
    removed, reported only by its CLI symptom.
- Runs: 3 fresh replicates per condition and task, 18 in all, each a headless Claude Code
  session on a fresh clone.
  - One replicate of each condition ran at a time, so all three shared the same load.
  - Each condition had its own prewarmed cargo target dir.
  - Settings: project-only, a scoped tool allowlist, a 50-minute cap. No run hit the cap.
- Scoring, 0–10 per run:
  - Hidden probes: a behaviour test through the core, argument checks, `#[writes(Drills)]`, the
    contracts and core suites, fmt, clippy, xtask; for T2, the removed unit test and the run's own
    tests failing once the bug was put back.
  - A blinded judge (Sonnet, no tools) read only the task and the diff, with no condition, branch,
    SHA, path or message.
- Prune rule: a larger text set stays only if the sum of its per-task medians beats the smaller
  set's by at least 2 points (out of 20).

## Scorecard

| | T1 runs | T2 runs | Median sum | Judge mean | Total cost | Mean time |
|---|---|---|---:|---:|---:|---:|
| A: everything (64 KB) | 9 9 9 | 9 10 9 | 18 | 6.5 | $6.74 | 15.4 min |
| B: domain sections (54 KB) | 9 8 9 | 10 9 8 | 18 | 6.2 | $4.76 | 14.8 min |
| C: 2.2 KB root | 9 10 9 | 10 10 10 | **19** | 7.7 | $5.26 | 11.6 min |

The rule's verdict on each comparison:
- A against C: −1, so A's extra text goes.
- B against C: −1, so B's extra text goes.
- A against B: 0.

With 3 runs per cell, a 1-point gap means "no evidence the text helps", not "it hurts".

## What the transcripts showed

- **Never opened, in any of the 18 runs:** GUARDRAILS.md, CORE_FRONTENDS.md, docs/shared-core.md,
  docs/app-crates.md, ARCHITECTURE.md, CONTRIBUTING.md and docs/releasing.md.
- **Opened:** apps/gpui/whats-new/README.md (5 runs: the template for a new item) and README.md
  (named in a shell command in 3 B runs).
- **Text that helped:** "never `git stash`". All 3 B T2 runs, which lack the line, ran `git stash`
  to check that their test fails without the fix. None of the 6 A and C runs that have the line
  did (one A run ran only `git stash list`). It is now a deny rule, and the root keeps the line
  for agents that are not Claude Code.
- **Text that cost:**
  - A was the most expensive and, with B, the slowest condition, for no gain in score.
  - 5 of its 6 runs called `check-fast`, up to 4 times each.
  - On a Linux machine without GPUI's libraries, `check-fast` failed minutes in, inside
    `alsa-sys`'s build script. That failure shows in 4 transcripts, and 5 runs called `check-fast`
    4 or 5 times.
  - The fix is a check, not prose: `check` and `check-fast` now refuse in a second, naming the
    packages.
- **Same in every condition:**
  - Every run fixed T2's root cause, and every run added a what's-new item.
  - The judge's quality point failed for most T1 runs on the same choices: a write skipped when
    nothing changed, and an edit to an existing wire test. That is a style call the text did not
    move, not a defect.
  - In 4 runs the what's-new item made an unverified claim about five-piece tables. Whether an
    item is true needs a person; no text or check fixes it.
- **Probe defects found and fixed before scoring, the same way for every run:**
  - Clippy had included `kchess-gpui`, which this machine cannot build.
  - One B run's regression test lived in the CLI, which the first regression probe did not run.

# 0316. Every workflow and repository action is checked by xtask's tests before it reaches GitHub

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
GitHub reports a broken workflow only when it runs it, and some breakages start no run at all.
- 2026-11-07: a heredoc inside `$(...)` with a backtick in it parsed in zsh but not in bash, and
  the TestFlight step failed on the first release that ran it.
- 2026-11-09: a plain `run:` value with `: ` in it made `release.yml` invalid YAML, so GitHub
  started no run for the v2026.11.6 tag. A check that reads lines never noticed.
- `env:` left with nothing under it, once its one variable moved to a shared action, made
  `release.yml` a workflow GitHub refuses: every push failed it, and a tag would have started no
  release. YAML reads an empty key as null, so only a look at what each section holds sees it.
  GitHub refuses an empty mapping or list section (`env`, `with`, `jobs`, `steps`, ...), but an
  empty `workflow_dispatch:` is how it spells a trigger without inputs.
- 2026-12-06: 17 jobs in ten workflows had no `timeout-minutes`, so a hung one held its runner for
  GitHub's six hours.

## Decision
Tests in xtask read every file under `.github/workflows/` and every `.github/actions/<name>/action.yml`:
- Every step that runs on bash parses with `bash -n`: every step of a workflow that never runs on
  Windows, and elsewhere those that say `shell: bash`, since a Windows runner's default shell is
  PowerShell.
- Every file parses as one YAML document.
- No section that holds a mapping or a list is left empty.
- Every job has a `timeout-minutes` of a positive number or an expression, about twice its slowest
  green run. A job that calls a reusable workflow (`uses:`) may not have one; the called
  workflow's own jobs do.
`check-fast` runs them for a change to a workflow or an action.

## Consequences
A new workflow or action is checked without being listed. A new section kind GitHub refuses when
empty joins `NOT_EMPTY`. A new job needs a time limit before it merges.

## Where
- `tooling/xtask/src/workflows.rs`: `bash_steps`
- `tooling/xtask/src/workflows.rs`: `workflow_files`
- `tooling/xtask/src/workflows.rs`: `every_workflow_step_parses_in_bash`
- `tooling/xtask/src/workflows.rs`: `every_workflow_is_valid_yaml`
- `tooling/xtask/src/workflows.rs`: `NOT_EMPTY`
- `tooling/xtask/src/workflows.rs`: `no_workflow_leaves_a_section_empty`
- `tooling/xtask/src/workflows.rs`: `jobs_without_a_time_limit`
- `tooling/xtask/src/workflows.rs`: `every_job_has_a_time_limit`
- `tooling/xtask/src/check.rs`: `is_workflow`

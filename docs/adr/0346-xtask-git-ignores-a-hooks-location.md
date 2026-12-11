# 0346. Git run by xtask finds its repository from its own folder, not a hook's variables

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
A Git hook sets the variables that tell Git which repository to use (`GIT_DIR`, `GIT_WORK_TREE`
and the others) for its own repository; from a worktree, `GIT_DIR` is the absolute path of the
shared one. On 2026-11-10 a test's `git init` in a temporary folder, run by the pre-push hook,
re-initialized the real repository as bare.

## Decision
`without_git_location` removes every one of those variables (`GIT_LOCATION`) from a command, and
every Git that xtask runs in a folder (`git_in`, behind `git`) goes through it, so it and any Git
it runs find the repository from that folder.

## Consequences
A command that runs Git, or runs a tool that does, in a folder other than the caller's own starts
from `without_git_location`. A new location variable Git reads joins `GIT_LOCATION`.

## Where
- `tooling/xtask/src/util.rs`: `GIT_LOCATION`
- `tooling/xtask/src/util.rs`: `without_git_location`
- `tooling/xtask/src/util.rs`: `git_in`
- `tooling/xtask/src/util.rs`: `git_finds_its_repository_from_its_folder_not_a_hooks_variables`

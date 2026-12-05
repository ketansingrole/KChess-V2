# AGENTS.md — instructions for AI coding agents working in this repo

KChess is Rust: the app (`apps/gpui`, GPUI Kit), the command line (`apps/cli`), the headless core
(`crates/`) and the tooling (`tooling/xtask`, run as `cargo xtask <command>`). There is no
JavaScript, TypeScript or Node in the repository; do not add any.

## Fix the root cause, never only the symptom

Always. This holds for a failing or flaky test, a failing check, a slow job or build, a broken pull
request (Dependabot included), bad config and a measurement that surprises you.

- Find out why it happens before changing anything: measure or reproduce until the cause is known,
  not guessed, and say so plainly while it is still a guess.
- Change what causes it. Raising a timeout, retrying, skipping, ignoring, excluding, closing or
  reverting hides the cause; offer one only as a named stopgap beside the real fix.
- Examples: a test that timed out on Windows was a real bug, core close not waiting for its
  analysis to end, which a longer timeout would have hidden. Dependabot once moved every
  `taiki-e/install-action` pin to one tool's tag commit, so every step installed that tool; the
  fix was one pinned release with a `tool:` input, not closing the pull request.

## Landing changes

- Code reaches `main` through a pull request, so CI tests it on macOS, Windows and Linux before
  it lands. The local check runs only on this Mac and cannot see platform-only failures: all six
  red runs on `main` from 2026-10-29 to 2026-11-06 passed here first.
- The user decides when a pull request opens. Work on a branch in your own worktree and commit
  each change there as you go, so the user can try it and steer it first. Push and open the pull
  request only when the user asks (or types `/ship`); an unattended run leaves its branches
  unpushed and lists them in its report. Asked for only some of the work, put those commits on a
  fresh branch from `origin/main`, and say first when they do not split cleanly. Until it is in a
  pull request, the work has not run on Windows or Linux: say so when reporting it.
- Before opening or updating the PR, run `cargo xtask check-fast`. CI runs the full check, so
  you do not need `cargo xtask check` for a PR.
- When CI fails, read every failed job (`gh run view <id> --log-failed`) and fix them all in one
  push: each push restarts the whole run and cancels the one before it. A run whose only failures
  are jobs GitHub found no runner for is tried again by the Runner retry workflow
  (`cargo xtask runner-retry`): its jobs run again once, or a merge queue batch is queued again.
- Once the PR is open, carry on. Mergify's merge queue (`.mergify.yml`) merges it: the user's
  pull requests join it once CI is green, others with a `@mergifyio queue` comment, and the
  `hold` label keeps one out. Do not rebase a green pull request onto a newer `main` by hand;
  the queue tests it on top of `main` and merges it. Do not turn on GitHub auto-merge. Fix
  failures with new commits on the branch, not on `main`. Watch CI in the background
  (`gh run watch <id> --exit-status` with the tool's background mode); do not sit idle on it
  unless the next step needs its result.
- Documents-only changes go through a pull request too: CI skips its heavy jobs for them, so they
  merge in a minute. GitHub refuses every push straight to `main`, from anyone: its rulesets
  require the `ci-passed` check (all of `ci.yml`) and forbid force-pushing or deleting `main` and
  moving or deleting `v*` tags. Never turn a ruleset off or add a bypass to get past it.

## Releases and tags

Read [the release checklist](docs/releasing.md#release-checklist) before any release work:
versions, tagging, verification and assets.

- Creating a release means preparing a **draft**. Publish only when the user asks. A request to
  fix code, build installers or reduce size does not authorize creating or pushing a tag.
- Versions come from `cargo xtask release-version` (`YEAR.MONTH.COUNTER`, UTC month). Never pick
  one by hand from stale tags. It writes the items in `apps/gpui/whats-new/` under `## Unreleased`
  in `apps/gpui/WHATS_NEW.md`, dates that section and deletes the files; it refuses a release
  with no items or no summary. Never invent notes to get past it: write what the release brings.
- Release only a green commit on `origin/main`, after `cargo xtask release-verify`. Push only that
  tag. Never force-push, move, reuse or delete a release tag.
- A published release is permanent: ship fixes in the next version. Replace assets only while
  the release is a draft, and never bypass the `attach-draft-release` guard.
- Keep the installer names, the Windows GUID, the install layouts, the `.deb` name and
  `/opt/KChess`, and the Snap name (`tooling/xtask/src/package`): installed apps update through them.
- Electron installs update to the frozen 2026.11.4 release through the manifests every release
  writes (`cargo xtask electron-step`, `tooling/xtask/src/electron_step.rs`); don't change that step.

## Running the app

- Check UI behaviour headless first: the end-to-end tests (`cargo test -p kchess-gpui e2e::<area>`)
  drive every page without a window. Start the real app only for what they cannot show.
- `cargo xtask app` builds and starts the app in the background on the scratch profile
  `.data/gpui-profile` with a native Stockfish (fetched into `.data/stockfish` once), prints its
  PID and logs to `.data/gpui.log`; `cargo xtask app --stop` stops it by that PID. It refuses a
  real profile. `cargo run -p kchess-gpui` also works, once `cargo build -p kchess-service` has
  built the core service it runs beside it: the app links no core of its own, except in its tests
  and with `--features embedded-core` (the benchmark) (`tooling/macos-dev-runner.sh` signs it on
  macOS with a stable identity, so the keychain remembers it, and runs a debug build from
  `target/debug/KChess.app`, so Mission Control shows its icon); never point a development run at
  the real profile (`~/Library/Application Support/KChess`): set `KCHESS_USER_DATA_DIR` to a
  scratch folder, and `KCHESS_ENGINE_PATH` to a native Stockfish.
- `cargo xtask app --watch` stays in the foreground and rebuilds and restarts the app on every
  save under `apps/` and `crates/`, back on the same page, with the old app kept open until the
  build succeeds. Views are compiled, so there is no reload without a restart.
- `cargo xtask voice-runtime debug` stages the speech helper with libvosk for a debug build;
  `cargo xtask app` does it when the helper is missing or older than the build.
- `cargo run -p kchess-cli -- --help` is the command line; it shares the profile's core with a
  running app through the core service (`docs/shared-core.md`).
- Driving the app with synthetic input: start it by PID and check that PID is frontmost before
  every click or keystroke; stop it with `kill <pid>`, never by binary path.
- `screencapture` triggers a macOS screen-recording permission prompt for the host on first use
  — prefer AppleScript process checks and reserve screenshots for visual layout verification.
- Do not edit generated output: `target/`, `apps/gpui/dist/`. App icons live in
  `apps/gpui/build/` and are generated by `cargo xtask app-icon` — change
  `tooling/xtask/src/app_icon.rs` and re-run it rather than editing the images. Only original or clearly open-licensed artwork may go
  in this repo (see `THIRD_PARTY_NOTICES.md`).

## UI copy and information density

- Keep the interface quiet: show only text needed to identify an action, make a decision,
  understand the current state, or recover from a problem. Apply this across every page,
  panel, dialog, empty state, and settings section when creating or changing UI.
- Do not add permanent boilerplate such as “Internet required”, “No account needed”,
  “Works offline”, “Nothing is sent”, or explanations of obvious buttons and settings.
  Show connection or account guidance only when it actually blocks the current action.
- Use one clear label per action. Avoid repeating a heading in a description and again
  in the button. Prefer useful empty-state actions over paragraphs of onboarding copy.
- Keep real state and consequences: game status, scores, progress, errors, unsaved work,
  destructive-action warnings, rated-result effects, privacy choices, and download sizes.
  Explain non-obvious behavior briefly where the user makes that choice; put optional
  instructions in tooltips or expandable help instead of permanent body text.
- Settings labels and choices should stand on their own. Remove hints that merely
  paraphrase them; retain concise hints for non-obvious effects or tradeoffs.
- Remove unnecessary copy from the source rather than hiding it. Preserve accessible
  names, roles, labels, and live status/error announcements. Update affected
  tests to verify actions and state rather than require discarded explanatory copy.
- Never send people to a website to finish something KChess can do itself.

## What's new

`apps/gpui/WHATS_NEW.md` is what people see before an update installs and after it, in the app,
on the GitHub release and in the App Store. Its readers play chess; they are not developers.

- Each section opens with a summary: two or three sentences on what the release is about, 400
  characters at most. The `## Unreleased` summary is written when the release is prepared;
  `release-version` refuses a release without one.
- Then its items, each under `### Added` (something you can do now), `### Changed` (something
  that works differently or better) or `### Fixed` (something that went wrong and no longer
  does). A change a player would notice adds its item in the same pull request as a file of its
  own in `apps/gpui/whats-new/`, `<name>.added.md`, `.changed.md` or `.fixed.md`, holding the
  sentence alone (its README). Never add a line under `## Unreleased`: two open pull requests
  that each did conflicted, and the app's tests refuse it.
- Each item is one plain sentence, two at most, saying what the app or a screen now does:
  "The Database page lists the games in your databases." "Voice input no longer freezes
  KChess." Write as you would tell a friend who plays chess: everyday words, "you" for the
  player, the app's own names for its screens and buttons. No bold titles.
- Never mention code, crates, modules, files, APIs, PRs, refactors, tests, CI, tooling, builds,
  benchmarks, audits or formats a player has no reason to know. Explain a chess term only when
  the feature is that term (Crazyhouse: "captured pieces join your side").
  - Not: "Spaced repetition for the repertoire trainer (SM-2 scheduling)."
  - But: "The opening trainer brings back the moves you got wrong until you remember them."
  - Not: "Fix memory leaks found by retention benchmarks."
  - But: "KChess uses less memory over long sessions."
- Keep each item to 280 characters at most (the app's tests refuse longer). Fixed lists only the
  few fixes a player notices most and ends with "Many smaller fixes."
- Only what is in the build and works. Changes with nothing a player would see (internal,
  tests, docs, tooling) add nothing.
- Extend an existing item (its file) when a later change grows the same feature. Never edit a dated
  section: a published release's notes are permanent too. Sections released before the groups
  keep their `- **Title**: text` lines.

## Reuse existing UI and behavior

- Before building a new UI or interaction, inspect existing views and equivalent
  screens. Reuse their components, widgets and behavior wherever possible.
- If an existing implementation is page-local, extract it into a shared component and
  migrate both uses. Improve the shared component to support the new use case before
  introducing a separate implementation. Keep related surfaces consistent in density,
  accessibility, keyboard behavior, previews, and settings.
- Create a separate implementation only when the existing component cannot reasonably
  fit the new use case; explain the concrete constraint. Do not duplicate functionality
  merely because it appears on a different page.

## Writing GPUI views

The app is GPUI (`gpui_kit::*` re-exports it). The mistakes below compile and then fail at run
time. `cargo xtask lints` finds the first three, a failure shown but not logged and a core call's failure thrown away, from the syntax (`tooling/xtask/src/gpui_lints.rs`;
`check-fast` runs it when an app source changed): a line that must stay says why on the line
before, `// gpui-lints: allow(<lint>) <reason>`.

- `render` only reads. Never `cx.notify()`, `entity.update(…)` or `self.field = …` directly in
  `render`: it asks for another frame every frame, or changes state while drawing it. Change
  state in the handler or task that learned of the change, and `cx.notify()` there; a closure
  built in `render` (`cx.listener(…)`, `on_click`) runs later and may. A helper that `render`
  calls is held to it too: `e2e::stability`'s `nothing_notifies_while_drawing_*` draw every page
  and name the line of any view notified while drawing (a Select told its items, say).
- The main thread never waits. A call to the disk, a process, the clipboard or the core in a
  frame or handler blocks every window: run it with `cx.background_spawn` and adopt the answer in a
  `cx.spawn`. A wait that must stay on the main thread is marked `slow_calls::call` (GUARDRAILS.md).
- Never update an entity inside its own `update`: GPUI panics on the reentrant borrow. Use the
  inner `cx` the closure gives, never the outer one.
- A `Task` is cancelled when dropped. Keep it in a field (`work: Option<Task<()>>`, replaced to
  cancel the previous run), await it, or `detach()` it; a `Subscription` likewise lives in a
  `_subscriptions: Vec<Subscription>` field.
- A spawned closure holds `WeakEntity` (`cx.spawn(async move |this, cx| …)`): the view may close
  before it resumes, so its `update` returns `Err`, which is expected and is the one result that may
  go unread (`.ok()`). Every other failure is returned or logged: `kchess_ui_app::log::ResultExt`
  (`.log_err()`, `.warn_on_err()`) logs it with its file and line, never `let _ =`. A page loads
  from the core through `kchess_ui_app::loading::Loading` (`load`, or `start` and `settle`), or,
  for what it shows from the profile, `kchess_ui_app::live::Live` (GUARDRAILS.md): the
  latest request's answer alone counts, and a failure it shows is logged too; a failure shown
  outside one goes through `loading::failure`.
- A kit button is at least `.small()` (24 px): `.xsmall()` is 20 px, too small a target, and
  `cargo xtask lints` refuses it (`small_target`); `widgets::text_button` is the one that reads as text.
- A kit button is named by `.label` or `.accessibility_label`; text drawn as its child names nothing,
  and the lints refuse a button with neither (`unnamed_button`). `widgets::trailing_icon` names one
  whose icon follows its text.
- Strings that never change are `SharedString::new_static("…")` or `&'static str`, not
  `"…".into()` or `format!` in `render`.
- Tests drive time with GPUI's executor (`cx.background_executor().timer(…)`, `run_until_parked`),
  not `std::thread::sleep`, so they stay deterministic. A test that sends events in a random order
  takes its seed from `kchess_testkit::random` (`SEED=<n>` replays a failure).

## Architecture and regression ownership

- The headless core (`crates/kchess-core`) owns credentials, networking, privileged files,
  documents and engine processes; it never depends on a frontend. Frontends (the app, the CLI)
  call it by `CoreApi` method name and subscribe to its events, usually through the profile's
  shared core service (`crates/kchess-service`, `docs/shared-core.md`); host capabilities they
  answer go through `host:request`. A new method is one declaration in `core_api!`
  (`kchess-contracts/src/core_api.rs`): its name, each argument with its type, which is its check
  (`kchess_contracts::check::Validate`), its answer, its assistance gate and the profile areas it
  writes. That makes its typed call, its row in `METHODS` and its method on the area's trait,
  which the core implements in `crates/kchess-core/src/facade/`. Events are `CoreEvent` variants
  (`kchess-contracts/src/events.rs`). Every method's arguments and answer must read back from
  their JSON unchanged (`kchess-contracts/tests/calls_corpus.rs`, on a sample of a call the
  tests made): after adding a method or changing its shape, run `cargo xtask calls-corpus`.
  Every type an argument, answer or event holds, `kchess-domain`'s too, is in the wire schema
  (`kchess-contracts/wire_schema.json`, `docs/shared-core.md`): it derives `schemars::JsonSchema`,
  and after changing one's JSON (a field, a rename, a tag), run `cargo xtask wire-schema` and
  commit the file. Its hash is in the protocol fingerprint, so builds whose wire differs never
  share a core.
- Frontends call the core with typed calls (`kchess_contracts::calls`, `AppCore::request`). A
  call by name (`call("…")`) is only for the plumbing in `core.rs`; xtask's `boundaries` test
  refuses it elsewhere. Every method's answer has its contract type in `core_api!`.
- Data that crosses the core boundary, and data a frontend reads, has a type: a contract type
  (`kchess_contracts::types`), or a struct of the frontend's own for what it prints or keeps,
  never a `serde_json::Value` read by key or a `json!({ … })` built by hand. Clippy refuses
  `serde_json::Value` (`disallowed-types`, `clippy.toml`); it cannot refuse `json!` or
  `serde_json::Map`, which schemars' derive expands to, so review keeps those out. JSON stays only
  where it is the right type: transport frames, `call`'s pass-through, serde plumbing and the
  crates whose job is JSON (the core, the domain's stored documents, the stand-in Lichess), each
  allowed at its crate root with its reason. A use elsewhere that must stay says why on it with
  `#[expect(clippy::disallowed_types, reason = "…")]`; tests allow it at the crate's root.
- Frontends import `CoreError`, `ErrorKind` and `Level` from `kchess-contracts`. Only the files
  that start, configure or host the core name `kchess_core`: xtask's `boundaries` test holds the
  list (`tooling/xtask/src/boundaries.rs`, run by CI). Add to it only for host wiring, never to
  reach a service. The app's own HTTP is the updater (`crates/kchess-updater`, which replaces the app) and
  Lichess's pictures (`remote_image.rs`), neither with a login; any other download (the engine,
  the puzzle database, the voice model) is a core method with a progress event.
- Pure chess and training rules live in `crates/kchess-domain`, called as typed functions;
  game sessions as frontends drive them in `crates/kchess-games`. View preferences (tabs, sort
  orders, layout) are the core's (`viewPreferences`), so every frontend opens a page as it was
  left. A new one is one line in `view_preferences!` (`kchess-contracts/src/types/view_preferences.rs`):
  its field, its change's variant, its type and its stored name, which never changes once shipped.
- `tests/rules_corpus.rs` (kchess-domain) pins every rules method to answers recorded from the
  former TypeScript suites; rewrite it (`KCHESS_WRITE_CORPUS=1`) only for an intended behaviour
  change.
- `UciController` (`crates/kchess-core-engine/src/engine/uci.rs`) owns UCI deadlines and pipes; acquire
  the shared engine scheduler (`EngineContext::lease`, `engine/mod.rs`) before configuring search
  threads and release it on every path. Cancellation must reach the search, not merely discard
  its result. Infinite analysis has no runtime deadline, but startup/readiness/stop remain bounded.
- Preserve root FEN plus move history for repetition context. Analysis caches distinguish
  completed/interrupted/failed output and engine/context/client identity. Do not mark
  interrupted output as complete.
- The Rust puzzle service (`crates/kchess-core/src/puzzles`) is the only owner of `puzzles.db`.
  Failed or cancelled replacements retain the previous transaction and metadata; migrations are
  append-only.
- The core's library (`crates/kchess-core-store/src/store/library.rs`) owns studies, played games,
  mistake drills, unfinished sessions, joined tournaments and repertoire notes as bounded,
  versioned documents with semantic move validation. PGN edits must preserve headers, results,
  variations, comments and NAGs.
- Lichess stream events are authoritative. Connection recovery must retain the playing account
  and reject stale epochs. Never retry an ambiguous move mutation automatically, and never expose
  engine/review/explorer assistance during a live human game.
- Use deterministic local HTTP/stream fixtures. The app's end-to-end tests (`apps/gpui/src/e2e`)
  drive the whole app headless.

## Executable guardrails

- Read GUARDRAILS.md for the verification ladder.
- Test in tiers. While editing, run `cargo xtask check-fast` (format, lints and the tests of the
  packages changed since main and of every package depending on them); add `--slow` for a change
  to timing, ordering or threads, or a test flaky on CI: it runs them as on a CI runner and the
  changed tests 10 times over (GUARDRAILS.md). Run tests with `cargo nextest
  run` (`cargo install cargo-nextest`; `.config/nextest.toml`): it runs test binaries in parallel
  where `cargo test` runs them one at a time. The app's tests are the exception: one binary whose
  tests each start GPUI, faster under `cargo test -p kchess-gpui`. CI runs the full `cargo xtask check` on the pull
  request. Packaging changes
  also need `cargo xtask package` on the platform they touch; CI then packages and runs the Windows
  upgrade (`ci.yml` `changes`). It builds the Snap only on main's nightly run and on a run by hand
  (`gh workflow run ci.yml --ref <branch>`): run that before merging a Snap change.
- Run anything that may take over a minute (`cargo xtask check`, the app's tests, packaging) in
  the background with its output in a file, and read the result when it finishes. Never wait in
  a loop (`sleep`, `until grep …; do sleep`, `while pgrep`): the tool reports when a background
  command ends, and `gh run watch` in the background reports when a CI run ends.
- A background command that waits for input or hangs never ends, so its report never comes: a
  local `cargo xtask check` once sat at a `[Y/n]` prompt for four and a half hours. Start each
  long run with no input (`</dev/null`). Once it has run longer than it usually takes, or when you
  pick work up again after a break or a summarised conversation, look at whether its output file
  is still growing; when it has stopped, find out why and fix that, then start it again. Commands
  that `cargo xtask` starts already get no input (`tooling/xtask/src/util.rs`), so a tool that
  asks a question fails instead of waiting.
- Every hang has a deadline. A command `cargo xtask` runs is stopped once it prints nothing for 20
  minutes (`KCHESS_QUIET_MINUTES` for a step known to be quieter), its downloads give up on a
  server that stops sending, and each CI job has a `timeout-minutes` about twice its slowest
  green run. A new step or job comes with its limit.
- The development shell is zsh on macOS. Quote globs and `grep --include` patterns (an unmatched
  glob is an error in zsh), and do not call `timeout`, which macOS lacks: use the tool's own
  timeout or run the command in the background.
- Several agent sessions often work in this repository at once, each in its own worktree. Never
  use `git stash` (one stash list serves every worktree, so a pop can take another session's
  work); keep work in progress as commits on your own branch, and never commit in a checkout or
  on a branch another session is using.
- Each worktree builds its own `target/` (6–37 GB). Remove your worktree (`git worktree remove
  <path>`) once its branch has merged, and each agent worktree you started once you have taken
  its work. The sweep that `check-fast`, `check` and `app` run first also deletes the build
  folders of other worktrees nobody is building in (`tooling/xtask/src/worktrees.rs`), and
  refuses a build when under 15 GB is free.
- Bug fixes must retain a regression for the concrete failure sequence. When generated
  tests expose a failure, preserve its replay seed/path and a focused reproducer.
- Do not lower the coverage floors (`tooling/xtask/src/check.rs`) without a measurement that
  explains the drop.
- CI's `typos` job checks spelling in code and documents. Fix a real typo; add a word to
  `_typos.toml` only when it is a name, chess notation or deliberate test data, with its reason.
- A member names another workspace crate as `kchess-core.workspace = true`; its path is in the
  root `Cargo.toml` `[workspace.dependencies]`. A new crate adds its line there too.

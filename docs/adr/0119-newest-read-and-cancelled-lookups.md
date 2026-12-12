# 0119. Only a surface's newest profile read is shown, and a lookup a newer one replaces is cancelled in the core

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
A surface that reads the profile can start a new read before the last one answered, and can make
a local change while a read is in flight; the older answer would then be shown over newer data.
A change whose answer carries the data too (a sync's) goes stale the same way once a later local
change is shown. Separately, on 2026-11-15 a cloud evaluation that the next position replaced kept
running in the core, because the app's call ran detached on the core's runtime.

A game database's position lookup may replay a million games, so a lookup the explorer replaces
must stop in the core, not run to the end.

Practice → Endgames loads the finished runs, the drills due again and your endgames
on each way back to the courses, and the core answers those reads in any order. A read started
before a drill was solved again, answered last, brought back the Missed endgames card.

Each computer game checks for its variant's engine, and the core answers those checks in any
order. A restored Atomic game's check, answered after a new Standard game's, showed the engine
missing.

The ChatGPT connection's status is read by `Ai::refresh` and also left by every connect,
disconnect and choice of model; the core answers all of them in any order. A status read started
before a disconnect showed ChatGPT connected again, and one started before a choice undid it. Two
choices answered the other way round kept the first.

## Decision
- `Reads` numbers each read and counts local changes: an answer to a read that is no longer the
  newest is dropped (`Answer::Superseded`), and one started before a local change is read again
  (`Answer::Again`). `Reads::edits` and `Reads::edited_since` tell whether a change's own answer
  is out of date, without making the reads in flight stale.
- `CoreBridge::lookup` (and `AppCore::lookup`) runs a call that a newer one replaces with an abort
  handle: dropping the future before its answer aborts the task, which drops the core call and
  cancels it in the core.

A page keeps the wait for its latest request's answer, and for the requests that follow from that
answer, in its `Epoch` (`Epoch::hold`, `Loading::hold`) rather than detaching it: the next request
(`Epoch::start`, `Epoch::invalidate`, `Loading::start`, `Loading::stop`) drops the held waits,
which cancels them, so a superseded load stops instead of running on for an answer nobody reads; a
read made with `AppCore::lookup` is then cancelled in the core too. `Loading::load` and
`Loading::load_reply` hold their wait this way.

`Ai` keeps three epochs: `reads` for status reads, `writes` for connect, disconnect and choose
(only the latest write's answer is adopted), and `model_reads` for the model list. An adopted
write invalidates `reads`, so every status read started before it is dropped; a status that is not
connected invalidates `model_reads` and clears the models.

## Consequences
A lookup's caller must drop the old future when it starts a new one, or the work goes on. Calls
made with `request` still run to the end when dropped.

Only reads are held. A write must finish, so its wait is detached, never held.

## Where
- `crates/kchess-ui-app/src/core.rs`: `Reads`, `Read`, `Edits`, `Answer`, `CoreBridge::lookup`, `AppCore::lookup`, `run_on`, `AbortOnDrop`, `tests::a_dropped_lookup_stops_its_work`
- `crates/kchess-ui-explorer/src/lib.rs`: `PositionExplorer::lookup` (`lookup_task`, dropped when a newer lookup starts)
- `crates/kchess-page-analysis/src/engine.rs`: `AnalysisPage::ask_cloud` (`cloud_task`, replaced
  by the next position's lookup)
- `crates/kchess-ui-app/src/loading.rs`: `Epoch::hold`, `Epoch::start`, `Epoch::invalidate`, `Loading::hold`, `Loading::spawn_load`
- `crates/kchess-ui-app/src/live.rs`: `Live::work` (the latest read's wait; replacing it cancels
  the earlier lookup in the core), `Live::edit` (a read under way before a local change is read
  again)
- `crates/kchess-page-practice/src/endgames.rs`: `Endgames::reads`, `Endgames::load` (each load starts a turn of the `Epoch`; an answer from an older turn is dropped)
- `crates/kchess-page-watch/src/lib.rs`: `WatchPage::channel_reads`, `WatchPage::presence_polls`,
  `WatchPage::epoch` (the core answers the channel list and presence reads on its own threads, in
  any order: only the latest turn's answer is shown, and an answer to an older feed request is
  dropped)
- `crates/kchess-page-computer/src/lib.rs`: `ComputerPage::engine_checks`
- `crates/kchess-page-computer/src/page.rs`: `ComputerPage::check_engine`,
  `ComputerPage::engine_checked` (only the latest check's answer counts)
- `crates/kchess-ui-board/src/ai.rs`: `Ai`, `Ai::refresh`, `Ai::adopt`, `Ai::connect`, `Ai::disconnect`, `Ai::choose`
- `crates/kchess-page-database/src/search.rs`: `DatabasePage::load` (a search a newer one
  replaces before its answer is dropped by `Loading::load`, which stops it in the core rather
  than counting a million games for nobody)
- `crates/kchess-page-settings/src/voice_history.rs`: `VoiceHistory::load` (a reload, after
  clearing the history or on Refresh, replaces a read still on its way, which would otherwise
  bring back what was cleared)

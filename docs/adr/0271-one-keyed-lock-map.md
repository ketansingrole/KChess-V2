# 0271. The core keeps one map of async locks by key

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
Work on one thing (an engine's folder, a Lichess study) must take turns, while work on two
things runs side by side. The engines' folders and Lichess's studies each kept their own map of
locks until #696.

## Decision
`KeyedLocks` holds one async lock per key, made when first asked for and forgotten once no one
holds it: the map keeps weak references and drops dead ones on each `of`. It is usually a
`static`, since the thing locked is shared by every core of the process.

## Consequences
A caller keeps the lock `of` returns for as long as its turn lasts; dropping it early lets the
next caller in. No source of the core holds another map of locks or turns (a `Map<` of
`Mutex<()>`, `Semaphore` or `RwLock<()>`); `the_core_keeps_one_map_of_keyed_locks` fails on one.

## Where
- `crates/kchess-core-base/src/tasks.rs`: `KeyedLocks`, `the_core_keeps_one_map_of_keyed_locks`

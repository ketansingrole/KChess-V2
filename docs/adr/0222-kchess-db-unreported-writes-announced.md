# 0222. A write no client's call reported is announced to the windows showing the tables it changed

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
A client's call reports the profile areas it changed (`#[writes(..)]`). A background job's write
(the usage counters, an automatic review) has no call to report it, and would leave every live
read of those areas out of date.

## Decision
A write made with no client's call on its task (`Access::write`) collects the tables it touched
and, when it ends, `Database::announce` emits one `ProfileChanged` for the areas `shown_in` maps
them to. `shown_in` names every table: `documents` holds keyed documents of many areas, so its
writers report which (`Shown::ByWriter`); caches and bookkeeping no window shows are
`Shown::Nowhere`; a table it does not name is logged as not announced (`Shown::Unknown`).

## Consequences
A new table must be added to `shown_in`, with the area it shows in, or its unreported writes are
only logged.

## Where
- `crates/kchess-core-store/src/store/mod.rs`: `shown_in`, `Shown`, `Access`, `Database::announce`

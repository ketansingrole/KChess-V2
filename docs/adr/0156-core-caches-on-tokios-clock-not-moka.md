# 0156. The core's caches and shared runs are its own, on Tokio's clock, not moka

Status: Accepted, 2026-12-10.

## Context
The core kept four hand-written copies of two ideas: a map of answers that expire (Lichess's cloud
evaluations, ten minutes for 500; Lichess profiles, five minutes for 100) and a map of runs in
flight that later callers join (game syncs, profile reads, position lookups). Each copy had its own
eviction, its own clean-up when a caller went away, and its own bugs: a lookup's waiters once
failed as cancelled when the caller that started it went away, while the profile reads' cells were
only swept once 256 had piled up.

`moka`'s future cache answers both at once (`try_get_with` joins a run in flight, and entries expire
by time-to-live). It measures time on its own clock, though, not Tokio's: the core measures every
deadline on `tokio::time::Instant` so a test can pause the clock and move it on
(`kchess_core_base::time`, held by `the_core_measures_time_on_one_clock`). An expiry on moka's
clock would pass in real time while the rest of a paused test stood still. It would also bring
moka's concurrent maps and their dependencies for two small maps.

## Decision
One of each, in `kchess-core-base`: `cache::TtlCache` (a time-to-live on Tokio's clock, the least
recently used entry let go when full) and `tasks::SingleFlight` (a run per key that callers join;
a caller whose run went away before it answered takes it over; `run_within` refuses a new key past
a limit). The cloud evaluations and profiles use the first; syncs, profile reads and position
lookups the second.

## Consequences
A new cache or shared run in the core uses these rather than a map of its own. Reconsider moka if
it takes a clock the caller gives it, or the core needs a cache large or busy enough for its
concurrent maps to matter.

## Where
- `crates/kchess-core-base/src/cache.rs`: `TtlCache` and its tests on a paused clock
- `crates/kchess-core-base/src/tasks.rs`: `SingleFlight` and its tests
- `crates/kchess-core-lichess/src/lichess/lookups.rs`: `CloudCache`, `PositionLookups::lookup`
- `crates/kchess-core-lichess/src/lichess/accounts/mod.rs`: the profiles and `cached_fetch`
- `crates/kchess-core-chesscom/src/chesscom.rs`, `crates/kchess-core-lichess/src/lichess/accounts/sync.rs`: the syncs
- `crates/kchess-core-base/src/time.rs`: `the_core_measures_time_on_one_clock`

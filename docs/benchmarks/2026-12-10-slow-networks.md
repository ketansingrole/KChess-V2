# Lichess on slow and unsteady networks (2026-12-10)

How the Lichess client copes with a 3G link and with hotel Wi-Fi that resets or silently drops
connections, measured over real sockets, and what changed.

## How it is measured

`crates/kchess-core-lichess/tests/lichess/lichess_bad_networks.rs` puts a keep-alive HTTP/1.1
server in place of Lichess behind a TCP proxy that delays, throttles, resets (RST) or silently
blackholes connections. The client is the app's own (`http_client_builder`, `Policy::new`'s 30 s
deadline, two requests at a time), so a dead socket in reqwest's pool is met as the app meets it.

```sh
cargo test -p kchess-core-lichess --test lichess bad_networks -- --ignored --nocapture --test-threads=1
```

| Scenario                      | Link                                                   | Load                       |
| ----------------------------- | ------------------------------------------------------ | -------------------------- |
| 3G polling                    | 150 ms each way, 50 KB/s down, 16 KB/s up              | one read every 0.5 s, 20 s |
| 3G large answers              | as above                                               | 256 KB to 2 MB, one by one |
| Hotel: resets                 | 3G link, every connection reset every 2.5 s            | one read every 0.25 s, 30 s |
| Hotel: roam                   | clean; at 5 s every connection goes dead silently, and new ones too for 5 s | one read every 0.5 s, 60 s |
| Stalled stream                | the event stream's connection goes dead after 10 s     | one stream                 |

"Longest without an answer" is the longest time between two answered reads: how long a page
looks frozen.

## Results

| Scenario                  | Before                                         | After                                         |
| ------------------------- | ---------------------------------------------- | --------------------------------------------- |
| 3G polling                | 0/40 failed, p50 0.35 s, 40 sent               | the same, 40 sent                             |
| 3G, 1 MB answer           | read in 22 s                                   | read in 22 s                                  |
| 3G, 1.5 MB answer         | **failed** at 30 s                             | read in 33 s                                  |
| 3G, 2 MB answer           | **failed** at 30 s                             | read in 44 s                                  |
| Hotel: resets             | **13/120 failed**, 114 sent                    | 0/120 failed, 127 sent                        |
| Hotel: roam               | 2/120 failed, p95 26 s, **frozen 30.5 s**      | 0/120 failed, p95 2.1 s, frozen 5.5 s         |
| Stalled stream            | noticed after 41 s                             | noticed after 18 s (follow-up, ADR 0156)      |

## What changed

- **A read whose connection breaks is sent again.** Lichess requests were never sent twice, so
  each read that met a reset failed. A `GET` or `HEAD` whose connection broke before any answer
  (`NetError::never_answered`, the rule downloads already used) is sent again after 0.2 s, then
  1 s. A move, a challenge or any other request that changes something is still sent once.
- **A read with no answer after 5 s is sent again beside the first.** After a roam, two reads
  waited on dead pooled connections for the whole 30 s deadline, holding both of the policy's
  lanes, and every Lichess request queued behind them. The first attempt keeps running, so a
  slow answer is not thrown away; whichever answers first is taken, at most two more sends,
  all within the deadline. A provider's long poll is left alone. With a 5 s outage, 5.5 s is the
  floor: nothing can answer before the link returns. A shorter wait only sends more duplicates
  for slow answers; 3G polling sent none at 5 s.
- **An ordinary answer is cut off by silence, not by length.** Its body had 30 s in all, so a
  3G link failed every answer over about 1.4 MB while it was still arriving. It now may go 30 s
  without a chunk, and take 5 minutes in all.

## Second round

- **A live stream gave up after six failed reconnects** (waits of 1, 2, 4, 8, 15 and 15 s), so a
  network down for 45 s left a game Disconnected until the player reconnected by hand. A failure
  for now (offline, timed out, stalled, Lichess unavailable) now keeps reconnecting for ten
  minutes, as other Lichess requests do, and a reconnect waiting out its backoff goes as soon as
  the core hears the network is back (`Connectivity::back_online`)
  (`the_event_stream_rides_out_a_long_outage_and_reconnects_once_the_network_returns`: still
  reconnecting after a two-minute outage, connected within 2 s of the network's return; before,
  Disconnected after six tries).
- **The seek stream** sends a keep-alive every 10 s (lila `BoardApiHookStream.scala`), so each
  stream's stall deadline now follows its own interval: 22 s for the event and game streams, 31 s
  for the seek (ADR 0156).
- **Chess.com** had one 60 s limit for a whole request and asked again only on a 429. An answer
  now has 60 s to start and may then go 60 s without a chunk (ten minutes in all), and a read
  whose connection broke is asked again after 0.2 s, then 1 s
  (`a_read_is_asked_again_when_its_connection_breaks`,
  `an_answer_still_arriving_is_read_past_the_deadline` in `chesscom.rs`, both failing before).
- **Explorer and tablebase lookups** already stop when their page moves on: the explorer drops
  the call, which ends its request to Lichess. Nothing pinned it;
  `a_lookup_its_caller_leaves_stops_asking_lichess` does now.

## Left as it is

- **A dead live stream took 41 s to notice** (the 45 s stall deadline). The event and board game
  streams send a keep-alive every 7 s, so they now stall after 22 s (ADR 0156) and a dead one is
  noticed after 18 s. TV and watched games keep 45 s: they have no keep-alive.
- reqwest's own socket settings already suit these networks: TCP keep-alive after 15 s idle,
  every 15 s, 3 probes; `TCP_USER_TIMEOUT` 30 s on Linux; idle pooled connections dropped after
  90 s.
- Downloads already resume and resend, and were not measured here.

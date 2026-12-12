# 0643. Pictures are taken from either of Lichess's picture hosts, over https only

Status: Accepted. Recorded from code comments, 2026-12-12.

## Context
Lichess's broadcast listing names each tour's cover as a URL. On 2026-11-22 it named covers on
`image.lichess.org`; earlier ones are on `image.lichess1.org`, which now sends to
`image.lichess.org`. When only `image.lichess1.org` was accepted, no broadcast showed its picture.
A cover URL is outside input, and KChess fetches it, so it must not point anywhere else.

## Decision
`LICHESS_PICTURE_HOSTS` lists `image.lichess.org`, `image.lichess1.org` and `lichess.org`.
`broadcast_summaries` keeps a tour's image only when `on_lichess` accepts it: https, one of those
hosts exactly, no port and no user or password. Any other image is dropped, and the broadcast
shows without a picture. `LichessPictureUrl` checks a URL a frontend asks for against the same
hosts.

## Consequences
A new Lichess picture host shows no pictures until it is added to `LICHESS_PICTURE_HOSTS`.
Plain http, another port, or a host that only starts with a Lichess name is never fetched.

## Where
- `crates/kchess-contracts/src/check.rs`: `LICHESS_PICTURE_HOSTS`, `is_lichess_picture`,
  `LichessPictureUrl`
- `crates/kchess-core-lichess/src/lichess/pictures.rs`: `on_lichess`
- `crates/kchess-core-lichess/src/lichess/watch/listings.rs`: `broadcast_summaries`,
  `lichess_image`
- `crates/kchess-core-lichess/tests/lichess/lichess_watch.rs`:
  `broadcast_covers_on_either_lichess_picture_host_are_kept`

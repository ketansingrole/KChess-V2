# 0204. The downloaded Stockfish comes only from the official release, is verified and probed before it replaces the working one

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
KChess downloads Stockfish from GitHub and runs it. The release metadata is fetched over the
network and names each asset's download address, size and digest; a wrong or broken build (the
wrong architecture, a truncated download) only shows itself when it is started. GitHub refuses
anonymous release checks past a rate limit, which shared CI runners hit while packaging. One
malformed asset in a release says nothing about the others. An extraction that runs past its
deadline keeps writing into the staging folder unless it is stopped. The core's own engine
registry refuses new engines while the executable is being replaced.

## Decision
- For the official endpoint (`RELEASE_URL` or a tag under `STOCKFISH_TAGS`), an asset is
  downloaded only from `<STOCKFISH_DOWNLOADS><tag>/<asset name>`, whatever address the metadata
  named (`download_allowed`). A test endpoint serves its own.
- A pinned release (`SHIPPED`) accepts only its own tag and the digests fixed in source; otherwise
  the release must publish a `sha256:` digest for the asset, and an asset without one is refused.
  The size is checked against the metadata and `MAX_DOWNLOAD_BYTES` before and while streaming,
  and extraction is bounded by `MAX_EXTRACTED_BYTES` against archive bombs.
- `ReleaseAsset` fields the install checks are optional, so a malformed asset is skipped instead
  of failing the whole release.
- The GitHub token, when a host supplies one, goes with the release check only, never the
  download; the app sends none.
- On timeout `extract_engine` cancels the extraction at its next member and awaits it, so nothing
  writes to the staging folder after it returns.
- The staged executable is run through the UCI handshake (`probe_engine`) before anything
  replaces the working engine. The probe uses an `EngineHub` of its own, since the core's refuses
  new engines during a replacement.
- A failed download, digest, archive or probe leaves the working engine and its `VERSION`
  untouched; staged `.pending` files are removed.

## Consequences
A change to the install must keep every check ahead of the renames and keep official assets on
the official downloads host. A release that stops publishing digests cannot be installed unless
pinned. CI packaging needs the token to stay on the release check.

## Where
- `crates/kchess-core-engine/src/engine/managed.rs`: `download_allowed`, `choose_download`,
  `ReleaseAsset`, `ManagedLocation`, `extract_engine`, `probe_engine`, `install`
- `crates/kchess-upstream/src/sources.rs`: `STOCKFISH`, `STOCKFISH_TAGS`, `STOCKFISH_DOWNLOADS`

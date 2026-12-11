# 0267. The voice model is trusted only while its marker lists every file's size and SHA-256

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
Voice input loads the offline Vosk model from the profile's voice folder. The model is a zip
downloaded once from Alpha Cephei; a folder on disk can be damaged, half-written by an interrupted
install, or left over from an older release. Earlier releases published a repacked `model.tar.gz`
(for the browser recognizer) with a `model.tar.gz.json` marker holding the SHA-256 of the zip it
was prepared from (`source`) and the SHA-256 and size of the archive itself.

## Decision
The zip is verified against its published SHA-256, unpacked as the `model` folder of the voice
folder, and recorded by a marker, `model.json`, holding the zip's SHA-256 (`source`) and every
file's `/`-separated path, size and SHA-256. A cache counts as installed only while the marker
names the current model and every listed file still has its size and checksum; a failure to read
them is logged and also counts as not installed, so the next `ensure` replaces it. Publishing
removes the old marker first, swaps in the prepared folder and writes the new marker last
(through a rename), so an interrupted install has no marker and is retried; `delete` also removes
the marker first, so a removal cut short reads as not installed.

A verified `model.tar.gz` from an earlier release, prepared from the current model, is unpacked
into the folder instead of downloading the model again, and `status` already reports its size as
installed. If it cannot be unpacked the model is downloaded; either way publishing removes the
legacy files.

## Consequences
The marker must be the last thing written and the first thing removed. Its paths must stay
`/`-separated and pass `archive::safe_relative`. Checking a cache reads every file, so `status`
costs a full hash of the model. The legacy files and `LegacyMarker` stay until no profile can
still hold them.

## Where
- `crates/kchess-core-voice/src/voice/mod.rs`: module docs
- `crates/kchess-core-voice/src/voice/mod.rs`: `LEGACY_FILES`
- `crates/kchess-core-voice/src/voice/mod.rs`: `Marker`, `MarkerFile`, `LegacyMarker`
- `crates/kchess-core-voice/src/voice/mod.rs`: `VoiceModelCache::status`
- `crates/kchess-core-voice/src/voice/mod.rs`: `VoiceModelCache::remove`
- `crates/kchess-core-voice/src/voice/mod.rs`: `VoiceModelCache::stage`
- `crates/kchess-core-voice/src/voice/mod.rs`: `VoiceModelCache::migrate`

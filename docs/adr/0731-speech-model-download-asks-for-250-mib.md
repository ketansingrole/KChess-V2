# 0731. The offline speech model download asks the disk for 250 MiB of room

Status: Accepted. Recorded from code comments, 2026-12-12.

## Context
Settings -> Storage asks for disk room before it downloads the offline voice-input speech model.
The model arrives as a download of 50 MiB and is unpacked to at most 200 MiB, and the download is
kept while it is unpacked, so both must fit at once.

## Decision
`MODEL_TAKES` is the sum of `MODEL_DOWNLOAD` (50 MiB) and `MODEL_UNPACKED_AT_MOST` (200 MiB), 250
MiB. `download_voice_model_with_room` asks `crate::room::with_room` for it before the download
starts, and without that room the person is asked to download anyway, as for every download that
fills the profile's disk (0281, 0616).

## Consequences
A different speech model changes the two sizes in
`crates/kchess-page-settings/src/speech_model.rs`. A nearly full disk can be warned about a
download that would have fit.

## Where
- `crates/kchess-page-settings/src/speech_model.rs`: `MODEL_DOWNLOAD`, `MODEL_UNPACKED_AT_MOST`, `MODEL_TAKES`, `SettingsPage::download_voice_model_with_room`

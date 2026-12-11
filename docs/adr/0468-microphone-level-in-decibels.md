# 0468. The microphone level meter reads in decibels, and a microphone test names a silent or quiet input

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
Speech into a laptop's microphone is about -35 to -25 dBFS RMS (0.02 to 0.06 linear), which a
linear meter showed as a sliver. A headset whose input level was at its lowest showed a still bar
and no word why; one that sent only -40 dBFS when shouted into filled half the bar, and the
recognizer heard it only quietly.

## Decision
- `level` maps a chunk's RMS power in dBFS onto 0 to 1, from `METER_FLOOR_DB` (-60, a quiet
  room) to `METER_FULL_DB` (-20), so speech fills most of the meter and a quiet room barely moves
  it.
- `heard` takes the loudest level over a microphone test's chunks (about 100 ms each): after 30
  chunks with nothing above the floor it answers `Heard::Nothing` (unplugged, muted or the wrong
  input); after 50 chunks never reaching `SPEECH` (0.6, which is -36 dBFS, the loudest speech
  reaches into a working microphone) it answers `Heard::Quiet` (the input level is low).
  `Heard::message` tells the player what to do.

## Consequences
Moving the meter's floor or full mark moves what `SPEECH` means: keep it at -36 dBFS. The thresholds
come from laptop microphones and one headset; another device may need them measured again.

## Where
- `crates/kchess-ui-audio/src/voice/capture.rs`: `level`, `METER_FLOOR_DB`, `METER_FULL_DB`, `heard`, `Heard`

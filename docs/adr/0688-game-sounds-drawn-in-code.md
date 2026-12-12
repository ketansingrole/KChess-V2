# 0688. The game-end, berserk and explosion sounds are drawn in code, the same at every start, as loud as the move clips

Status: Accepted. Recorded from code comments, 2026-12-12.

## Context
A game won, lost or drawn, a berserk and an Atomic explosion each need a sound. Each is a few
tones or a burst of noise, so a recording would ship a file for what a few lines can draw. A
noise burst drawn from a seed that changed per start would sound different each time the app
runs. A made clip played beside the recorded move clips stands out when it is louder or quieter
than they are.

## Decision
- `synth` draws each clip at `RATE` from notes (a tone with a quieter octave above, with a short
  attack and an exponential fade), a rising sweep of odd harmonics (berserk), or noise through a
  one-pole low-pass whose cutoff falls, over a low thump (explosion). No recording ships for them.
- The explosion's noise is a xorshift started from the fixed `REPEATABLE_NOISE_SEED`, so the clip
  is the same at every start.
- Every clip is scaled so its loudest sample is `PEAK` (0.6), about as loud as the move clips.

## Consequences
A new made sound is drawn here and goes through `normalized`. Changing the seed changes the
explosion heard by everyone; changing `PEAK` or the move clips' loudness needs the other checked.

## Where
- `crates/kchess-ui-audio/src/sound/synth.rs`: `RATE`, `PEAK`, `REPEATABLE_NOISE_SEED`, `notes`, `normalized`, `berserk`, `explosion`
- `crates/kchess-ui-audio/src/sound.rs`: `Clip::Made`

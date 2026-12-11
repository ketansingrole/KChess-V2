# 0503. The sound device is opened at the first sound and opened again once its stream ends

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
A cpal output stream ends for good when its device goes away or, on Windows, whenever the default
output changes (a Bluetooth speaker reconnecting, another device chosen): the stream never follows
the new default. Mixing into an ended stream plays nothing. Not every stream error ends the
stream: an underrun (`Xrun`), a reroute the stream survives (`DeviceChanged`) and a denied
real-time priority (`RealtimeDenied`) leave it playing. Sound is optional, so a machine with no
working output must not fill the log. rodio's `DeviceSinkBuilder::open_default_sink`, which falls
back from the default device to the first other one that opens, takes no error callback.

## Decision
- The sound thread keeps the device in `Output`, with a flag its stream's errors set through
  `stream_error`. Before each sound `Output::ready` drops a device whose stream ended and opens the
  default device again.
- `stream_error` marks the stream ended for every error except `Xrun`, `DeviceChanged` and
  `RealtimeDenied`, and logs the first one only.
- A failed open is logged once until the next success, and tried again at each sound.
- `open_default` repeats rodio's fallback from the default device to the first other one whose
  driver is not `null`, so that each stream it opens reports its errors to the flag.

## Consequences
A change must keep reopening lazy (at the next sound, not on the error), keep the list of errors a
stream survives in step with cpal, and keep `open_default`'s fallback in step with rodio's
`open_default_sink` when rodio is upgraded. The cost is a short delay on the first sound after the
output changes, while the device opens.

## Where
- `crates/kchess-ui-audio/src/sound.rs`: `Output`, `Output::ready`, `stream_error`, `open_default`, `init`

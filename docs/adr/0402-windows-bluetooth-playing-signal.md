# 0402. On Windows, KChess tells a Bluetooth speaker it is playing before a sound

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
Some Bluetooth speakers play what the PC sends only while Windows tells them media is playing
(the play/pause state it passes them, as a browser playing a video does). Measured 2026-11-21 on
an Echo Show 5: Windows' meter showed a move sound and a 10-second tone reaching the speaker at
full level and nothing came out, yet both were heard at once while a muted video played, and
while a script only reported "playing" to Windows. The Echo Show played a click sent as the
signal came on, in both of two tries.

Windows passes the speaker the state of its current session only, and lists no session whose
buttons are all off: with none on, a paused browser tab stayed current and the Echo stayed
silent. A session Windows does not list never tells the speaker it is playing.

## Decision
While the default output is a Bluetooth one and no other app is playing media, a sound turns a
"playing" signal on through a `MediaPlayer`'s `SystemMediaTransportControls`: KChess shows in
Windows' media controls, titled "KChess", until 180 seconds (`IDLE`) pass without a sound. That
is long enough for the moves of a game, so only the first sound after a pause waits for the
speaker. The first sound after the signal comes on waits 100 ms (`OPENING`), margin over the
measured click; `Playing::before_sound` never waits longer than `OPENING`, and gives up on the
signal's thread after five times that.

- The default output is Bluetooth when its endpoint's enumerator name (property
  `{a45c254e-df1c-4efd-8020-67d146a850e0},24` under the endpoint's key in
  `HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\MMDevices\Audio\Render`) is `BTHENUM`; a wired
  or HDMI output's is `HDAUDIO` or `USB`. The key is the last braced part of cpal's endpoint id
  (`{0.0.0.00000000}.{guid}`).
- The media session is made the first time the signal comes on, so nobody whose output is not
  Bluetooth ever gets an entry in Windows' media controls.
- Another app is asked about only when the signal would come on: an app playing media has already
  told the speaker and keeps Windows' media keys. When the sessions cannot be read, the answer
  counts as no: the signal then comes on beside that app, which only costs KChess an entry in the
  media controls.
- Pause is the only enabled button, since Windows lists no session without one. Pressing it
  (keyboard, flyout or speaker) while KChess is the current session means the presser wanted
  other media, so the signal goes off and the media keys go back to the app that had them.
- The player's own command manager is off: KChess plays nothing through it, and its commands
  would otherwise answer the buttons.
- When the output moves off Bluetooth (headphones plugged in), the next sound turns the signal
  off.
- The session lives on its own thread (`kchess-playing`), away from the COM apartment cpal sets up
  on the sound thread; the sound thread asks it before each sound. A reply the sound thread no
  longer waits for, or a Pause press after the thread ended, is dropped.
- A failure of Windows' media controls is logged once until the next success.

## Consequences
A change must keep Pause enabled, keep the session lazy and Bluetooth-only, and keep the wait
bounded by `OPENING` so a stuck media API never delays a sound by more than that. The cost is an
entry in Windows' media controls while a Bluetooth speaker plays KChess's sounds, and a 100 ms
delay on the first sound after three idle minutes.

## Where
- `crates/kchess-ui-audio/src/sound/playing.rs`: `Signal`, `IDLE`, `OPENING`, `default_is_bluetooth`, `endpoint_key`, `Playing`, `Session`
- `crates/kchess-ui-audio/src/sound.rs`: `init`

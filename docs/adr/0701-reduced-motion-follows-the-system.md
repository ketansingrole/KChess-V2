# 0701. Reduced motion follows the system's setting, read at start and whenever a window becomes active, unless the app has fixed it

Status: Accepted. Recorded from code comments, 2026-12-12.

## Context
GPUI holds one `reduce_motion` flag, which GPUI Kit's components read (the spinner stands still;
dialogs, popovers and tooltips appear at rest) and so does KChess's own motion (the board's
slides, the sidebar's easing). Each system keeps the setting in its own place and tells no one
when it changes, but changing it means leaving KChess for the system's settings, so a window
becoming active again is when it may have changed. On Linux the setting is read by running
another process, which must not block the main thread. The end-to-end harness fixes
`reduce_motion` itself, and the test machine's own setting must not replace it.

## Decision
- `kchess_ui::motion::init` marks the app as following the system (`FollowSystem`) and reads the
  setting; `refresh` reads it again, and the shell calls it whenever a window becomes active.
  Without `FollowSystem` (the harness never calls `init`), `refresh` changes nothing.
- The Reduce motion setting in Settings (`choose`) turns it on whatever the system says.
- The system's setting is read from:
  - macOS: System Settings › Accessibility › Display › Reduce motion
    (`NSWorkspace::accessibilityDisplayShouldReduceMotion`).
  - Windows: Settings › Accessibility › Visual effects › Animation effects, off
    (`SystemParametersInfoW` with `SPI_GETCLIENTAREAANIMATION`).
  - Linux: GNOME's (and its derivatives') Animations switch (`gsettings get
    org.gnome.desktop.interface enable-animations` printing `false`), else KDE's animation speed
    at "Instant" (`AnimationDurationFactor=0` under `[KDE]` in `kdeglobals`). This runs on the
    background executor; the other systems answer at once on the main thread.
  - Any other system: never reduced.

## Consequences
A new place that needs the setting reads `cx.reduce_motion()`, never the system. A new platform
needs its own `system_reduces_motion`. A test harness that sets `reduce_motion` must not call
`motion::init`.

## Where
- `crates/kchess-ui/src/motion.rs`: `FollowSystem`, `init`, `refresh`, `choose`,
  `system_reduces_motion`, `gnome_reduces`, `kde_reduces`
- `apps/gpui/src/shell.rs`
- `apps/gpui/src/e2e/mod.rs`

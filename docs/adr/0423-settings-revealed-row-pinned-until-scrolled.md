# 0423. A row revealed in Settings stays pinned in view until the person scrolls

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
A search in Settings scrolls the page to the row it found and lights it. The pictures above that
row (piece sets, boards) can still be loading when the page scrolls, and as they load they push
the row down, out of the place the page scrolled it to. The same row can also be revealed again
while its light from the last reveal is still fading.

## Decision
While a row is lit, its `Pin` keeps it where the page scrolled it: a probe drawn with the row
scrolls the page every frame so the row sits `REVEAL_ROOM` below the top of the view
(`pin_scroll`). Once the scroll offset differs from the one the page set, the person has scrolled,
the pin becomes `Pin::Left` and the page leaves the scroll to them. Each reveal carries a serial
that names its fade animation, so a row revealed again fades from the start.

## Consequences
Anything that scrolls the page while a row is lit, other than the person, must go through the pin
or it reads as the person scrolling and releases it. The probe redraws a frame after each scroll
it makes. Reusing one animation id across reveals would resume the earlier fade part-way.

## Where
- `crates/kchess-page-settings/src/rows.rs`: `Pin`, `pin_scroll`, `Reveal`, `RowMark::light`
- `crates/kchess-page-settings/src/lib.rs`: `SettingsPage::reveal`

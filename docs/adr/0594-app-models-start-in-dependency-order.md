# 0594. The app's models start in the order they read each other

Status: Accepted. Recorded from code comments, 2026-12-12.

## Context
`start_models` starts every model the app has once the core has read the profile. Some read
another's state when they start or subscribe to it:

- The online state checks Lichess again when the network returns, so it subscribes to the
  network model.
- The background (the tray icon and its menu) shows the online state and the settings in its
  menu.

## Decision
`network::init` runs before `online::init`, and `background::init` runs after `online::init`
and `settings::init`, as the last model before the main window opens (or the app starts in the
background).

## Consequences
Moving one of these calls breaks what reads it: an online state started before the network
misses the network's return, and a tray menu built before the online state or settings shows
neither. A new model that reads another starts after it.

## Where
- `apps/gpui/src/main.rs`: `start_models`

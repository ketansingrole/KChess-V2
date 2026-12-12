# 0421. Microphone access is read from each platform's own switches: macOS's authorization, Windows' three registry switches, none on Linux

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
Each system decides differently whether KChess may record:
- macOS keeps an authorization per app (AVCaptureDevice) and shows its own request once. A
  development build is attributed to the app that started it (a terminal or editor), which is the
  one macOS asks about, even inside the bundle `tooling/macos-dev-runner.sh` runs a debug build
  in: only a packaged app has its own entry.
- Windows never asks. A desktop app may record unless one of three registry switches is `Deny`;
  a switch never set (its key or value missing) counts as allowed. The machine's switch is the
  device's, which only an administrator turns on again; the user's is "Microphone access"; the
  `NonPackaged` one is "Let desktop apps access your microphone", shared by every app installed
  outside the Store. Windows lists no switch of KChess's own, so while all three allow, the
  privacy page has nothing more to change.
- Linux has no such switch: recording is always allowed until it is tried.

## Decision
- macOS: `mac::status` and `mac::request` call AVCaptureDevice directly, in the `unsafe` module
  `mac`. `launched_from_terminal` is true for a debug build and for any build not run from inside
  an `.app/Contents/MacOS/`, and Settings then says the request is for the launching app
  (`Host::from_terminal`).
- Windows: `win::status` reads the three switches; `windows_access` makes a machine `Deny`
  `Restricted`, a user or desktop `Deny` `Denied`, and anything else `Granted`. A missing key or
  value (`ERROR_FILE_NOT_FOUND_HRESULT`) is a switch never set; any other read error makes the
  access `Unknown`. `request` only reports the status, as there is nothing to ask.
- Linux reports `Granted`; any other system `Unknown`. `privacy_settings_url` opens the macOS or
  Windows privacy page, and none elsewhere.
- Settings offers Privacy settings only while access is not granted (`access_actions`): allowed,
  the privacy page has nothing to change, as Windows lists no switch of KChess's own until it has
  recorded, only the one every desktop app shares.

## Consequences
A change to the access reading must keep a never-set Windows switch as allowed and a machine
`Deny` as `Restricted`, which the player cannot undo. A refusal on Linux is only seen when the
microphone fails to open.

## Where
- `crates/kchess-ui-audio/src/microphone.rs`: `status`, `request`, `windows_access`, `win::status`, `win::switch_value_if_set`, `launched_from_terminal`, `privacy_settings_url`, `mac`
- `crates/kchess-page-settings/src/voice.rs`: `access_info`, `access_actions`

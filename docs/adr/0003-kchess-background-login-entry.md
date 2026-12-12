# 0003. The login entry is a file in the folder each system reads at login

Status: Accepted. Recorded from code comments, 2026-12-09.

## Context
Each system reads a per-user folder at login: a launchd agent in `~/Library/LaunchAgents` (macOS),
a desktop entry in the XDG autostart folder (Linux), a shortcut in the Startup folder (Windows). The
person can see and remove such a file with the system's own tools (macOS lists the agent under
Login Items, Windows the shortcut under Startup apps). A Windows shortcut carries no environment
variables. An agent's `AssociatedBundleIdentifiers` makes Login Items list it under the app.
A half-written agent or entry would be read at the next login.

## Decision
KChess writes such a file. Every function takes the folder, so the tests write to a scratch one.
`install` replaces any entry there, since KChess may have moved since it was written and an update
may start it differently; on macOS and Linux it writes a `.partial` file and renames it, whole or
not at all. The launch agent starts KChess once at login, in the graphical session only
(`LimitLoadToSessionType` Aqua, never over SSH), without `KeepAlive`. On Windows the shortcut is
written through the shell's own link object (`IShellLinkW`), as the installer's Start menu
shortcut is, and `Entry::env` is left out.

The app's login entry starts KChess with `--background` (`QUIET`). A Snap or AppImage start points
the entry at the Snap's or AppImage's own launcher (`/snap/bin/kchess`, `$APPIMAGE`), whose path
stays the same across updates, not at the current executable. A profile picked for the run
(`KCHESS_USER_DATA_DIR`, in development and tests) goes into the entry where it can carry it, which
a Windows shortcut cannot. A development build's entry has its own name (`com.kchess.app.dev`,
`kchess-dev`, "KChess Development"), so it never replaces the installed app's.

## Consequences
A development profile's variables do not reach a Windows login start.

## Where
- `crates/kchess-background/src/autostart.rs`: module docs
- `crates/kchess-background/src/autostart.rs`: `Entry::env`
- `crates/kchess-background/src/autostart.rs`: `Entry::bundle_id`
- `crates/kchess-background/src/autostart.rs`: `install`
- `crates/kchess-background/src/autostart.rs`: `launch_agent`
- `crates/kchess-background/src/autostart/windows_link.rs`: module docs
- `apps/gpui/src/background.rs`: `login_entry`, `entry_name`

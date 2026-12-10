# 0097. On Linux, `check` refuses at once when GPUI's system libraries are missing

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
Without GPUI's system libraries the build fails minutes in, in a dependency's build script
(`alsa-sys`), with nothing saying what to install. Agents in fresh Linux containers ran into it
again and again (2026-12-04).

## Decision
Before building, `check` and `check-fast` ask `pkg-config` for each library and, when any is
missing, refuse with the `apt-get install` line that installs them. The list is the one
`.github/actions/install-gpui-libs` installs.

## Consequences
A library GPUI newly needs joins `GPUI_LIBRARIES` and the install action together
(`the_install_action_has_them`).

## Where
- `tooling/xtask/src/check.rs`: `gpui_libraries`
- `.github/actions/install-gpui-libs/action.yml`

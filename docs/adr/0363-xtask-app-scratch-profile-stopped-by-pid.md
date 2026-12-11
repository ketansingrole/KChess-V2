# 0363. `cargo xtask app` runs the app only on a checked scratch profile, and stops it by its process ID

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
A development run must never open a player's real profile, yet the app opens the real one when
`KCHESS_USER_DATA_DIR` is unset or empty, and the real one lives where `own_profile` finds it from
the environment (on Linux under `XDG_CONFIG_HOME` when that is set; a guard that named
`~/.config/KChess` itself let that profile through, 2026-11-11). An empty `--profile ""` passed the
check, since `create_dir_all("")` succeeds, and the app then took the empty variable as unset. A
profile named through a symbolic link was passed as the link to every watched restart, so a link
changed meanwhile to the real profile would have opened it. The app starts in the repository's
root, so a relative `--profile` names a different folder there than the one xtask checked.

The same binary may run elsewhere on a real profile, so stopping by the binary's path would stop it
too; and an operating system reuses process IDs. The core service outlives the app, keeps the code
and the speech helper it was started with, and holds the profile's lock until its process has gone.
A copied file can keep the time it was built, while the staged speech helper's folder is remade by
each staging. On macOS the linker signs each build ad hoc, so the keychain forgets its answer for
every rebuild.

## Decision
- `scratch_profile` makes `--profile` absolute from where xtask runs and refuses an empty one;
  `startable` refuses an empty profile, the real profile as named, and the real profile once links
  are resolved, and answers the canonical folder that every launch then uses.
- The PID file records the started app; `alive` checks that a process ID still runs under the
  expected name before it is trusted, and `terminate` stops only that ID.
- `stop_outdated_service` stops the profile's core service when it started before the service
  binary was built or the speech helper's folder was staged (the newer of the two), and waits for
  the process to go before the app starts, so the next client starts a current one.
- `build` treats a failure to stage the speech helper or build the variant engine as a note, not an
  error: offline with no libvosk yet, the app still starts.
- On macOS, `launch` starts the build through `tooling/macos-dev-runner.sh`, which signs it with a
  stable identity, so the keychain remembers it, then runs it.

## Consequences
A launch path that skips `startable`, or passes the profile as given rather than the folder it
answers, reopens the real-profile hole. Stopping must stay by process ID and name. A change to what
the service is told about (another staged helper) belongs in the time `stop_outdated_service`
compares.

## Where
- `tooling/xtask/src/app.rs`: `is_real_profile`, `startable`, `scratch_profile`
- `tooling/xtask/src/app.rs`: `running`, `alive`, `terminate`, `stop`
- `tooling/xtask/src/app.rs`: `stop_outdated_service`, `outdated_service`
- `tooling/xtask/src/app.rs`: `build`, `launch`
- `tooling/macos-dev-runner.sh`

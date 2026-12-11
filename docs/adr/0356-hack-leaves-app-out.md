# 0356. The hack leaves the app's own dependencies out, and the check holds the app to the workspace's feature sets

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
The hack makes every package build its shared dependencies with one feature set, but it should
not make the headless packages build what only the app (GPUI and its chain) needs. `cargo hakari
verify` would also want one feature set for the app's own dependencies, so it cannot be the check.

Left alone, the app's features still drift from the rest's: on 2026-11-21 the app enabled
`Win32_Storage_EnhancedStorage` of the `windows` crate for one constant, which GPUI's Windows
crate did not. The rest of the workspace built `windows` without it and the app with it, so every
GPUI crate above `windows` built twice: CI's Windows headless job, restoring the app job's build,
recompiled GPUI's chain in most of the 8 minutes its test build took.

## Decision
`cargo xtask hack`'s check runs `cargo hakari generate --diff` and `cargo hakari manage-deps
--dry-run` (when cargo-hakari is installed; CI installs it), not `cargo hakari verify`, and adds:
- every hack dependency is one the headless packages (`members::headless`) build anyway, with the
  hack pruned; a new one goes in `[final-excludes]` of `.config/hakari.toml`;
- every member counted headless is one a shipped program depends on, so a crate only the app uses,
  which `ROLES` in `tooling/xtask/src/members.rs` does not name and so defaults to a library, is
  caught;
- on every platform of `.config/hakari.toml`, each package from outside the workspace that both the
  app and the rest of the workspace build has the same features in both `cargo tree`s.

## Consequences
The app may not enable a feature of a shared dependency that the other packages do not; it enables
only what they do, or the check names the package and both feature lists. Each check runs
`cargo tree` per platform, which costs time on every run of the hack's check.

## Where
- `tooling/xtask/src/hack.rs`: `check`, `every_headless_package_ships`,
  `headless_packages_build_nothing_more`, `one_feature_set`, `differing`, `unreached`,
  `tests::one_feature_set_for_the_app_and_the_rest`
- `tooling/xtask/src/members.rs`
- `.config/hakari.toml`

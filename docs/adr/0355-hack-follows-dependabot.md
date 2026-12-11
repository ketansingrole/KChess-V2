# 0355. Dependabot holds the hack-only packages, and `cargo xtask hack` rewrites everything the hack's check reads

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
Dependabot raises a requirement in whichever manifest names the package, while `cargo hakari`
writes the hack's requirements from what the real crates resolve. For a package only
`crates/kchess-hack/Cargo.toml` names, Dependabot raised the hack's requirement alone: it once
raised the hack's zbus 5 to 6, which nothing used, so the lockfile gained a second zbus and the
hack no longer matched (2026-11-10).

The fuzz targets have their own workspace (`fuzz/Cargo.toml`). They depend on `kchess-domain` and
`kchess-readers`, and so on the hack, but Dependabot updates only the root's lock, so the fuzz
lock missed each package the hack gained (byteorder on 2026-11-18, socket2 on 2026-11-20) and the
hack's check refused it.

## Decision
`.github/dependabot.yml` holds every package only the hack depends on (read from
`cargo metadata --no-deps`) to patch and security updates, one
`- { dependency-name: <name>, update-types: [version-update:semver-major, version-update:semver-minor] }`
line each; for a 0.x package its minor counts as its major. The check fails when a hack-only
package is not held (it could get the zbus raise) or a held one is no longer hack-only (it would
miss its updates in the manifest that names it now).

`cargo xtask hack` writes everything the check wants, so a crate update needs no hand afterwards,
and `.github/workflows/dependabot-hack.yml` runs it on Dependabot's pull requests: the hack and the
lock (`cargo hakari generate`), each package's dependency on it (`cargo hakari manage-deps`),
Dependabot's hold list, and the fuzz lock. The fuzz lock is updated with
`cargo update --workspace`, so only what the manifests changed moves and the packages it already
locks keep their versions. It then runs the check, since a dependency the headless packages lack
needs a person to add it to `[final-excludes]` in `.config/hakari.toml`.

## Consequences
The hold lines must keep exactly the format `cargo xtask hack` writes and reads, and at least one
must exist for it to write beside. Hack-only packages get no minor or major updates from
Dependabot; they move when the crates that use them do. A Dependabot pull request that adds a
dependency the headless packages do not build still fails until someone excludes it.

## Where
- `tooling/xtask/src/hack.rs`: `KEPT`, `FUZZ`, `hack_only`, `kept`, `unkept`, `hold`, `write`
- `.github/dependabot.yml`
- `.github/workflows/dependabot-hack.yml`
- `fuzz/Cargo.toml`

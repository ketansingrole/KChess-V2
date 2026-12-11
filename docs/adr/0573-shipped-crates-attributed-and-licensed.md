# 0573. Every shipped dependency is named in the notices, and every package carries the license text of each crate compiled into it

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
KChess ships the app, its core service, its command line and its speech helper. Two things attribute
the third-party code in them: `THIRD_PARTY_NOTICES.md` names each dependency a shipped workspace
package uses directly, with its license and purpose, and each package carries a file of the license
texts of every crate compiled into it (`cargo xtask licenses <file>`, written by the package job).

Only crates that end up in a shipped binary count, for any platform: runtime dependencies, not
proc-macros or build scripts (they run only at compile time) nor test dependencies. The workspace
hack names many dependencies only so they build with one feature set; its own dependencies are
linked only where a package uses them, so what only the hack names is not followed.

Some crates are published without a license file. The license texts were once collected only in the
package job: a crate published without one, under a license with no standard text in xtask (ksni,
Unlicense, 2026-11-22), failed only there, after each platform's 40-minute package job had built
everything.

## Decision
`tooling/xtask/src/licenses.rs` reads `cargo metadata`:
- `check_notices` (the `notices` check) walks the shipped workspace packages and the workspace
  libraries they build on (`cargo metadata --no-deps`) for their normal registry and git
  dependencies, skipping the hack, and fails when `THIRD_PARTY_NOTICES.md` does not mention one as
  a whole word (`mentions_as_word`: not inside another crate's name). It then collects the license
  text of every shipped crate, so a crate without one fails in the fast checks, not after a package
  build.
- `shipped_crates` walks the resolved graph from the shipped programs along runtime edges only,
  leaving out proc-macros and the hack, and keeps third-party crates (with a `source`); workspace
  crates are KChess's own code.
- `license_text` uses a crate's own `LICENSE*`, `LICENCE*`, `COPYING*` and `NOTICE*` files. Without
  them it falls back to a standard text: KChess's own `LICENSE` for GPL-3.0; for a crate that offers
  MIT (in an SPDX `OR` expression, or the older `MIT/Apache-2.0` form that `offers` also reads) the
  MIT option is elected and its text is written with the crate's authors as holders; otherwise the
  first offered license with a text under `tooling/xtask/licenses/`. A crate with none of these is
  an error.
- `write` groups crates whose texts are identical under one section, after an index of every
  crate with its version, license and repository.

## Consequences
A new dependency of a shipped program needs a line in `THIRD_PARTY_NOTICES.md` before the fast
checks pass. A crate published without license files, under a license with no text in
`tooling/xtask/licenses/`, needs that standard text added there. A program added to the shipped
set (`tooling/xtask/src/members.rs`) is attributed without changes here.

## Where
- `tooling/xtask/src/licenses.rs`: `check_notices`, `shipped_direct_dependencies`, `shipped_crates`, `license_text`, `offers`, `write`
- `tooling/xtask/licenses/`
- `THIRD_PARTY_NOTICES.md`

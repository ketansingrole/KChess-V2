# 0397. Release CI patches each package from the three newest earlier releases, and publishes a patch only up to three quarters of the package

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
`cargo xtask deltas` runs in release CI after `package`. It writes, beside each of this
machine's packages, the update patches described in
[0278](0278-update-patches-rebuild-installed-files.md). An installation may have missed a few
releases, and a patch only helps an installation whose version it starts from. A patch that
carries most of the package saves the player little over downloading the whole package, which
every installation can still do.

A macOS zip made by `ditto` holds the resource forks it sequestered under `__MACOSX`; they are
not part of the bundle an installation holds.

The Linux release makes two packages, the AppImage and the `.deb`. Their package names,
downloaded files and patches are distinct, and neither unpacks to disk or touches the Windows
registry. Building a patch holds both releases' files in memory.

## Decision
Each package gets a patch from each of the `PREVIOUS` (3) newest published releases before this
one that shipped the same kind of package, read from GitHub's release list (drafts and
prereleases left out). A patch is written only while it is at most `LARGEST_PUBLISHED_SHARE`
(three quarters) of the whole package; a larger one is reported as too large to publish.
Installations without a patch for their version, or whose files do not match it, download the
whole package as before. `deltas --from` writes the one patch between two packages whatever its
size, for trying a patch by hand.

The macOS zip is read without its `__MACOSX` entries: the rebuilt bundle is checked by its
signature, not by them.

The two Linux packages are patched at the same time, one thread each, while each package's
earlier releases are patched one after another, so at most two patches are built at once.

## Consequences
Raising `PREVIOUS` adds a download and a patch per package per release. Running the Linux
packages in parallel stays safe only while they share no file, folder or system state; a
package kind that unpacks to disk or installs must stay serial. Patching earlier releases in
parallel would raise memory use above two patches.

## Where
- `tooling/xtask/src/deltas.rs`: `PREVIOUS`, `LARGEST_PUBLISHED_SHARE`, `previous`, `write`, `mac_bundle_tree`, `patches`
- `.github/workflows/release.yml`

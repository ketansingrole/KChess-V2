# 0523. The Mac zip is made with ditto and checked, and the disk image is retried and staged in a temporary folder

Status: Accepted. Recorded from code comments, 2026-12-11.

## Context
The updater installs the `.zip`; people download the `.dmg`. Squirrel.Mac expects the bundle's
symlinks, permissions and signatures kept in the zip, which `ditto` keeps. A zip that lacks this
KChess's Info.plist values or its signature would be installed by the updater all the same.
`hdiutil create` sometimes finds the disk-image driver busy ("Resource busy") on a runner that has
just made the zip: on 2026-11-07 it failed once on CI and failed the package job; a second try
made the image. The disk image needs an `Applications` shortcut, a symlink to `/Applications`;
CI's cache action follows symlinks when it scans `target/`, so a shortcut left behind makes it
walk the runner's apps.

## Decision
`package` zips the bundle with `ditto -c -k --sequesterRsrc`, and `verify_zip` (through
`check_zip`) fails the package unless the zip's Info.plist names this identifier, executable and
version and the app's executable and `_CodeSignature/CodeResources` are there. `hdiutil create`
runs through `retrying`, up to three times ten seconds apart. `stage_disk_image` stages the image
in a temporary folder that is removed once the image is made.

## Consequences
The zip is made by `ditto`, never by a zip library. The retry stays until the busy driver is
understood; `a_busy_tool_is_tried_again` holds its behaviour. No symlink out of the build may be
left under `target/`.

## Where
- `tooling/xtask/src/package/mac.rs`: `package`, `retrying`, `stage_disk_image`, `check_zip`,
  `verify_zip`, `a_busy_tool_is_tried_again`, `the_zip_must_carry_the_signed_app`

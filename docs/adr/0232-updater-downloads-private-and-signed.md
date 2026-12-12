# 0232. An update is downloaded into a private folder and checked against signed checksums

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
In the shared temporary folder, another user could replace a checked package before it is
installed. The checksums sit in the same release as the packages, so on their own they only catch
a broken download: whoever can replace a package can replace its checksum too.

## Decision
- Downloads go under the user's cache folder (`downloads_root`, `downloads_in`), never the shared
  temporary folder. `private_dir` refuses a link or a folder another user owns, and on Unix makes
  each folder `0700`.
- `download_signed` requires the checksums to be signed by the release key when there is one
  (`sums_signed_by`), and checks the package against its checksum before it is used. With the
  installation known, `fetch` and `fetch_patch` also require the update to be signed as the
  running app is (`signed_as_running`).

How the update's signature is read and compared with the running app's is in [0552](0552-update-signed-as-the-running-app.md).

## Consequences
A new place that downloads something KChess will run must go through the same private root and
the signed checksums.

## Where
- `crates/kchess-updater/src/download.rs`: `downloads_root`, `downloads_in`, `private_dir`,
  `download_signed`, `fetch`, `fetch_patch`
- `crates/kchess-updater/src/lib.rs`: `sums_signed_by`
- `crates/kchess-updater/src/signing.rs`: `signed_as_running`
- `crates/kchess-updater/src/tests.rs`: `downloads_never_go_through_a_folder_that_is_not_private`,
  `an_update_needs_checksums_signed_by_the_release_key`
- `crates/kchess-updater/src/tests.rs`: `an_update_is_signed_as_the_app_it_replaces`

# 0278. An update patch rebuilds the new release's files from the installed ones, each checked by its digest

Status: Accepted. Recorded from code comments, 2026-12-10.

## Context
A release's packages hold the same program files in different wrappers: a bundle in a zip, a
folder in an installer, a tree in a `.deb`, one AppImage. Downloading the whole package for every
update repeats files that did not change. Which files change from one release to the next is not
known in advance: a release may or may not replace the engine or the voice library. The files
already installed may also be missing or changed on the player's machine.

## Decision
A delta (`<package stem>.from-<old version>.delta`, named by `Asset::patch`) describes every file
of the new release as one of:

- **copy**: an installed file with this content, unchanged, wherever it lives now;
- **patch**: a bsdiff patch from the installed file at the same path;
- **whole**: the file itself, compressed, for one that is new or changed beyond patching.

The release tooling compares every file by its SHA-256 and assumes nothing about which change. A
file is copied when the installed release has one with its digest, patched from the file at its
own path only when the patch is smaller than the file whole (a patch no smaller costs a base, and
a chance to fail, for nothing), and carried whole otherwise. Every new file's digest and the digest
of each installed file it starts from is in the header: a base that is missing or was changed
fails `Delta::rebuild` before anything is written, and the updater falls back to downloading the
whole package as it always has.

The delta is a release asset listed in the release's signed `SHA256SUMS.txt`, so its digests are
as trustworthy as the package's own.

The format is `MAGIC`, the header's length as a little-endian `u64`, the JSON header, then the
blobs it refers to by offset. A header longer than `MAX_HEADER` (16 MiB, where a release's file
list is a few kilobytes) is refused before it is allocated, and every entry's path must stay
inside the folder it is rebuilt into (`stays_inside`: relative, `/`-separated, no `\`, `:`, `.`
or `..` part). `Delta::rebuild` writes into an empty folder.

Files the installer needs beside the program files travel as extras: a `.deb`'s control archive,
and Windows' installer without its payload (`WINDOWS_INSTALLER`), which is staged as `UPDATE_EXE`
with the rebuilt files in `files` beside it, where it reads them (`$EXEDIR\files`). An AppImage is
one file, `APPIMAGE`, patched whole. A Windows patch without the update installer among its
extras is refused by `stage_windows`: nothing would run the staged files. A file copied from the
installation is checked before anything is written, as a patched one is.

A Windows installation holds no links and its files have no mode (every file reads as not
executable), so the test releases hold links and executables only on Unix.

What a patch rebuilds is staged exactly as the whole package's download is, so it installs the
same way and no installer learns a second path: the new `.app` bundle on macOS, the new AppImage,
a `.deb` of the new files handed to the package manager (`dpkg -i`), and on Windows the release's
update installer, which writes the files beside it as the full installer writes its own. The
updater checks that the patch goes from the installed version to the release it is fetching
before rebuilding anything.

The `.deb` is written by the updater (`write_deb`) from the rebuilt files and the release's own
control archive, carried as an extra. Its `data.tar` is uncompressed, which dpkg reads as it
reads any compressed one. Every folder, including each parent of a file, is listed before
what is in it, with owner root and mtime 0.

## Consequences
A change to the header or its meaning bumps `FORMAT`. The fallback to the whole package must stay
for every way a delta can fail. The Windows installer script and `stage_windows` must agree on the
`files` folder beside the installer.

## Where
- `crates/kchess-delta/src/lib.rs`: crate root, `build`, `patched_or_whole`, `Delta`, `Delta::open`, `Delta::rebuild`, `stays_inside`, `MAX_HEADER`, `APPIMAGE`, `WINDOWS_INSTALLER`, `UPDATE_EXE`, `stage_windows`
- `crates/kchess-delta/src/tests.rs`: `releases`, `file`, `a_windows_patch_stages_the_files_beside_the_update_installer`, `a_missing_or_changed_base_is_refused`, `a_damaged_delta_is_refused`, `a_changed_file_to_copy_is_refused`
- `crates/kchess-updater/src/patch.rs`: `rebuild`, `write_deb`
- `tooling/xtask/src/deltas.rs`
- `tooling/xtask/src/package/windows.rs`: `Payload::Beside`, `update_installer`

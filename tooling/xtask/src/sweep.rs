//! Deletes the object files in the build folder that no program needs any more: in each unit's
//! own `out` folder since Cargo 1.100 (`build/<package>/<hash>/out`), in `deps` before.
//!
//! On macOS a debug build keeps each program's compiled objects (`*.rcgu.o`) beside it: its debug
//! info stays in them, and the program's debug map names them (`split-debuginfo = "unpacked"`,
//! Cargo's default there). An incremental build names them afresh every time and leaves the old
//! ones behind, so `target/debug/deps` only grows: 588,561 files (47 GB) by 2026-11-10, and
//! every build step slowed down with it. `check-fast` after a one-line `kchess-core` edit took
//! 213–246 s; with the 503,000 objects no program named deleted, 89–92 s. A library's objects
//! are never needed loose: programs name them inside the library's `.rlib`.
//!
//! It runs after the sweep of builds no current build uses (`superseded.rs`), which goes on every
//! platform.
//!
//! So `check-fast`, `check` and `app` first delete every loose object that is neither named by
//! the debug map of the program or library it was compiled for, nor that program's own when it
//! cannot be read. They skip a folder while a build holds Cargo's lock on it, whose objects may
//! be about to be linked.

use std::collections::HashSet;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use crate::util::say;

/// A 64-bit Mach-O file's magic number, as its first four bytes read little-endian.
const MH_MAGIC_64: u32 = 0xfeed_facf;
/// The load command that locates the symbol and string tables.
const LC_SYMTAB: u32 = 0x2;
/// A debug-map entry naming an object file.
const N_OSO: u8 = 0x66;
/// The bytes of a 64-bit symbol table entry (`nlist_64`).
const NLIST_64: usize = 16;
/// The file in a profile folder whose time is the last sweep's.
const SWEPT: &str = ".kchess-swept";
/// The longest object path read from the string table.
const LONGEST_PATH: usize = 4096;

/// Sweeps the build folder: the units no current build uses (`superseded.rs`) on every platform,
/// then on macOS the objects no program uses, saying what went; then the build folders of the
/// other worktrees nobody is building in (`worktrees.rs`). With `dry_run`, deletes nothing and says
/// what would go, and whether a build would be refused. Refuses a build afterwards when the disk
/// is still too full for one.
pub fn build_folder(dry_run: bool) -> crate::util::Result {
    let target = target_folder(std::env::var_os("CARGO_TARGET_DIR"));
    let root = crate::util::root();
    let mut messages = sweep_all(&target, &root, dry_run, cfg!(target_os = "macos"));
    messages.extend(crate::worktrees::sweep(&root, dry_run));
    for message in messages {
        say(&message);
    }
    let space = crate::worktrees::enough_space(crate::worktrees::free_space(&root));
    if dry_run {
        if let Err(why) = space {
            say(&format!("A build would be refused: {why}"));
        }
        Ok(())
    } else {
        space
    }
}

/// Sweeps every profile folder in `target`, the build folder of the workspace at `workspace`, and
/// its objects when `objects`: what to say about it.
fn sweep_all(target: &Path, workspace: &Path, dry_run: bool, objects: bool) -> Vec<String> {
    let folders = profile_folders(target);
    let targets = crate::superseded::workspace_targets(workspace);
    let (units, unit_bytes) = folders
        .iter()
        .map(|profile| superseded(profile, targets.as_ref(), dry_run))
        .fold((0, 0), |(units, bytes), (more, size)| {
            (units + more, bytes + size)
        });
    let (files, bytes) = if objects {
        folders
            .iter()
            .map(|profile| sweep(profile, dry_run))
            .fold((0, 0), |(files, bytes), (more, size)| {
                (files + more, bytes + size)
            })
    } else {
        (0, 0)
    };
    [
        units_summary(units, unit_bytes, dry_run),
        summary(files, bytes, dry_run),
    ]
    .into_iter()
    .flatten()
    .collect()
}

/// What a sweep of objects says: nothing when it found none.
fn summary(files: usize, bytes: u64, dry_run: bool) -> Option<String> {
    let plural = if files == 1 { "" } else { "s" };
    let verb = if dry_run { "Would delete" } else { "Deleted" };
    (files > 0).then(|| {
        format!(
            "{verb} {files} object file{plural} no program uses ({} MB).",
            bytes / 1_000_000
        )
    })
}

/// What a sweep of units no current build uses says: nothing when it found none.
fn units_summary(units: usize, bytes: u64, dry_run: bool) -> Option<String> {
    let plural = if units == 1 { "" } else { "s" };
    let verb = if dry_run { "Would delete" } else { "Deleted" };
    (units > 0).then(|| {
        format!(
            "{verb} {units} build{plural} no current build uses ({:.1} GB).",
            bytes as f64 / 1e9
        )
    })
}

/// Deletes, under Cargo's build lock, the units of one profile folder that no current build of
/// the workspace's `targets` uses: how many, and their size.
fn superseded(
    profile: &Path,
    targets: Option<&crate::superseded::Targets>,
    dry_run: bool,
) -> (usize, u64) {
    let Some(_lock) = build_lock(profile) else {
        return (0, 0);
    };
    let plan = crate::superseded::plan(profile, targets);
    if dry_run {
        (plan.units, plan.bytes)
    } else {
        (plan.units, crate::superseded::delete(&plan))
    }
}

/// The build folder: `CARGO_TARGET_DIR` (given), else the repository's `target`.
fn target_folder(cargo_target_dir: Option<std::ffi::OsString>) -> PathBuf {
    cargo_target_dir
        .map(PathBuf::from)
        .unwrap_or_else(|| crate::util::root().join("target"))
}

/// The profile folders of the build folder `target`: `target/<profile>` and
/// `target/<triple or tool>/<profile>`, each a folder Cargo keeps its locks in (`LOCKS`), which
/// every build since Cargo 1.100 takes, or a `deps` folder, which every build before it wrote.
pub(crate) fn profile_folders(target: &Path) -> Vec<PathBuf> {
    let is_profile = |folder: &Path| {
        folder.join("deps").is_dir() || LOCKS.iter().any(|name| folder.join(name).is_file())
    };
    let mut folders = Vec::new();
    for first in crate::util::subfolders(target) {
        if is_profile(&first) {
            folders.push(first.clone());
        }
        folders.extend(
            crate::util::subfolders(&first)
                .into_iter()
                .filter(|second| is_profile(second)),
        );
    }
    folders.sort();
    folders
}

/// The folders of `profile` that hold programs and their loose objects: each unit's `out` (but a
/// build script run's, which is the script's own) and, from before Cargo 1.100, `deps`.
fn object_folders(profile: &Path) -> Vec<PathBuf> {
    let mut folders: Vec<PathBuf> = crate::util::subfolders(&profile.join("build"))
        .iter()
        .flat_map(|package| crate::util::subfolders(package))
        .filter(|unit| unit.join("fingerprint").is_dir() && !unit.join("run").is_dir())
        .map(|unit| unit.join("out"))
        .filter(|out| out.is_dir())
        .collect();
    if profile.join("deps").is_dir() {
        folders.push(profile.join("deps"));
    }
    folders.sort();
    folders
}

/// Deletes one profile folder's stale objects under Cargo's build lock: how many, and their size.
/// With `dry_run`, only counts them.
fn sweep(profile: &Path, dry_run: bool) -> (usize, u64) {
    let Some(_lock) = build_lock(profile) else {
        return (0, 0);
    };
    // A program's objects change only when it is built again, so one not built since the last
    // sweep keeps them unread: a sweep after a rebuild reads a few programs, not hundreds.
    let marker = profile.join(SWEPT);
    let since = crate::util::modified(&marker);
    let unchanged = |path: &Path| {
        since.is_some_and(|since| crate::util::modified(path).is_some_and(|built| built <= since))
    };
    let mut deleted = (0, 0);
    for folder in object_folders(profile) {
        let names: Vec<String> = std::fs::read_dir(&folder)
            .map(|entries| {
                entries
                    .flatten()
                    .filter_map(|entry| entry.file_name().into_string().ok())
                    .collect()
            })
            .unwrap_or_default();
        let stale = stale(&names, |image| {
            let path = folder.join(image);
            if unchanged(&path) {
                Image::Kept
            } else {
                debug_map_of(&path)
            }
        });
        for name in stale {
            let path = folder.join(&name);
            let size = std::fs::metadata(&path).map_or(0, |file| file.len());
            if dry_run || std::fs::remove_file(&path).is_ok() {
                deleted = (deleted.0 + 1, deleted.1 + size);
            }
        }
    }
    if !dry_run {
        let _ = std::fs::write(&marker, b"");
    }
    deleted
}

/// The lock files Cargo keeps in a profile folder.
pub(crate) use kchess_testkit::build::LOCKS;

/// Cargo's locks on a profile folder, held while no build is running there; `None` while one is
/// (or when they cannot be opened), so its objects are left alone.
pub(crate) fn build_lock(profile: &Path) -> Option<Vec<File>> {
    let mut held = Vec::new();
    for name in LOCKS {
        let path = profile.join(name);
        if !path.exists() {
            continue;
        }
        let file = File::options().read(true).write(true).open(&path).ok()?;
        file.try_lock().ok()?;
        held.push(file);
    }
    Some(held)
}

/// What a program's or library's file tells about the objects compiled for it.
#[derive(Debug, PartialEq)]
enum Image {
    /// Not there: its objects are left from a build no longer kept, or are a library's.
    Missing,
    /// There, and not a Mach-O file this reads or not built since the last sweep: its objects
    /// are kept.
    Kept,
    /// The objects its debug map names, by file name.
    Names(HashSet<String>),
}

/// The loose objects among a folder's file `names` that no program needs, given what each
/// program's or library's file (by name) holds. An object `<unit>.<…>.rcgu.o` belongs to the
/// program `<unit>` or the library `lib<unit>.dylib` beside it: `<crate>-<hash>` in `deps`, and
/// in a unit's own `out` since Cargo 1.100 the same, or a program's bare name (`kchess-cli`'s
/// `kchess_cli`).
fn stale(names: &[String], image: impl Fn(&str) -> Image) -> Vec<String> {
    let present: HashSet<&str> = names.iter().map(String::as_str).collect();
    let mut images: std::collections::HashMap<&str, Image> = std::collections::HashMap::new();
    let mut stale = Vec::new();
    for name in names {
        let Some((unit, _)) = name
            .strip_suffix(".rcgu.o")
            .and_then(|object| object.split_once('.'))
        else {
            continue;
        };
        let known = images.entry(unit).or_insert_with(|| {
            let dylib = format!("lib{unit}.dylib");
            if present.contains(unit) {
                image(unit)
            } else if present.contains(dylib.as_str()) {
                image(&dylib)
            } else {
                Image::Missing
            }
        });
        let needed = match known {
            Image::Missing => false,
            Image::Kept => true,
            Image::Names(names) => names.contains(name),
        };
        if !needed {
            stale.push(name.clone());
        }
    }
    stale
}

fn debug_map_of(path: &Path) -> Image {
    match File::open(path)
        .ok()
        .and_then(|mut file| debug_map(&mut file))
    {
        Some(names) => Image::Names(names),
        None => Image::Kept,
    }
}

/// The file names of the loose objects a 64-bit Mach-O file's debug map names (its `N_OSO`
/// symbols); objects inside a library (`….rlib(….o)`) are not loose and left out. `None` when
/// the file is not one.
fn debug_map(file: &mut (impl Read + Seek)) -> Option<HashSet<String>> {
    let header = read_at(file, 0, 32)?;
    if u32_at(&header, 0) != MH_MAGIC_64 {
        return None;
    }
    let count = u32_at(&header, 16);
    let commands = read_at(file, 32, u32_at(&header, 20) as usize)?;
    let mut at = 0;
    let mut table = None;
    for _ in 0..count {
        let command = commands.get(at..at + 8)?;
        let size = u32_at(command, 4) as usize;
        if u32_at(command, 0) == LC_SYMTAB {
            let symtab = commands.get(at..at + 24)?;
            table = Some((
                u64::from(u32_at(symtab, 8)),
                u64::from(u32_at(symtab, 12)),
                u64::from(u32_at(symtab, 16)),
            ));
            break;
        }
        // Every command is a whole number of 8-byte words: anything else is not a Mach-O file.
        if size < 8 || !size.is_multiple_of(8) {
            return None;
        }
        at += size;
    }
    let (symbols, count, strings) = table?;
    let entries = read_at(
        file,
        symbols,
        usize::try_from(count).ok()?.checked_mul(NLIST_64)?,
    )?;
    let mut names = HashSet::new();
    for entry in entries.as_chunks::<NLIST_64>().0 {
        if entry[4] != N_OSO {
            continue;
        }
        let text = read_at_most(file, strings + u64::from(u32_at(entry, 0)), LONGEST_PATH)?;
        let path = &text[..text.iter().position(|&byte| byte == 0)?];
        let path = String::from_utf8_lossy(path);
        let name = path.rsplit('/').next().unwrap_or(&path);
        if !name.contains('(') {
            names.insert(name.to_string());
        }
    }
    Some(names)
}

fn u32_at(bytes: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]])
}

/// Exactly `len` bytes from `at`, if the file has them: a damaged table's size is never allocated.
fn read_at(file: &mut (impl Read + Seek), at: u64, len: usize) -> Option<Vec<u8>> {
    let end = file.seek(SeekFrom::End(0)).ok()?;
    if at.checked_add(len as u64)? > end {
        return None;
    }
    let mut bytes = vec![0; len];
    file.seek(SeekFrom::Start(at)).ok()?;
    file.read_exact(&mut bytes).ok()?;
    Some(bytes)
}

/// Up to `len` bytes from `at`: fewer at the end of the file.
fn read_at_most(file: &mut (impl Read + Seek), at: u64, len: usize) -> Option<Vec<u8>> {
    file.seek(SeekFrom::Start(at)).ok()?;
    let mut bytes = Vec::with_capacity(len);
    file.take(len as u64).read_to_end(&mut bytes).ok()?;
    Some(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    /// A 64-bit Mach-O file with one other load command, then a symbol table of the given
    /// `(type, string)` symbols.
    fn mach_o(symbols: &[(u8, &str)]) -> Vec<u8> {
        let mut strings = vec![0u8];
        let mut entries = Vec::new();
        for (kind, text) in symbols {
            entries.extend((strings.len() as u32).to_le_bytes());
            entries.push(*kind);
            entries.extend([0u8; 11]);
            strings.extend(text.as_bytes());
            strings.push(0);
        }
        let symbols_at = 32 + 8 + 16 + 24;
        let strings_at = symbols_at + entries.len();
        let mut file = Vec::new();
        for word in [MH_MAGIC_64, 0x0100_000c, 0, 2, 3, 48, 0, 0] {
            file.extend(word.to_le_bytes());
        }
        // Unrelated commands before the symbol table's: one of the smallest size, one longer.
        for word in [0x2a_u32, 8, 0x1b, 16, 0, 0] {
            file.extend(word.to_le_bytes());
        }
        for word in [
            LC_SYMTAB,
            24,
            symbols_at as u32,
            symbols.len() as u32,
            strings_at as u32,
            strings.len() as u32,
        ] {
            file.extend(word.to_le_bytes());
        }
        file.extend(entries);
        file.extend(strings);
        file
    }

    fn set(names: &[&str]) -> HashSet<String> {
        names.iter().map(|name| name.to_string()).collect()
    }

}

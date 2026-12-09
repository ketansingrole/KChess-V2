//! `SHA256SUMS.txt` (`kchess_delta::sums`): what packaging writes beside the packages, the
//! release writes over all its assets (`cargo xtask sums`), the release key signs, and installed
//! apps check every download against.

use std::path::Path;

pub use kchess_delta::sums::{FILE, SIGNATURE, listed};

use crate::util::{Result, say};

/// The SHA-256 of the file at `path`, in lowercase hex.
pub fn file(path: &Path) -> Result<String> {
    kchess_delta::file_digest(path).map_err(|cause| format!("{}: {cause}", path.display()))
}

/// Write `dir/SHA256SUMS.txt` listing every other file in `dir`, by name; its text.
pub fn write(dir: &Path) -> Result<String> {
    let mut files: Vec<_> = std::fs::read_dir(dir)
        .map_err(|cause| format!("{}: {cause}", dir.display()))?
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.is_file())
        .filter(|path| {
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            name != FILE && name != SIGNATURE
        })
        .collect();
    files.sort();
    let mut sums = String::new();
    for path in &files {
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        sums.push_str(&kchess_delta::sums::line(&file(path)?, &name));
    }
    std::fs::write(dir.join(FILE), &sums).map_err(|cause| cause.to_string())?;
    Ok(sums)
}

/// `sums <dir>`: write the release's checksums (release CI, before they are signed).
pub fn run(dir: &Path) -> Result {
    let sums = write(dir)?;
    say(&format!(
        "{} lists {} files.",
        dir.join(FILE).display(),
        sums.lines().count()
    ));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const HELLO: &str = "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824";

}

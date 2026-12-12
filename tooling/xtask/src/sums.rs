use std::path::Path;

pub use kchess_delta::sums::{FILE, SIGNATURE, listed};

use crate::util::{Result, say};

pub fn file(path: &Path) -> Result<String> {
    kchess_delta::file_digest(path).map_err(|cause| format!("{}: {cause}", path.display()))
}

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

pub fn run(dir: &Path) -> Result {
    let sums = write(dir)?;
    say(&format!(
        "{} lists {} files.",
        dir.join(FILE).display(),
        sums.lines().count()
    ));
    Ok(())
}

//! The Cargo executables and pinned Stockfish that release CI passes to the packagers.

use std::fs::{self, File};
use std::io;
use std::path::Path;

use kchess_delta::installed;

use crate::util::{Result, root, say};

fn names() -> [String; 4] {
    [
        super::NAME,
        installed::SERVICE,
        installed::CLI,
        installed::VOICE_HELPER,
    ]
    .map(installed::program)
}

fn stockfish_files() -> [String; 2] {
    [installed::program(installed::STOCKFISH), "VERSION".into()]
}

fn export(target: &Path, file: File) -> io::Result<()> {
    let mut archive = tar::Builder::new(file);
    for (folder, name) in names()
        .into_iter()
        .map(|name| ("release", name))
        .chain(stockfish_files().map(|name| (super::STOCKFISH_DIR, name)))
    {
        let path = target.join(folder).join(&name);
        let metadata = fs::symlink_metadata(&path)?;
        if !metadata.is_file() || metadata.len() == 0 {
            return Err(io::Error::other(format!(
                "{} is not a release file",
                path.display()
            )));
        }
        archive.append_path_with_name(path, name)?;
    }
    archive.into_inner()?.sync_all()
}

fn restore(file: File, target: &Path) -> io::Result<()> {
    fs::create_dir_all(target)?;
    let staged = tempfile::tempdir_in(target)?;
    let names = names();
    let stockfish = stockfish_files();
    let mut archive = tar::Archive::new(file);
    for entry in archive.entries()? {
        let mut entry = entry?;
        let path = entry.path()?;
        if !names
            .iter()
            .chain(&stockfish)
            .any(|name| path == Path::new(name))
            || !entry.header().entry_type().is_file()
            || entry.size() == 0
            || staged.path().join(&path).exists()
        {
            return Err(io::Error::other(format!(
                "Unexpected executable in archive: {}",
                path.display()
            )));
        }
        let path = staged.path().join(path);
        entry.unpack(path)?;
    }
    // Check the whole archive before replacing any executable. The tar preserves executable bits
    // through GitHub's artifact service, which would reset permissions on individual files.
    for name in &names {
        let path = staged.path().join(name);
        if !path.is_file() {
            return Err(io::Error::other(format!(
                "Executable archive is missing {name}"
            )));
        }
    }
    // Older archives leave both engine files out. A partial engine cannot be reused.
    let [engine, version] = stockfish.each_ref().map(|name| staged.path().join(name));
    let has_stockfish = engine.is_file();
    if has_stockfish != version.is_file() {
        return Err(io::Error::other(
            "Executable archive has incomplete Stockfish files",
        ));
    }
    let release = target.join("release");
    fs::create_dir_all(&release)?;
    for name in names {
        fs::rename(staged.path().join(&name), release.join(&name))?;
    }
    if has_stockfish {
        let destination = target.join(super::STOCKFISH_DIR);
        fs::create_dir_all(&destination)?;
        for name in stockfish {
            fs::rename(staged.path().join(&name), destination.join(&name))?;
        }
    }
    Ok(())
}

pub fn run(args: &[String]) -> Result {
    let target = root().join("target");
    let result = match args {
        [mode, archive] if mode == "export" => {
            say(&format!(
                "Archiving prebuilt release executables in {archive}."
            ));
            File::create(archive).and_then(|file| export(&target, file))
        }
        [mode, archive] if mode == "restore" => {
            say(&format!(
                "Restoring prebuilt release executables from {archive}."
            ));
            File::open(archive).and_then(|file| restore(file, &target))
        }
        _ => return Err("Usage: cargo xtask package-binaries <export|restore> <archive>".into()),
    };
    result.map_err(|cause| format!("Release executables: {cause}"))
}

#[cfg(test)]
mod tests {
    use super::*;

}

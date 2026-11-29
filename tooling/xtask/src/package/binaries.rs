//! The four Cargo executables that release CI passes to the signing and packaging jobs.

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

fn export(source: &Path, file: File) -> io::Result<()> {
    let mut archive = tar::Builder::new(file);
    for name in names() {
        let path = source.join(&name);
        let metadata = fs::symlink_metadata(&path)?;
        if !metadata.is_file() || metadata.len() == 0 {
            return Err(io::Error::other(format!(
                "{} is not a built executable",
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
    let mut archive = tar::Archive::new(file);
    for entry in archive.entries()? {
        let mut entry = entry?;
        let path = entry.path()?;
        if !names.iter().any(|name| path == Path::new(name))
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
    for name in names {
        fs::rename(staged.path().join(&name), target.join(&name))?;
    }
    Ok(())
}

pub fn run(args: &[String]) -> Result {
    let target = root().join("target/release");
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

    #[test]
    fn the_release_executables_round_trip_with_their_permissions() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("source");
        let target = dir.path().join("target");
        let archive = dir.path().join("binaries.tar");
        fs::create_dir(&source).unwrap();
        for name in names() {
            let path = source.join(&name);
            fs::write(&path, &name).unwrap();
            super::super::executable(&path).unwrap();
        }
        export(&source, File::create(&archive).unwrap()).unwrap();
        restore(File::open(&archive).unwrap(), &target).unwrap();
        for name in names() {
            let path = target.join(&name);
            assert_eq!(fs::read_to_string(&path).unwrap(), name);
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                assert_ne!(fs::metadata(&path).unwrap().permissions().mode() & 0o111, 0);
            }
        }
    }

    #[test]
    fn an_incomplete_archive_cannot_replace_a_binary() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("target");
        fs::create_dir(&target).unwrap();
        let name = &names()[0];
        let existing = target.join(name);
        fs::write(&existing, "original").unwrap();
        let archive = dir.path().join("incomplete.tar");
        let mut tar = tar::Builder::new(File::create(&archive).unwrap());
        tar.append_path_with_name(&existing, name).unwrap();
        tar.finish().unwrap();
        let error = restore(File::open(&archive).unwrap(), &target).unwrap_err();
        assert!(error.to_string().contains("archive is missing"), "{error}");
        assert_eq!(fs::read_to_string(existing).unwrap(), "original");
    }
}

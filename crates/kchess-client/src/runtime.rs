use std::path::{Path, PathBuf};

use kchess_delta::file_digest;

use crate::protocol;
pub(crate) fn install(bundled: &Path, runtime: &Path) -> std::io::Result<PathBuf> {
    install_into(bundled, &runtime.join(protocol::release()))
}

pub(crate) fn install_into(bundled: &Path, dir: &Path) -> std::io::Result<PathBuf> {
    let name = bundled
        .file_name()
        .ok_or_else(|| std::io::Error::other("the service binary has no name"))?;
    let target = dir.join(name);
    let wanted = file_digest(bundled)?;
    if file_digest(&target).is_ok_and(|found| found == wanted) {
        return Ok(target);
    }
    std::fs::create_dir_all(dir)?;
    let temporary = dir.join(format!(
        ".{}-{}",
        name.to_string_lossy(),
        std::process::id()
    ));
    kchess_host::executables::copy_executable(bundled, &temporary)?;
    if file_digest(&temporary)? != wanted {
        let _ = std::fs::remove_file(&temporary);
        return Err(std::io::Error::other("the copied service binary differs"));
    }
    std::fs::rename(&temporary, &target)?;
    Ok(target)
}
pub fn remove_other_releases(root: &Path) {
    let ours = protocol::release();
    let Ok(entries) = std::fs::read_dir(root) else {
        return;
    };
    for entry in entries.flatten() {
        if entry.file_name().to_string_lossy() != ours {
            let _ = std::fs::remove_dir_all(entry.path());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_release_is_copied_once_and_replaced_when_it_differs() {
        let source = tempfile::tempdir().expect("source");
        let runtime = tempfile::tempdir().expect("runtime");
        let bundled = source.path().join("kchess-service");
        std::fs::write(&bundled, b"first build").expect("bundled");
        let copy = install_into(&bundled, runtime.path()).expect("copied");
        assert_eq!(std::fs::read(&copy).expect("copy"), b"first build");
        let modified = std::fs::metadata(&copy)
            .expect("copy")
            .modified()
            .expect("time");
        assert_eq!(
            install_into(&bundled, runtime.path()).expect("reused"),
            copy
        );
        assert_eq!(
            std::fs::metadata(&copy)
                .expect("copy")
                .modified()
                .expect("time"),
            modified
        );
        std::fs::write(&bundled, b"second build").expect("bundled");
        install_into(&bundled, runtime.path()).expect("replaced");
        assert_eq!(std::fs::read(&copy).expect("copy"), b"second build");
        let leftovers: Vec<_> = std::fs::read_dir(runtime.path())
            .expect("runtime")
            .flatten()
            .filter(|entry| entry.file_name().to_string_lossy().starts_with('.'))
            .collect();
        assert!(leftovers.is_empty(), "no temporary files are left");
    }
}

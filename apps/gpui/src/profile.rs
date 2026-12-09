//! Where the app keeps its data: the profile every KChess release has used, with its games,
//! settings and accounts. `KCHESS_USER_DATA_DIR` picks another profile (isolated tests,
//! development with fresh data); `kchess_client::Layout` resolves it, as it does for the CLI.

use std::path::PathBuf;

/// The product name, which names the profile folder.
pub(crate) const APP_NAME: &str = kchess_client::layout::APP_NAME;

#[cfg(test)]
thread_local! {
    /// The test's own profile (`e2e::Harness`): tests run in parallel on their own threads, so the
    /// process-wide `KCHESS_USER_DATA_DIR` cannot give each its own.
    pub(crate) static TEST_DATA_DIR: std::cell::RefCell<Option<PathBuf>> = const { std::cell::RefCell::new(None) };
}

/// The profile folder, created if it is missing.
pub(crate) fn data_dir() -> std::io::Result<PathBuf> {
    #[cfg(test)]
    if let Some(dir) = TEST_DATA_DIR.with_borrow(Clone::clone) {
        std::fs::create_dir_all(&dir)?;
        return Ok(dir);
    }
    let dir = kchess_client::Layout::current().profile();
    std::fs::create_dir_all(&dir)?;
    Ok(dir)
}

#[cfg(test)]
mod tests {

}

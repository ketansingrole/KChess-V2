use std::path::PathBuf;

pub(crate) const APP_NAME: &str = kchess_client::layout::APP_NAME;

#[cfg(test)]
thread_local! {
    pub(crate) static TEST_DATA_DIR: std::cell::RefCell<Option<PathBuf>> = const { std::cell::RefCell::new(None) };
}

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

//! The engines development, CI and packaging run: the Stockfish KChess ships, fetched by
//! kchess-core's own installer (its `fetch_stockfish` example), and Fairy-Stockfish, built from
//! its pinned source (`fairy`). `cargo xtask engines` gives both to CI's tests.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use crate::util::{Result, root, say};

/// The shipped Stockfish's program in `dir` when the folder already holds the pinned release
/// (the core's installer records its tag in `VERSION`).
fn fetched(dir: &Path) -> Option<PathBuf> {
    let program = dir.join(kchess_delta::installed::program(
        kchess_delta::installed::STOCKFISH,
    ));
    let version = std::fs::read_to_string(dir.join("VERSION")).ok()?;
    (program.is_file() && version.trim() == crate::pinned::stockfish_tag()).then_some(program)
}

/// The shipped Stockfish in `dir`, fetched there unless it already is; its path. Fetching builds
/// the core's installer, so a folder that holds the release is answered without it (CI's kept
/// engines). `release` builds the fetcher as packaging builds everything else, so it reuses that
/// build.
pub fn stockfish(dir: &Path, release: bool) -> Result<PathBuf> {
    if let Some(program) = fetched(dir) {
        return Ok(program);
    }
    say(&format!("Fetching Stockfish into {}…", dir.display()));
    let mut cargo = Command::new("cargo");
    cargo.arg("run");
    if release {
        cargo.arg("--release");
    }
    let out = cargo
        .args([
            "--locked",
            "-q",
            "-p",
            "kchess-core",
            "--example",
            "fetch_stockfish",
            "--",
        ])
        .arg(dir)
        .current_dir(root())
        .stderr(Stdio::inherit())
        .output()
        .map_err(|cause| format!("Could not fetch Stockfish: {cause}"))?;
    if !out.status.success() {
        return Err(format!("Fetching Stockfish failed ({}).", out.status));
    }
    Ok(PathBuf::from(String::from_utf8_lossy(&out.stdout).trim()))
}

fn variables(stockfish: &Path, fairy: &Path) -> String {
    format!(
        "KCHESS_ENGINE_PATH={}\nKCHESS_VARIANT_ENGINE_PATH={}\n",
        stockfish.display(),
        fairy.display()
    )
}

/// `engines [--github-env] <stockfish folder>`: fetch Stockfish into the folder and build
/// Fairy-Stockfish, then print the variables that name them, or with `--github-env` add them to
/// the file `GITHUB_ENV` names, so the job's later steps have them.
pub fn run(args: &[String]) -> Result {
    let fetch = |dir: &Path| Ok((stockfish(dir, false)?, crate::fairy::build()?));
    if let Some(text) = run_with(args, fetch, std::env::var_os("GITHUB_ENV"))? {
        print!("{text}");
    }
    Ok(())
}

/// `run` with `fetch` making the engines for a Stockfish folder and `github_env` the job's
/// environment file; the text to print, when it goes to no file.
fn run_with(
    args: &[String],
    fetch: impl FnOnce(&Path) -> Result<(PathBuf, PathBuf)>,
    github_env: Option<std::ffi::OsString>,
) -> Result<Option<String>> {
    let to_file = args.iter().any(|arg| arg == "--github-env");
    let dir = args
        .iter()
        .find(|arg| !arg.starts_with("--"))
        .ok_or("engines needs the folder to fetch Stockfish into.")?;
    let (stockfish, fairy) = fetch(Path::new(dir))?;
    let text = variables(&stockfish, &fairy);
    if !to_file {
        return Ok(Some(text));
    }
    let file = github_env.ok_or("--github-env needs GITHUB_ENV (CI).")?;
    append(Path::new(&file), &text)?;
    Ok(None)
}

fn append(file: &Path, text: &str) -> Result {
    use std::io::Write as _;
    std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(file)
        .and_then(|mut file| file.write_all(text.as_bytes()))
        .map_err(|cause| format!("{}: {cause}", file.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

}

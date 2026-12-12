use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use crate::util::{Result, root, say};

fn pinned_release_in(dir: &Path) -> Option<PathBuf> {
    let program = dir.join(kchess_delta::installed::program(
        kchess_delta::installed::STOCKFISH,
    ));
    let version = std::fs::read_to_string(dir.join("VERSION")).ok()?;
    (program.is_file() && version.trim() == crate::pinned::stockfish_tag()).then_some(program)
}

pub fn stockfish(dir: &Path, release: bool) -> Result<PathBuf> {
    if let Some(program) = pinned_release_in(dir) {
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

pub fn run(args: &[String]) -> Result {
    let fetch = |dir: &Path| Ok((stockfish(dir, false)?, crate::fairy::build()?));
    if let Some(text) = run_with(args, fetch, std::env::var_os("GITHUB_ENV"))? {
        print!("{text}");
    }
    Ok(())
}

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

use std::collections::HashMap;
use std::path::Path;

use crate::pinned::{self, Pin, Source};
use crate::util::{Result, output, say};

#[derive(Debug, PartialEq)]
struct Newer {
    version: String,
    page: String,
    file: String,
    digest: Option<String>,
}

fn version(tag: &str) -> Option<Vec<u64>> {
    let tag = tag.trim_start_matches(|c: char| !c.is_ascii_digit());
    if tag.is_empty() {
        return None;
    }
    tag.split('.')
        .map(|part| {
            (!part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit()))
                .then(|| part.parse().ok())
                .flatten()
        })
        .collect()
}

fn pinned_file_in_release(pin: &Pin, tag: &str) -> String {
    let digits = |tag: &'_ str| {
        tag.trim_start_matches(|c: char| !c.is_ascii_digit())
            .to_string()
    };
    let pinned = digits(pin.version);
    if pinned.is_empty() {
        return pin.file.to_string();
    }
    pin.file.replace(&pinned, &digits(tag))
}

fn newer_release(answer: &str, pin: &Pin) -> Result<Option<Newer>> {
    let unreadable = |why: &str| format!("GitHub's list of releases is unreadable: {why}.");
    let releases: serde_json::Value =
        serde_json::from_str(answer).map_err(|cause| unreadable(&cause.to_string()))?;
    let releases = releases
        .as_array()
        .ok_or_else(|| unreadable("it is not a list"))?;
    let pinned = version(pin.version)
        .ok_or_else(|| format!("The pinned release {} is no version.", pin.version))?;
    let flag = |release: &serde_json::Value, key: &str| release[key].as_bool().unwrap_or(false);
    let versioned: Vec<_> = releases
        .iter()
        .filter(|release| !flag(release, "draft") && !flag(release, "prerelease"))
        .filter_map(|release| {
            let tag = release["tag_name"].as_str()?;
            Some((version(tag)?, tag, release))
        })
        .collect();
    if versioned.is_empty() {
        return Err(unreadable("it names no versioned release"));
    }
    let asset = |release: &serde_json::Value, file: &str| {
        release["assets"].as_array().and_then(|assets| {
            assets
                .iter()
                .find(|asset| asset["name"].as_str() == Some(file))
                .cloned()
        })
    };
    Ok(versioned
        .into_iter()
        .filter(|(number, ..)| *number > pinned)
        .filter_map(|(number, tag, release)| {
            let file = pinned_file_in_release(pin, tag);
            let asset = asset(release, &file)?;
            Some((number, tag, release, file, asset))
        })
        .max_by(|(a, ..), (b, ..)| a.cmp(b))
        .map(|(_, tag, release, file, asset)| Newer {
            version: tag.to_string(),
            page: release["html_url"].as_str().unwrap_or_default().to_string(),
            file,
            digest: asset["digest"]
                .as_str()
                .map(|digest| digest.trim_start_matches("sha256:").to_string()),
        }))
}

fn newer_commit(answer: &str, pin: &Pin) -> Result<Option<Newer>> {
    let commit: serde_json::Value = serde_json::from_str(answer)
        .map_err(|cause| format!("GitHub's answer for the branch is unreadable: {cause}."))?;
    let sha = commit["sha"]
        .as_str()
        .ok_or("GitHub's answer for the branch names no commit.")?;
    Ok((sha != pin.version).then(|| Newer {
        version: sha.to_string(),
        page: commit["html_url"].as_str().unwrap_or_default().to_string(),
        file: pin.file.to_string(),
        digest: None,
    }))
}

fn report(behind: &[(Pin, &str, Newer)]) -> String {
    let mut text = String::from("Newer releases of the downloads KChess pins are out:\n\n");
    for (pin, file, newer) in behind {
        text += &format!(
            "- **{}** (`{}`, `{}`): pinned `{}`, newest [`{}`]({}).\n",
            pin.name, pin.repo, pin.file, pin.version, newer.version, newer.page
        );
        if let Some(digest) = &newer.digest {
            text += &format!("  Its `{}` has SHA-256 `{digest}`.\n", newer.file);
        }
        text += &format!("  Change the pin in `{file}`.\n");
    }
    text += "\nUpdate a pin in a pull request, checking the downloaded file against its digest: \
             CI then builds and tests with it. `cargo xtask pins --check` answers whether the \
             pins are current.\n";
    text
}

fn check(
    pins: &[(Pin, &'static str)],
    github: impl Fn(&str) -> Result<String>,
) -> Result<Option<String>> {
    let mut answers: HashMap<String, String> = HashMap::new();
    let mut behind = Vec::new();
    for (pin, file) in pins {
        let path = match pin.source {
            Source::Release => format!("repos/{}/releases?per_page=100", pin.repo),
            Source::Commit { branch } => format!("repos/{}/commits/{branch}", pin.repo),
        };
        if !answers.contains_key(&path) {
            let answer = github(&path)?;
            answers.insert(path.clone(), answer);
        }
        let answer = answers.get(&path).map_or("", String::as_str);
        let newer = match pin.source {
            Source::Release => newer_release(answer, pin),
            Source::Commit { .. } => newer_commit(answer, pin),
        }
        .map_err(|cause| format!("{} ({}): {cause}", pin.name, pin.repo))?;
        match newer {
            Some(newer) => behind.push((*pin, *file, newer)),
            None => say(&format!(
                "{} ({}) is current at {}.",
                pin.name, pin.file, pin.version
            )),
        }
    }
    Ok((!behind.is_empty()).then(|| report(&behind)))
}

fn report_file(args: &[String]) -> Result<Option<&String>> {
    if !args.iter().any(|arg| arg == "--check") {
        return Err("pins needs --check.".into());
    }
    match args.iter().position(|arg| arg == "--report") {
        Some(at) => args
            .get(at + 1)
            .map(Some)
            .ok_or_else(|| "--report needs the file to write.".to_string()),
        None => Ok(None),
    }
}

pub fn run(args: &[String]) -> Result {
    let report_file = report_file(args)?;
    let github = |path: &str| output("gh", &["api", path]);
    let Some(text) = check(&pinned::all(), github)? else {
        return Ok(());
    };
    print!("{text}");
    if let Some(path) = report_file {
        std::fs::write(Path::new(path), &text)
            .map_err(|cause| format!("Cannot write {path}: {cause}"))?;
    }
    Err("A pinned download is behind its newest release.".into())
}

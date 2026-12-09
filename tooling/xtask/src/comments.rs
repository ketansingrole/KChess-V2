use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use crate::util::{Result, root, sources_under};

pub const BASELINE: &str = "tooling/xtask/comment-baseline.txt";

const SCANNED: [&str; 3] = ["apps", "crates", "tooling"];

const MARKERS: [&str; 6] = ["///", "//!", "//", "/**", "/*!", "/*"];

#[derive(Debug, PartialEq)]
struct Comment<'a> {
    first: usize,
    last: usize,
    own_line: bool,
    text: &'a str,
}

fn comments(source: &str) -> Vec<Comment<'_>> {
    let mut found = Vec::new();
    let (mut at, mut line) = (0, 1);
    while at < source.len() {
        let rest = &source[at..];
        let length = if rest.starts_with("//") || rest.starts_with("/*") {
            let length = if rest.starts_with("//") {
                rest.find('\n').unwrap_or(rest.len())
            } else {
                block_length(rest)
            };
            let text = &rest[..length];
            let line_start = source[..at].rfind('\n').map_or(0, |newline| newline + 1);
            found.push(Comment {
                first: line,
                last: line + newlines(text),
                own_line: source[line_start..at].trim().is_empty(),
                text,
            });
            length
        } else {
            token_length(rest)
        };
        line += newlines(&rest[..length]);
        at += length;
    }
    found
}

fn newlines(text: &str) -> usize {
    text.bytes().filter(|byte| *byte == b'\n').count()
}

fn block_length(rest: &str) -> usize {
    let (mut depth, mut at) = (0usize, 0);
    while at < rest.len() {
        if rest[at..].starts_with("/*") {
            depth += 1;
            at += 2;
        } else if rest[at..].starts_with("*/") {
            depth -= 1;
            at += 2;
            if depth == 0 {
                return at;
            }
        } else {
            at += next_char_length(&rest[at..]);
        }
    }
    rest.len()
}

fn next_char_length(rest: &str) -> usize {
    rest.chars().next().map_or(1, char::len_utf8)
}

fn token_length(rest: &str) -> usize {
    let word = rest
        .bytes()
        .take_while(|byte| byte.is_ascii_alphanumeric() || *byte == b'_')
        .count();
    let after = &rest[word..];
    let prefix = &rest[..word];
    if matches!(prefix, "r" | "br" | "cr")
        && let Some(length) = raw_string_length(after)
    {
        return word + length;
    }
    if matches!(prefix, "" | "b" | "c") && after.starts_with('"') {
        return word + quoted_length(after);
    }
    if matches!(prefix, "" | "b") && after.starts_with('\'') {
        return word + char_length(after);
    }
    if word > 0 {
        word
    } else {
        next_char_length(rest)
    }
}

fn raw_string_length(after: &str) -> Option<usize> {
    let hashes = after.bytes().take_while(|byte| *byte == b'#').count();
    if after.as_bytes().get(hashes) != Some(&b'"') {
        return None;
    }
    let close = format!("\"{}", "#".repeat(hashes));
    let body = hashes + 1;
    Some(
        after[body..]
            .find(&close)
            .map_or(after.len(), |found| body + found + close.len()),
    )
}

fn quoted_length(after: &str) -> usize {
    let bytes = after.as_bytes();
    let mut at = 1;
    while let Some(byte) = bytes.get(at) {
        match byte {
            b'\\' => at += 2,
            b'"' => return at + 1,
            _ => at += 1,
        }
    }
    after.len()
}

fn char_length(after: &str) -> usize {
    let inner = &after[1..];
    if inner.starts_with('\\') {
        return inner
            .get(2..)
            .and_then(|tail| tail.find('\''))
            .map_or(1, |found| found + 4);
    }
    let width = next_char_length(inner);
    if inner
        .get(width..)
        .is_some_and(|tail| tail.starts_with('\''))
    {
        width + 2
    } else {
        1
    }
}

fn marker(text: &str) -> &'static str {
    MARKERS
        .into_iter()
        .find(|marker| text.starts_with(marker))
        .unwrap_or("//")
}

fn opens_kept_comment(marker: &str, body: &str) -> bool {
    (marker == "//" && (body.starts_with("SAFETY:") || body.starts_with("gpui-lints: allow(")))
        || (marker == "///" && body == "# Safety")
}

pub fn commented_lines(source: &str) -> usize {
    let mut lines = BTreeSet::new();
    let mut kept: Option<(&str, usize)> = None;
    for comment in comments(source) {
        let marker = marker(comment.text);
        let body = comment.text[marker.len()..].trim();
        let continues = comment.own_line
            && kept.is_some_and(|(kept_marker, last)| {
                kept_marker == marker && comment.first == last + 1
            });
        if continues || (comment.own_line && opens_kept_comment(marker, body)) {
            kept = Some((marker, comment.last));
        } else {
            kept = None;
            lines.extend(comment.first..=comment.last);
        }
    }
    lines.len()
}

pub fn sources(repo: &Path) -> Result<Vec<(String, String)>> {
    let mut files = Vec::new();
    for dir in SCANNED {
        sources_under(repo, dir, &mut files)?;
    }
    Ok(files)
}

pub fn counts(files: &[(String, String)]) -> BTreeMap<String, usize> {
    files
        .iter()
        .map(|(path, text)| (path.clone(), commented_lines(text)))
        .filter(|(_, lines)| *lines > 0)
        .collect()
}

pub fn parse_baseline(text: &str) -> Result<BTreeMap<String, usize>> {
    text.lines()
        .filter(|line| !line.trim().is_empty())
        .map(|line| {
            let (path, lines) = line
                .rsplit_once(' ')
                .ok_or_else(|| format!("{BASELINE}: `{line}` is not `<path> <lines>`"))?;
            let lines = lines
                .parse()
                .map_err(|_| format!("{BASELINE}: `{line}` is not `<path> <lines>`"))?;
            Ok((path.to_owned(), lines))
        })
        .collect()
}

fn render(counts: &BTreeMap<String, usize>) -> String {
    counts
        .iter()
        .map(|(path, lines)| format!("{path} {lines}\n"))
        .collect()
}

pub fn total(counts: &BTreeMap<String, usize>) -> usize {
    counts.values().sum()
}

pub struct Drift {
    pub risen: Vec<String>,
    pub fallen: Vec<String>,
}

pub fn drift(baseline: &BTreeMap<String, usize>, counts: &BTreeMap<String, usize>) -> Drift {
    let risen = counts
        .iter()
        .filter_map(|(path, &lines)| {
            let allowed = baseline.get(path).copied().unwrap_or(0);
            (lines > allowed).then(|| format!("{path}: {lines} comment lines, {allowed} allowed"))
        })
        .collect();
    let fallen = baseline
        .iter()
        .filter_map(|(path, &allowed)| {
            let lines = counts.get(path).copied().unwrap_or(0);
            (lines < allowed).then(|| format!("{path}: {lines} comment lines, {allowed} allowed"))
        })
        .collect();
    Drift { risen, fallen }
}

pub fn write_baseline(_: &[String]) -> Result {
    let repo = root();
    let path = repo.join(BASELINE);
    let old = std::fs::read_to_string(&path)
        .ok()
        .and_then(|text| parse_baseline(&text).ok())
        .unwrap_or_default();
    let counts = counts(&sources(&repo)?);
    let Drift { risen, fallen } = drift(&old, &counts);
    std::fs::write(&path, render(&counts)).map_err(|cause| format!("{BASELINE}: {cause}"))?;
    println!(
        "{BASELINE}: {} → {} comment lines in {} files",
        total(&old),
        total(&counts),
        counts.len()
    );
    if !fallen.is_empty() {
        println!("lowered for {} files", fallen.len());
    }
    if !old.is_empty() && !risen.is_empty() {
        println!("raised for: {}", risen.join(", "));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines_of(source: &str) -> Vec<(usize, usize, bool)> {
        comments(source)
            .iter()
            .map(|comment| (comment.first, comment.last, comment.own_line))
            .collect()
    }

    #[test]
    fn finds_line_doc_and_block_comments() {
        let source = "//! crate\n/// item\nfn a() {} // after\n/* one\n two */\n";
        assert_eq!(
            lines_of(source),
            vec![(1, 1, true), (2, 2, true), (3, 3, false), (4, 5, true)]
        );
    }

    #[test]
    fn block_comments_nest() {
        assert_eq!(
            lines_of("/* a /* b */\n c */ x\n// d\n"),
            vec![(1, 2, true), (3, 3, true)]
        );
    }

    #[test]
    fn strings_and_chars_hold_no_comments() {
        let source = concat!(
            "let a = \"http://x /* y\";\n",
            "let b = r#\"// \"quoted\" \"#;\n",
            "let c = b\"//\\\"//\";\n",
            "let d = ['/', '\\'', '\\u{2f}', 'é'];\n",
            "fn e<'a>(f: &'a str) -> &'static str { f }\n",
            "let g = br\"//\";\n",
            "let r#type = 1; // real\n",
        );
        assert_eq!(lines_of(source), vec![(7, 7, false)]);
    }

    #[test]
    fn a_string_spanning_lines_keeps_the_count() {
        assert_eq!(lines_of("let a = \"\n\n\";\n// b\n"), vec![(4, 4, true)]);
    }

    #[test]
    fn safety_comments_and_lint_markers_are_kept() {
        let source = concat!(
            "// SAFETY: the pointer is live.\n",
            "// It outlives the call.\n",
            "unsafe { f() } // not this\n",
            "/// Frees it.\n",
            "///\n",
            "/// # Safety\n",
            "/// Once only.\n",
            "pub unsafe fn g() {}\n",
            "// plain\n",
            "// gpui-lints: allow(update_in_render) the reason\n",
        );
        assert_eq!(commented_lines(source), 4);
    }

    #[test]
    fn the_baseline_reads_what_it_writes() {
        let counts = BTreeMap::from([("a b.rs".to_owned(), 3), ("c.rs".to_owned(), 1)]);
        assert_eq!(parse_baseline(&render(&counts)).unwrap(), counts);
        assert!(parse_baseline("c.rs many").is_err());
    }

    #[test]
    fn comments_may_only_go() {
        let baseline = BTreeMap::from([("a.rs".to_owned(), 3), ("b.rs".to_owned(), 2)]);
        let counts = BTreeMap::from([("a.rs".to_owned(), 4), ("c.rs".to_owned(), 1)]);
        let drift = drift(&baseline, &counts);
        assert_eq!(
            drift.risen,
            [
                "a.rs: 4 comment lines, 3 allowed",
                "c.rs: 1 comment lines, 0 allowed"
            ]
        );
        assert_eq!(drift.fallen, ["b.rs: 0 comment lines, 2 allowed"]);
    }
}

//! `check-fast --slow`: the tests run as on a CI runner, on a share of this machine.
//!
//! CI's runners have 3 or 4 slow cores, a developer's Mac 10 or more fast ones, and most tests
//! that went red only on CI passed here first: an event that came after an answer (#487), a wait
//! that ran out, work that started a thread per core. `--slow` builds the tests as usual, then runs
//! them held to a few slow cores with `KCHESS_CORES=2`, the app's core answers and events late by
//! a seeded delay (`KCHESS_TEST_JITTER`, `kchess-ui-app`'s `jitter.rs`), and runs the tests the branch
//! changed `--repeat` times over (10 by default), since a race shows in one run of many.

use std::path::Path;
use std::process::Command;

use crate::util::{Result, available, say};

/// How `check-fast --slow` runs the tests.
#[derive(Debug, PartialEq, Eq)]
pub struct Slow {
    /// How many times the tests the branch changed run once the others passed.
    pub repeat: u32,
}

/// `check-fast`'s arguments: `--slow`, with `--repeat <n>`.
pub fn parse(args: &[String]) -> Result<Option<Slow>> {
    let mut slow = false;
    let mut repeat = 10;
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--slow" => slow = true,
            "--repeat" => {
                repeat = args
                    .next()
                    .and_then(|count| count.parse().ok())
                    .filter(|&count| count > 0)
                    .ok_or("--repeat takes how many times to run the changed tests (1 or more).")?;
            }
            other => return Err(format!("check-fast does not take `{other}`.")),
        }
    }
    match (slow, repeat) {
        (true, repeat) => Ok(Some(Slow { repeat })),
        (false, 10) => Ok(None),
        (false, _) => Err("--repeat goes with --slow.".to_string()),
    }
}

/// The cores a slow run tells KChess it has (`KCHESS_CORES`): a runner's 3 or 4, less one for the
/// tests beside it.
const CORES: &str = "2";

/// The longest delay, in milliseconds, of the app's core answers and events in a slow run
/// (`KCHESS_TEST_JITTER`): about a frame and a half, as long as a loaded runner kept one waiting.
const JITTER: &str = "20";

/// `cargo <args>` held to a runner's share of this machine: on macOS at the utility quality of
/// service (`taskpolicy -c`, inherited by every process it starts), on Linux on two cores
/// (`taskset`), which the tests also see as the machine's count. Windows has no such command:
/// there only the switches apply. Measured on a 10-core M-series Mac, 2026-12-02, eight processes
/// busy at once: 5.1 s as usual, 12.8 s at utility, about a runner's pace, and 37.5 s at
/// background, at which 71 of 80 runs of one engine test failed on waits a runner meets.
pub fn command(args: &[String]) -> Command {
    let mut command = match held() {
        Some(prefix) => {
            let mut command = Command::new(prefix[0]);
            command.args(&prefix[1..]).arg("cargo");
            command
        }
        None => Command::new("cargo"),
    };
    command
        .args(args)
        .env("KCHESS_CORES", CORES)
        // Tokio's runtimes (the core's among them) start a worker per core unless told.
        .env("TOKIO_WORKER_THREADS", CORES)
        .env("KCHESS_TEST_JITTER", JITTER);
    command
}

/// The command that holds a process to fewer, slower cores here, when there is one.
fn held() -> Option<&'static [&'static str]> {
    if cfg!(target_os = "macos") {
        Some(&["taskpolicy", "-c", "utility"])
    } else if cfg!(target_os = "linux") && available("taskset", &["--version"]) {
        Some(&["taskset", "-c", "0,1"])
    } else {
        None
    }
}

/// Says how the tests are held, once, before they run.
pub fn announce(slow: &Slow) {
    let how = match held() {
        Some(prefix) => format!("under `{}`", prefix.join(" ")),
        None => "with nothing to hold them to fewer cores here".to_string(),
    };
    say(&format!(
        "Slow run: tests {how}, KCHESS_CORES={CORES}, TOKIO_WORKER_THREADS={CORES}, \
         KCHESS_TEST_JITTER={JITTER}, the \
         changed tests {} times.",
        slow.repeat
    ));
}

/// The commands that run `tests` (names, as `fn` declares them) of `packages` `repeat` times:
/// nextest's stress run for the packages it runs, and the app's `cargo test` once per round.
pub fn repeat_commands(
    packages: &[String],
    tests: &[String],
    repeat: u32,
    nextest: bool,
) -> Vec<Vec<String>> {
    let mut commands = Vec::new();
    let others: Vec<&String> = packages
        .iter()
        .filter(|package| *package != crate::members::APP)
        .collect();
    let app = packages.is_empty()
        || packages
            .iter()
            .any(|package| package == crate::members::APP);
    let names = |command: &mut Vec<String>| command.extend(tests.iter().cloned());
    if packages.is_empty() || !others.is_empty() {
        let mut command: Vec<String> = vec!["nextest".into(), "run".into(), "--locked".into()];
        if nextest {
            command.extend([
                "--no-tests=pass".into(),
                "--stress-count".into(),
                repeat.to_string(),
            ]);
        } else {
            command[0] = "test".into();
            command.remove(1);
        }
        if packages.is_empty() {
            command.extend(["--workspace", "--exclude", crate::members::APP].map(String::from));
        }
        for package in &others {
            command.extend(["-p".to_string(), (*package).clone()]);
        }
        if nextest {
            command.extend(["-E".to_string(), filter(tests)]);
            commands.push(command);
        } else {
            command.push("--".into());
            names(&mut command);
            commands.extend((0..repeat).map(|_| command.clone()));
        }
    }
    if app {
        let mut command: Vec<String> = ["test", "--locked", "-p", crate::members::APP, "--"]
            .map(String::from)
            .to_vec();
        names(&mut command);
        commands.extend((0..repeat).map(|_| command.clone()));
    }
    commands
}

/// nextest's filter for tests named `tests` in any module.
fn filter(tests: &[String]) -> String {
    format!("test(/(^|::)({})$/)", tests.join("|"))
}

/// The tests whose lines changed since `base`, the working tree's changes and new files included:
/// for each changed line of a Rust file, the `fn` it is in, when a test attribute marks it.
pub fn changed_tests(repo: &Path, base: &str) -> Result<Vec<String>> {
    let git = |args: &[&str]| crate::util::git(repo, args, &[0]);
    let diff = git(&[
        "diff",
        "-U0",
        "--no-color",
        "--no-ext-diff",
        base,
        "--",
        "*.rs",
    ])?;
    let mut tests = Vec::new();
    for (file, lines) in changed_lines(&diff) {
        if let Ok(source) = std::fs::read_to_string(repo.join(&file)) {
            tests.extend(tests_at(&source, Some(&lines)));
        }
    }
    for file in git(&["ls-files", "--others", "--exclude-standard", "--", "*.rs"])?.lines() {
        if let Ok(source) = std::fs::read_to_string(repo.join(file)) {
            tests.extend(tests_at(&source, None));
        }
    }
    tests.sort();
    tests.dedup();
    Ok(tests)
}

/// Each file of a `git diff -U0` with the lines (from 1) it added or changed, and for a removal
/// the line before it, where git places it. A deleted file has no lines.
fn changed_lines(diff: &str) -> Vec<(String, Vec<usize>)> {
    let mut files: Vec<(String, Vec<usize>)> = Vec::new();
    let mut deleted = false;
    for line in diff.lines() {
        if let Some(file) = line.strip_prefix("+++ b/") {
            files.push((file.to_string(), Vec::new()));
            deleted = false;
        } else if line == "+++ /dev/null" {
            deleted = true;
        } else if let Some(hunk) = line.strip_prefix("@@ ")
            && !deleted
            && let Some(lines) = files.last_mut().map(|(_, lines)| lines)
            && let Some(new) = hunk.split(' ').nth(1).and_then(|new| new.strip_prefix('+'))
        {
            let mut parts = new.split(',');
            let start: usize = parts.next().and_then(|n| n.parse().ok()).unwrap_or(1);
            let count: usize = parts.next().and_then(|n| n.parse().ok()).unwrap_or(1);
            lines.extend(start.max(1)..start.max(1) + count.max(1));
        }
    }
    files
}

/// The tests in `source` that contain one of `lines`, or every test when `lines` is `None`. A
/// line of a test's attributes or doc comment counts as the test's.
fn tests_at(source: &str, lines: Option<&[usize]>) -> Vec<String> {
    let text: Vec<&str> = source.lines().collect();
    let mut tests = Vec::new();
    let mut add = |index: usize| {
        if let Some(name) = test_named_at(&text, index)
            && !tests.contains(&name)
        {
            tests.push(name);
        }
    };
    match lines {
        Some(lines) => {
            for &line in lines {
                let index = line.saturating_sub(1).min(text.len().saturating_sub(1));
                // Above a `fn`, the `fn` below; else the nearest `fn` at or above the line.
                let below = (index..text.len())
                    .take_while(|&index| fn_name(text[index]).is_some() || preamble(text[index]))
                    .find(|&index| fn_name(text[index]).is_some());
                if let Some(index) = below.or_else(|| {
                    (0..=index)
                        .rev()
                        .find(|&index| fn_name(text.get(index).copied().unwrap_or("")).is_some())
                }) {
                    add(index);
                }
            }
        }
        None => (0..text.len()).for_each(add),
    }
    tests
}

/// Whether `line` may stand between a `fn` and what comes before it: an attribute, a line of one
/// written over several, or a comment.
fn preamble(line: &str) -> bool {
    let line = line.trim();
    line.starts_with("#[")
        || line.starts_with("//")
        || line.ends_with(")]")
        || line.ends_with(',')
        || line.ends_with('(')
}

/// The name of the test declared at line `index` of `text`: a `fn` whose attributes above it name
/// a test (`#[test]`, `#[tokio::test(…)]`, `#[gpui::test]`).
fn test_named_at(text: &[&str], index: usize) -> Option<String> {
    let name = fn_name(text[index])?;
    let attributes = text[..index]
        .iter()
        .rev()
        .map(|line| line.trim())
        .take_while(|line| preamble(line));
    attributes
        .into_iter()
        .any(|line| {
            line.starts_with("#[")
                && line
                    .trim_start_matches("#[")
                    .split(['(', ']'])
                    .next()
                    .is_some_and(|path| path == "test" || path.ends_with("::test"))
        })
        .then_some(name)
}

/// The name a line declares with `fn`, if it does.
fn fn_name(line: &str) -> Option<String> {
    let mut rest = line.trim_start();
    if let Some(visible) = rest.strip_prefix("pub") {
        rest = match visible.strip_prefix('(') {
            Some(scope) => scope.split_once(')')?.1,
            None => visible,
        }
        .trim_start();
    }
    for qualifier in ["const ", "async ", "unsafe "] {
        rest = rest.strip_prefix(qualifier).unwrap_or(rest);
    }
    let name: String = rest
        .strip_prefix("fn ")?
        .chars()
        .take_while(|c| c.is_alphanumeric() || *c == '_')
        .collect();
    (!name.is_empty()).then_some(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn strings(items: &[&str]) -> Vec<String> {
        items.iter().map(|item| item.to_string()).collect()
    }

    #[test]
    fn repeat_goes_with_slow() {
        for (args, expected) in [
            (&[][..], Ok(None)),
            (&["--slow"][..], Ok(Some(Slow { repeat: 10 }))),
            (
                &["--slow", "--repeat", "3"][..],
                Ok(Some(Slow { repeat: 3 })),
            ),
            (&["--repeat", "3"][..], Err(())),
            (&["--slow", "--repeat", "0"][..], Err(())),
            (&["--slow", "--repeat"][..], Err(())),
            (&["--fast"][..], Err(())),
        ] {
            assert_eq!(parse(&strings(args)).map_err(|_| ()), expected, "{args:?}");
        }
    }

    // Indented as in a test module, as most tests are.
    const SOURCE: &str = "\
    fn helper() {
        one();
    }

    #[test]
    fn plain() {
        two();
    }

    #[tokio::test(flavor = \"multi_thread\")]
    // A comment between.
    async fn awaited() {
        three();
    }

    /// Documented.
    #[gpui::test]
    #[ignore = \"slow\"]
    pub(crate) fn drawn(cx: &mut TestAppContext) {
        four();
    }

    #[test_case(1)]
    fn not_libtest() {}

    #[test]
    #[expect(
        clippy::unwrap_used,
    )]
    pub(super) const fn scoped() {}
";

    #[test]
    fn a_changed_line_names_the_test_it_is_in() {
        for (lines, expected) in [
            (&[2][..], &[][..]),
            (&[7], &["plain"]),
            (&[6, 7, 13], &["plain", "awaited"]),
            (&[20], &["drawn"]),
            (&[24], &[]),
            // A test's doc comment or attribute is the test's, not the one above.
            (&[16], &["drawn"]),
            (&[5], &["plain"]),
            (&[28], &["scoped"]),
            (&[30], &["scoped"]),
        ] {
            assert_eq!(
                tests_at(SOURCE, Some(lines)),
                strings(expected),
                "{lines:?}"
            );
        }
        assert_eq!(
            tests_at(SOURCE, None),
            strings(&["plain", "awaited", "drawn", "scoped"])
        );
    }

    #[test]
    fn a_diff_names_the_lines_it_added_or_changed() {
        let diff = "\
diff --git a/x.rs b/x.rs
--- a/x.rs
+++ b/x.rs
@@ -3 +3 @@ fn a() {
@@ -10,0 +11,2 @@
@@ -20,3 +22,0 @@
diff --git a/y.rs b/y.rs
--- /dev/null
+++ b/y.rs
@@ -0,0 +1,2 @@
diff --git a/z.rs b/z.rs
--- a/z.rs
+++ /dev/null
@@ -1,9 +0,0 @@
";
        assert_eq!(
            changed_lines(diff),
            [
                ("x.rs".to_string(), vec![3, 11, 12, 22]),
                ("y.rs".to_string(), vec![1, 2])
            ]
        );
    }

    #[test]
    fn changed_tests_repeat_under_nextest_and_the_app_once_per_round() {
        let tests = strings(&["plain", "drawn"]);
        assert_eq!(
            repeat_commands(&strings(&["kchess-core", "kchess-gpui"]), &tests, 2, true),
            [
                strings(&[
                    "nextest",
                    "run",
                    "--locked",
                    "--no-tests=pass",
                    "--stress-count",
                    "2",
                    "-p",
                    "kchess-core",
                    "-E",
                    "test(/(^|::)(plain|drawn)$/)",
                ]),
                strings(&[
                    "test",
                    "--locked",
                    "-p",
                    "kchess-gpui",
                    "--",
                    "plain",
                    "drawn"
                ]),
                strings(&[
                    "test",
                    "--locked",
                    "-p",
                    "kchess-gpui",
                    "--",
                    "plain",
                    "drawn"
                ]),
            ]
        );
        assert_eq!(
            repeat_commands(&strings(&["kchess-core"]), &tests, 2, false),
            [
                strings(&[
                    "test",
                    "--locked",
                    "-p",
                    "kchess-core",
                    "--",
                    "plain",
                    "drawn"
                ]),
                strings(&[
                    "test",
                    "--locked",
                    "-p",
                    "kchess-core",
                    "--",
                    "plain",
                    "drawn"
                ]),
            ]
        );
    }
}

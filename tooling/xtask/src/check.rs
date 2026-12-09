//! `check`, `check-fast` and the pre-push hook.

use std::io::Read;
use std::path::Path;
use std::process::Command;

use crate::members::{self, APP};
use crate::util::{Result, available, output, root, run, run_with, say};

/// Coverage floors for the workspace without the GPUI app and this tooling, as whole percentages
/// rounded down from the measured totals of `cargo llvm-cov` (CI's Linux `check`, the same in its
/// last twelve green runs on 2026-11-20: lines 95.52%, regions 93.95%, functions 94.71%; the floors
/// had stayed at 2026-10-29's 88/86/86, seven points of coverage that could go unseen). The run
/// fails below a floor. Ratchet them up when the measured totals rise; do not lower them without a
/// measurement that explains the drop.
///
/// The GPUI app's views are checked by running the app (its end-to-end suite), and its unit
/// tests still run here, outside the coverage totals.
const FLOORS: [(&str, f64); 3] = [("lines", 95.0), ("regions", 93.0), ("functions", 94.0)];

/// Coverage floors for the app's UI crates (`members::ui`) under their own tests, which CI's
/// `gpui` job measures on Linux (`ui-tests`): whole percentages rounded down from the totals of
/// `cargo llvm-cov` over their own tests (2026-12-06 evening, Linux: lines 82.28%, regions
/// 82.03%, functions 80.88% on main, once the pages of database, studies, history, watch, the
/// explorer, home, analysis and practice drew themselves in their own tests; that morning 58.92%,
/// 60.82% and 59.49% on main, the same within 0.3 in its three green runs that morning and in a
/// local run; 2026-12-05's floors were 50/54/52, and the first measurement that day 42.71%,
/// 47.07% and 45.48%, before the pages of practice, analysis and Over the board, then the lowest
/// at 19–24% of lines, had their handlers tested). Their views are checked by the app's
/// end-to-end suite, which this leaves out; these hold their own tests, of the logic beside the
/// views, from rotting. Ratchet them as `FLOORS`.
const UI_FLOORS: [(&str, f64); 3] = [("lines", 82.0), ("regions", 82.0), ("functions", 80.0)];

/// Each UI crate's own floor of lines covered, so one crate's lost tests cannot hide behind the
/// others' in the total: a point under what it measured, rounded down, on main on the evening of
/// 2026-12-06 (the same run as `UI_FLOORS`), which leaves room for a run's noise and none for a page's tests to go. Every UI
/// crate has one (`every_ui_crate_has_a_floor_of_its_own`). Ratchet each as its tests grow.
const UI_CRATE_FLOORS: [(&str, f64); 28] = [
    ("kchess-page-analysis", 84.0),
    ("kchess-page-books", 90.0),
    ("kchess-page-computer", 75.0),
    ("kchess-page-database", 93.0),
    ("kchess-page-editor", 84.0),
    ("kchess-page-friends", 90.0),
    ("kchess-page-history", 93.0),
    ("kchess-page-home", 97.0),
    // Insights' tests left `lib.rs` for `src/tests.rs` (2026-12-07), which `cargo llvm-cov` does
    // not count: the same 198 of its lines are missed before and after, of 954 rather than 1,301
    // (84.78% → 79.25%, Linux). The floor counts its own code alone now.
    ("kchess-page-insights", 78.0),
    ("kchess-page-local", 46.0),
    ("kchess-page-online", 80.0),
    ("kchess-page-openings", 88.0),
    ("kchess-page-players", 87.0),
    ("kchess-page-practice", 79.0),
    // Puzzles' tests moved into its crate (#892): 91.36% of its lines on main at 9f9f296
    // (2026-12-07, Linux), from 56%.
    ("kchess-page-puzzles", 90.0),
    ("kchess-page-settings", 56.0),
    ("kchess-page-studies", 96.0),
    ("kchess-page-teams", 88.0),
    ("kchess-page-tournaments", 74.0),
    ("kchess-page-watch", 94.0),
    ("kchess-ui", 91.0),
    ("kchess-ui-app", 86.0),
    ("kchess-ui-audio", 64.0),
    ("kchess-ui-board", 84.0),
    ("kchess-ui-data", 77.0),
    ("kchess-ui-explorer", 95.0),
    ("kchess-ui-nav", 75.0),
    ("kchess-ui-reader", 75.0),
];

fn step(name: &str, work: impl FnOnce() -> Result) -> Result {
    say(&format!("Checking {name}…"));
    work().map_err(|cause| format!("{name}: {cause}"))
}

fn format() -> Result {
    run("cargo", &["fmt", "--all", "--check"])
}

/// Every target, with the app's frame benchmarks (`bench`) too: nothing else builds them, and
/// they once stopped compiling unnoticed when the pages they drive changed. Then the app as it
/// ships, without `embedded-core` or the tests' features. The first run unifies `bench`, which
/// turns `embedded-core` on, and the tests' `test-support` into every UI crate, so the app as it
/// ships was otherwise built only by packaging and never linted: `kchess-ui-app`'s shipped code once
/// failed clippy unseen on `main`. After the first run it takes 5 s with the UI crates to check,
/// 2–3 s after a one-file edit in `kchess-ui-app` (this Mac, 2026-12-03).
fn clippy_workspace() -> Result {
    run(
        "cargo",
        &[
            "clippy",
            "--workspace",
            "--all-targets",
            "--features",
            "kchess-gpui/bench",
            "--locked",
            "--",
            "-D",
            "warnings",
        ],
    )?;
    run(
        "cargo",
        &[
            "clippy", "-p", APP, "--bin", "KChess", "--locked", "--", "-D", "warnings",
        ],
    )
}

/// The format and the clippy runs. `unwrap` and `expect` outside tests are denied by each library's
/// and shipped program's own root (`every_crate_root_denies_unwrap_outside_tests`), not by clippy
/// runs of their own: from 2026-11-13 to 11-20 two such runs here (`--lib`, then the shipped
/// programs' `--bins`) found what `check-fast` never ran, and two pull requests went red in CI on
/// an `expect()`; with their own flags they also made each run re-check every member.
fn lints() -> Result {
    format()?;
    clippy_workspace()
}

/// The attribute every library's root and every shipped program's holds, the app's too. What
/// other crates' tests build (`test-support`) allows `unwrap` item by item: a crate-wide exception
/// would be off in every workspace run, which builds the tests' features too.
#[cfg(test)]
const DENY_UNWRAP: &str = "#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::expect_used))]";

/// The crate roots that must deny `unwrap` and `expect` outside tests, from `cargo metadata`:
/// every member's library but those only tests link (`members::Role::TestSupport`, whose helpers
/// fail the test with `expect`), and the programs of every shipped crate (`shipped`), the app's
/// too. From
/// the workspace root as the metadata names it: `root()` is canonical, which on Windows is a
/// `\\?\` path that Cargo's `D:\` paths do not start with.
#[cfg(test)]
fn unwrap_free_roots(metadata: &serde_json::Value) -> Vec<String> {
    let repo = Path::new(metadata["workspace_root"].as_str().unwrap_or_default());
    let shipped: Vec<&str> = members::shipped().collect();
    let mut roots = Vec::new();
    for package in metadata["packages"].as_array().into_iter().flatten() {
        let name = package["name"].as_str().unwrap_or_default();
        if members::role(name) == members::Role::TestSupport {
            continue;
        }
        for target in package["targets"].as_array().into_iter().flatten() {
            let kind = target["kind"][0].as_str().unwrap_or_default();
            if kind == "lib" || (kind == "bin" && shipped.contains(&name)) {
                let path = Path::new(target["src_path"].as_str().unwrap_or_default());
                let relative = path.strip_prefix(repo).unwrap_or(path);
                roots.push(relative.to_string_lossy().replace('\\', "/"));
            }
        }
    }
    roots
}

/// The attribute every crate's root but the hack's holds (`long_function_roots`): a
/// function over `too-many-lines-threshold` (`clippy.toml`) lines of code fails the clippy runs,
/// outside tests.
#[cfg(test)]
const WARN_LONG: &str = "#![cfg_attr(not(test), warn(clippy::too_many_lines))]";

/// The roots held to `WARN_LONG`: each member's library and each program of the app, the shipped
/// programs and xtask, the headless core's and the app's UI crates, pages and libraries alike, and
/// the stand-in Lichess. Only the hack, which holds no code, leaves the lint off.
#[cfg(test)]
fn long_function_roots(metadata: &serde_json::Value) -> Vec<String> {
    let repo = Path::new(metadata["workspace_root"].as_str().unwrap_or_default());
    let mut roots = Vec::new();
    for package in metadata["packages"].as_array().into_iter().flatten() {
        let name = package["name"].as_str().unwrap_or_default();
        let role = members::role(name);
        if role == members::Role::Hack {
            continue;
        }
        let program =
            matches!(role, members::Role::Program | members::Role::App) || name == "xtask";
        for target in package["targets"].as_array().into_iter().flatten() {
            let kind = target["kind"][0].as_str().unwrap_or_default();
            if kind == "lib" || (kind == "bin" && program) {
                let path = Path::new(target["src_path"].as_str().unwrap_or_default());
                let relative = path.strip_prefix(repo).unwrap_or(path);
                roots.push(relative.to_string_lossy().replace('\\', "/"));
            }
        }
    }
    roots
}

/// Whether cargo-nextest is installed (CI installs it). It runs every test in its own process and
/// every test binary at once, where `cargo test` runs one binary at a time (2026-11-06: the core's
/// tests in 7 s against 19 s); `.config/nextest.toml` holds its profiles.
fn nextest() -> bool {
    available("cargo", &["nextest", "--version"])
}

/// The commands that run the tests of these packages, or of the whole workspace when there are
/// none: the app's under `cargo test`, the others under nextest when it is installed. The app's
/// tests are one binary, so nextest gains no parallelism there, and each test in its own process
/// starts GPUI afresh (2026-11-06, 546 tests: 60 s under `cargo test`, 74 s under nextest).
fn test_commands(packages: &[String], nextest: bool) -> Vec<Vec<String>> {
    let app = packages.is_empty() || packages.iter().any(|package| package == APP);
    let others: Vec<&String> = packages.iter().filter(|package| *package != APP).collect();
    let mut commands = Vec::new();
    if packages.is_empty() || !others.is_empty() {
        let mut command: Vec<String> = if nextest {
            ["nextest", "run", "--locked", "--no-tests=warn"]
                .map(String::from)
                .to_vec()
        } else {
            ["test", "--locked"].map(String::from).to_vec()
        };
        if packages.is_empty() {
            command.extend(["--workspace", "--exclude", APP].map(String::from));
        }
        for package in others {
            command.extend(["-p".to_string(), package.clone()]);
        }
        commands.push(command);
    }
    if app {
        commands.push(["test", "--locked", "-p", APP].map(String::from).to_vec());
    }
    commands
}

fn run_tests(packages: &[String]) -> Result {
    let nextest = nextest();
    if !nextest {
        say(
            "cargo-nextest is not installed (`cargo install cargo-nextest`): running `cargo test`.",
        );
    }
    for args in test_commands(packages, nextest) {
        run_with(Command::new("cargo").args(&args))?;
    }
    Ok(())
}

/// `run_tests` as on a CI runner (`slow.rs`): built at full speed, run held to a runner's share
/// of this machine, then the tests the branch changed `slow.repeat` times over.
fn run_tests_slowly(packages: &[String], slow: &crate::slow::Slow, base: &str) -> Result {
    let nextest = nextest();
    let commands = test_commands(packages, nextest);
    for args in &commands {
        let mut build = args.clone();
        build.push("--no-run".to_string());
        run_with(Command::new("cargo").args(&build))?;
    }
    crate::slow::announce(slow);
    for args in &commands {
        run_with(&mut crate::slow::command(args))?;
    }
    let tests = crate::slow::changed_tests(&root(), base)?;
    if tests.is_empty() {
        say("No test changed since main: nothing to repeat.");
        return Ok(());
    }
    say(&format!(
        "Repeating {} changed test(s) {} times: {}",
        tests.len(),
        slow.repeat,
        tests.join(", ")
    ));
    for args in crate::slow::repeat_commands(packages, &tests, slow.repeat, nextest) {
        run_with(&mut crate::slow::command(&args))?;
    }
    Ok(())
}

/// The members outside the coverage gate whose tests `check` runs: without the app's and its UI
/// crates' (`app` false) when CI's `gpui` job runs them (`ui_tests`), always this tooling's and
/// the tests' helpers'. They build GPUI without
/// coverage's instruments, which that job builds anyway: here it cost 2 min 45 s with a warm cache
/// and 7 min 38 s without (2026-11-19).
fn uncovered(app: bool) -> Vec<String> {
    members::uncovered()
        .filter(|package| {
            app || matches!(
                members::role(package),
                members::Role::Tooling | members::Role::TestSupport
            )
        })
        .map(|package| package.to_string())
        .collect()
}

/// `ui-tests`: the tests of the app's UI crates, which `check --without-app-tests` leaves to CI's
/// `gpui` job on Linux (`uncovered`): under their own coverage gate (`UI`) when cargo-llvm-cov is
/// installed, else plainly.
///
/// What the gate costs: a second, instrumented build of GPUI and the UI crates beside the app's
/// (`uncovered`: 2 min 45 s warm on CI), and slower tests. Here (4 cores shared with another
/// build, 2026-12-05) the tests took 47 s built plainly and 4 min 48 s instrumented, both warm,
/// most of it the picture reader's corpus test (`kchess-ui-reader`), 18 s plainly and 164 s
/// instrumented; nextest runs it beside the others. CI's Linux `gpui` job took 268–360 s before
/// (`ui-tests` 53–80 s of it, eight green runs of main that day), well under the Windows
/// `headless` job's 791–893 s that the run waits on.
pub fn ui_tests(_: &[String]) -> Result {
    if available("cargo", &["llvm-cov", "--version"]) {
        coverage(&UI)
    } else {
        say(
            "cargo-llvm-cov is not installed: running the UI crates' tests without their coverage gate (CI runs it).",
        );
        let packages: Vec<String> = members::ui().map(str::to_string).collect();
        run_tests(&packages)
    }
}

/// The workspace's tests: under the coverage gate when cargo-llvm-cov is installed (CI installs
/// it), else plainly. No doctests: the workspace has none (`boundaries` refuses a doc-comment
/// code block), and `cargo test --doc` compiled every library again to run nothing. Without the
/// app's (`app` false) when another job runs them.
fn tests(app: bool) -> Result {
    if available("cargo", &["llvm-cov", "--version"]) {
        coverage(&WORKSPACE)?;
        run_tests(&uncovered(app))?;
    } else {
        say(
            "cargo-llvm-cov is not installed: running the tests without the coverage gate (CI runs it).",
        );
        if app {
            run_tests(&[])?;
        } else {
            let others: Vec<String> = workspace_packages()?
                .members
                .into_iter()
                .filter(|name| name != APP)
                .collect();
            run_tests(&others)?;
        }
    }
    Ok(())
}

/// What `cargo llvm-cov` measures with, for the toolchain `rust-toolchain.toml` pins: left out
/// of its components so that only the jobs that measure download it.
const COVERAGE_TOOLS: [&str; 3] = ["component", "add", "llvm-tools-preview"];

/// A coverage gate: the packages `cargo llvm-cov` measures, the floors their totals must meet and
/// the report it writes (under `test-results/rust-coverage`).
struct Gate {
    /// What its message calls the measured code.
    name: &'static str,
    /// `cargo llvm-cov`'s package arguments.
    packages: fn() -> Vec<&'static str>,
    floors: [(&'static str, f64); 3],
    /// Each crate's own floor of lines covered, by package name.
    crate_floors: &'static [(&'static str, f64)],
    report: &'static str,
}

/// The workspace without the app, its UI crates and this tooling (`members::uncovered`), which
/// `check` measures.
const WORKSPACE: Gate = Gate {
    name: "Rust",
    packages: covered_packages,
    floors: FLOORS,
    crate_floors: &[],
    report: "summary.json",
};

/// The app's UI crates (`members::ui`), which `ui-tests` measures: their own tests, not the app's
/// end-to-end suite.
const UI: Gate = Gate {
    name: "UI crates'",
    packages: ui_packages,
    floors: UI_FLOORS,
    crate_floors: &UI_CRATE_FLOORS,
    report: "ui-summary.json",
};

fn covered_packages() -> Vec<&'static str> {
    let mut args = vec!["--workspace"];
    for package in members::uncovered() {
        args.extend(["--exclude", package]);
    }
    args
}

fn ui_packages() -> Vec<&'static str> {
    members::ui().flat_map(|package| ["-p", package]).collect()
}

/// What `coverage` runs, in order. cargo-llvm-cov asks before installing the pinned toolchain's
/// llvm-tools, which a command run here cannot answer (`util::run`): they are installed first, a
/// no-op when they are there.
fn coverage_commands<'a>(
    nextest: bool,
    packages: &[&'a str],
    report: &'a str,
) -> [(&'static str, Vec<&'a str>); 2] {
    [
        ("rustup", COVERAGE_TOOLS.to_vec()),
        ("cargo", coverage_args(nextest, packages, report)),
    ]
}

/// `cargo llvm-cov`'s arguments for these packages: through nextest when it is installed.
fn coverage_args<'a>(nextest: bool, packages: &[&'a str], report: &'a str) -> Vec<&'a str> {
    let mut args = vec!["llvm-cov"];
    if nextest {
        args.push("nextest");
    }
    args.extend_from_slice(packages);
    args.extend([
        "--locked",
        // A test process killed while writing its profile leaves a corrupt one, and llvm-profdata
        // then refuses to merge any: CI's check failed twice with every test passed ("file header
        // is corrupt … no profile can be merged"). The rest still measure the code; only when
        // none can be merged is the run refused.
        "--failure-mode",
        "all",
        "--summary-only",
        "--json",
        "--output-path",
        report,
    ]);
    args
}

/// Runs `gate`'s tests under `cargo llvm-cov` and fails when a total is below its floor.
fn coverage(gate: &Gate) -> Result {
    let report = root().join("test-results/rust-coverage").join(gate.report);
    std::fs::create_dir_all(report.parent().unwrap_or(&root()))
        .map_err(|cause| cause.to_string())?;
    let path = report.to_string_lossy().to_string();
    let packages = (gate.packages)();
    for (program, args) in coverage_commands(nextest(), &packages, &path) {
        run(program, &args)?;
    }
    let text = std::fs::read_to_string(&report).map_err(|cause| cause.to_string())?;
    let summary: serde_json::Value =
        serde_json::from_str(&text).map_err(|cause| cause.to_string())?;
    let (measured, mut below) = against_floors(&summary["data"][0]["totals"], &gate.floors)?;
    say(&format!("{} coverage: {}.", gate.name, measured.join(", ")));
    let (crates, crates_below) =
        crates_against_floors(&summary["data"][0]["files"], gate.crate_floors)?;
    if !crates.is_empty() {
        say(&format!("Each crate's lines: {}.", crates.join(", ")));
    }
    below.extend(crates_below);
    if below.is_empty() {
        Ok(())
    } else {
        Err(below.join("; "))
    }
}

/// The totals of a coverage report, each metric as measured, and those below their floors.
fn against_floors(
    totals: &serde_json::Value,
    floors: &[(&str, f64)],
) -> Result<(Vec<String>, Vec<String>)> {
    let mut below = Vec::new();
    let mut measured = Vec::new();
    for (metric, floor) in floors {
        let percent = totals[metric]["percent"]
            .as_f64()
            .ok_or_else(|| format!("The coverage report has no {metric}."))?;
        measured.push(format!("{metric} {percent:.2}%"));
        if percent < *floor {
            below.push(format!(
                "{metric} coverage {percent:.2}% is below the {floor}% floor"
            ));
        }
    }
    Ok((measured, below))
}

/// The lines covered of each crate in `floors`, summed over its files under `crates/<name>/` in
/// the report, as `name 12.34%`, and those below their floors; a crate with a floor and no files
/// in the report is refused. CI's log lists them all, so a floor is ratcheted from CI's own run.
fn crates_against_floors(
    files: &serde_json::Value,
    floors: &[(&str, f64)],
) -> Result<(Vec<String>, Vec<String>)> {
    let mut lines = std::collections::BTreeMap::<&str, (u64, u64)>::new();
    for file in files.as_array().map(Vec::as_slice).unwrap_or_default() {
        let name = file["filename"]
            .as_str()
            .unwrap_or_default()
            .replace('\\', "/");
        let Some((package, _)) = floors
            .iter()
            .find(|(package, _)| name.contains(&format!("/crates/{package}/")))
        else {
            continue;
        };
        let summary = &file["summary"]["lines"];
        let entry = lines.entry(package).or_default();
        entry.0 += summary["covered"].as_u64().unwrap_or_default();
        entry.1 += summary["count"].as_u64().unwrap_or_default();
    }
    let mut measured = Vec::new();
    let mut below = Vec::new();
    for (package, floor) in floors {
        let (covered, count) = lines
            .get(package)
            .copied()
            .filter(|(_, count)| *count > 0)
            .ok_or_else(|| format!("The coverage report has no lines of {package}."))?;
        let percent = 100.0 * covered as f64 / count as f64;
        measured.push(format!("{package} {percent:.2}%"));
        if percent < *floor {
            below.push(format!(
                "{package}'s line coverage {percent:.2}% is below its {floor}% floor"
            ));
        }
    }
    Ok((measured, below))
}

/// `check [--without-app-tests]`: everything a push to main must pass. CI's check job leaves the
/// app's and its UI crates' tests to its `gpui` job, which runs them on Linux beside it.
pub fn check(args: &[String]) -> Result {
    let app = with_app_tests(args);
    crate::sweep::build_folder(false)?;
    gpui_libraries()?;
    step("format and lints", lints)?;
    step("notices", crate::licenses::check_notices)?;
    step("workspace hack", crate::hack::check)?;
    step("fuzz targets", fuzz_targets)?;
    step("icons", crate::icons::check)?;
    step("release metadata", crate::release::verify)?;
    step("tests", || tests(app))?;
    say("`check` passed.");
    Ok(())
}

/// Whether `check` runs the app's and its UI crates' tests: unless `--without-app-tests` says
/// another job does.
fn with_app_tests(args: &[String]) -> bool {
    !args.iter().any(|arg| arg == "--without-app-tests")
}

/// The fuzz targets (`fuzz/`), their own workspace, which nothing else builds: they call the
/// rules and the readers, and a change to the rules once left every target but one failing to compile until the
/// weekly Fuzz run. Stable Cargo checks them; only `cargo fuzz run` needs `fuzz/`'s nightly. In
/// `target/fuzz`, so CI's build cache keeps their dependencies.
fn fuzz_targets() -> Result {
    let target = root().join("target/fuzz");
    run(
        "cargo",
        &[
            "check",
            "--manifest-path",
            "fuzz/Cargo.toml",
            "--bins",
            "--locked",
            "--target-dir",
            &target.to_string_lossy(),
        ],
    )
    .map_err(|cause| {
        format!("{cause}\nWhen fuzz/Cargo.lock is out of date, `cargo xtask hack` writes it.")
    })
}

/// The members the fuzz targets build on: the rules, and the readers of what the sites send.
const FUZZED: [&str; 2] = ["kchess-domain", "kchess-readers"];

/// The package a changed file belongs to, by its nearest Cargo.toml: a workspace member, a
/// vendored crate (`vendor/`) or an excluded one (`fuzz/`).
fn package_of(file: &str) -> Option<String> {
    let mut dir = std::path::Path::new(file).parent();
    while let Some(current) = dir {
        let manifest = root().join(current).join("Cargo.toml");
        if let Ok(text) = std::fs::read_to_string(&manifest)
            && let Some(name) = text
                .lines()
                .skip_while(|line| line.trim() != "[package]")
                .find_map(|line| line.trim().strip_prefix("name = "))
        {
            return Some(name.trim_matches('"').to_string());
        }
        dir = current.parent();
    }
    None
}

/// What a change to a file asks `check-fast` to run.
#[derive(Debug, PartialEq)]
enum Scope {
    /// Nothing `check-fast` runs reads it: documents, the site, cargo-deny's and the hooks'
    /// settings.
    Nothing,
    /// Only the format and lints read it.
    Lints,
    /// Every package's build or tests read it.
    Everything,
    /// The tests of these packages and of every workspace member that depends on one of them.
    Packages(Vec<String>),
}

/// Files outside any package that every build or test run reads: the workspace's manifest and
/// lock, the toolchain, nextest's profiles, and Cargo's runner on macOS (`.cargo/config.toml`
/// starts every test binary through it). Anything else under `.cargo/` is Cargo's configuration
/// too, which can change every build's flags.
const EVERYTHING: [&str; 5] = [
    "Cargo.toml",
    "Cargo.lock",
    "rust-toolchain.toml",
    ".config/nextest.toml",
    "tooling/macos-dev-runner.sh",
];

/// rustfmt's and clippy's settings: the format and lints read them, no test does.
const LINT_SETTINGS: [&str; 4] = [
    "rustfmt.toml",
    ".rustfmt.toml",
    "clippy.toml",
    ".clippy.toml",
];

/// The directories whose Rust sources xtask's tests read, wherever their package
/// (`boundaries.rs`: the frontends' boundaries, and no doctest anywhere).
const READ_BY_XTASK: [&str; 3] = ["apps/", "crates/", "tooling/"];

/// What a change to `file` asks `check-fast` to run, `package` being the package it belongs to
/// (`package_of`). Anything inside a package counts, as `include_str!`, `build.rs` or a test may
/// read it (a release key once skipped every test this way).
fn scope_of(file: &str, package: Option<String>) -> Scope {
    if EVERYTHING.contains(&file) || file.starts_with(".cargo/") {
        return Scope::Everything;
    }
    if LINT_SETTINGS.contains(&file) {
        return Scope::Lints;
    }
    let mut packages: Vec<String> = package.into_iter().collect();
    // xtask's tests check the workflows' and actions' scripts (`every_workflow_step_parses_in_bash`)
    // and read every Rust source of the repository's own packages.
    if is_workflow(file)
        || (file.ends_with(".rs") && READ_BY_XTASK.iter().any(|dir| file.starts_with(dir)))
    {
        packages.push("xtask".into());
    }
    if packages.is_empty() {
        Scope::Nothing
    } else {
        Scope::Packages(packages)
    }
}

/// What `check-fast` runs for these changes.
#[derive(Debug, PartialEq)]
enum Selection {
    /// Nothing: no change reaches the workspace's build.
    Nothing,
    /// The format and lints.
    Lints,
    /// The format, lints and the tests of these workspace members.
    Packages(Vec<String>),
    /// The format, lints and every test.
    Everything,
}

/// The selection for these scopes, from the workspace's packages: a change to a vendored crate
/// tests the members that depend on it, and one to a crate outside the workspace (`fuzz/`) tests
/// nothing.
fn select(scopes: &[Scope], packages: &Packages) -> Selection {
    if scopes.contains(&Scope::Everything) {
        return Selection::Everything;
    }
    let changed: Vec<String> = scopes
        .iter()
        .filter_map(|scope| match scope {
            Scope::Packages(names) => Some(names.clone()),
            _ => None,
        })
        .flatten()
        .collect();
    let members: Vec<String> = with_dependents(&changed, &packages.uses)
        .into_iter()
        .filter(|name| packages.members.contains(name))
        .collect();
    if !members.is_empty() {
        Selection::Packages(members)
    } else if scopes.contains(&Scope::Lints) {
        Selection::Lints
    } else {
        Selection::Nothing
    }
}

impl Selection {
    /// Whether it runs the tests of `package`.
    fn tests(&self, package: &str) -> bool {
        match self {
            Selection::Everything => true,
            Selection::Packages(packages) => packages.iter().any(|name| name == package),
            Selection::Nothing | Selection::Lints => false,
        }
    }
}

type Check = fn() -> Result;

/// The steps beside the format, lints and tests that `check-fast` runs for these changes: each
/// when a file it reads changed (the notices, the workspace hack), and the fuzz targets when
/// they or the rules they call did.
fn steps_for(files: &[String], selection: &Selection) -> Vec<(&'static str, Check)> {
    let any = |reads: fn(&str) -> bool| files.iter().any(|file| reads(file));
    let mut steps: Vec<(&'static str, Check)> = Vec::new();
    if any(crate::licenses::reads) {
        steps.push(("notices", crate::licenses::check_notices));
    }
    if any(crate::hack::reads) {
        steps.push(("workspace hack", crate::hack::check));
    }
    if any(crate::gpui_lints::reads) {
        steps.push(("GPUI lints", || crate::gpui_lints::check(&root())));
    }
    if any(|file| file.starts_with("fuzz/")) || FUZZED.iter().any(|fuzzed| selection.tests(fuzzed))
    {
        steps.push(("fuzz targets", fuzz_targets));
    }
    steps
}

/// The files changed since `base`: committed, and with `uncommitted` also those in the working
/// tree, untracked ones included.
fn changed_files(repo: &Path, base: &str, uncommitted: bool) -> Result<Vec<String>> {
    let range = if uncommitted {
        base.to_string()
    } else {
        format!("{base}..HEAD")
    };
    let git = |args: &[&str]| crate::util::git(repo, args, &[0]);
    let mut files: Vec<String> = git(&["diff", "--name-only", &range])?
        .lines()
        .map(str::to_string)
        .collect();
    if uncommitted {
        files.extend(
            git(&["ls-files", "--others", "--exclude-standard"])?
                .lines()
                .map(str::to_string),
        );
    }
    Ok(files)
}

/// The Linux libraries GPUI builds against, by `pkg-config` name, with the Debian package that
/// holds each: `.github/actions/install-gpui-libs` installs the same (`the_install_action_has_them`).
const GPUI_LIBRARIES: [(&str, &str); 8] = [
    ("alsa", "libasound2-dev"),
    ("fontconfig", "libfontconfig-dev"),
    ("wayland-client", "libwayland-dev"),
    ("x11-xcb", "libx11-xcb-dev"),
    ("xcb", "libxcb1-dev"),
    ("xkbcommon", "libxkbcommon-dev"),
    ("xkbcommon-x11", "libxkbcommon-x11-dev"),
    ("vulkan", "libvulkan-dev"),
];

/// The packages to install for the libraries `found` says are missing, or none.
fn missing_gpui_libraries(found: impl Fn(&str) -> bool) -> Vec<&'static str> {
    GPUI_LIBRARIES
        .iter()
        .filter(|(library, _)| !found(library))
        .map(|(_, package)| *package)
        .collect()
}

/// On Linux, refuses at once when GPUI's system libraries are missing: the build otherwise fails
/// minutes in, in a dependency's build script (`alsa-sys`), with nothing saying what to install.
/// Agents in a fresh Linux container ran into it again and again (2026-12-04).
fn gpui_libraries() -> Result {
    if !cfg!(target_os = "linux") {
        return Ok(());
    }
    let missing = missing_gpui_libraries(|library| {
        Command::new("pkg-config")
            .args(["--exists", library])
            .status()
            .is_ok_and(|status| status.success())
    });
    if missing.is_empty() {
        return Ok(());
    }
    Err(format!(
        "the app (GPUI) cannot build here: its system libraries are missing. Install them with\n  \
         sudo apt-get install -y pkg-config {}",
        missing.join(" ")
    ))
}

/// `check-fast`: format, lints, the steps that read a changed file, and the tests of the packages
/// changed since main (committed or not). Never a substitute for `check` before a push to main.
///
/// With `--slow` (`slow.rs`) the tests run as on a CI runner, and the changed ones `--repeat`
/// times over.
pub fn fast(args: &[String]) -> Result {
    let slow = crate::slow::parse(args)?;
    crate::sweep::build_folder(false)?;
    let base = crate::util::merge_base(&root())?;
    let files = changed_files(&root(), &base, true)?;
    let scopes: Vec<Scope> = files
        .iter()
        .map(|file| scope_of(file, package_of(file)))
        .collect();
    let selection = select(&scopes, &workspace_packages()?);
    for (name, check) in steps_for(&files, &selection) {
        step(name, check)?;
    }
    if selection == Selection::Nothing {
        say("No change since main reaches the workspace's build.");
        return Ok(());
    }
    gpui_libraries()?;
    step("format", format)?;
    step("lints", clippy_workspace)?;
    let packages = match selection {
        Selection::Everything => Vec::new(),
        Selection::Packages(packages) => packages,
        Selection::Nothing | Selection::Lints => return Ok(()),
    };
    let name = if packages.is_empty() {
        "tests".to_string()
    } else {
        format!("tests of {}", packages.join(", "))
    };
    match slow {
        Some(slow) => step(&format!("{name}, slowly"), || {
            run_tests_slowly(&packages, &slow, &base)
        }),
        None => step(&name, || run_tests(&packages)),
    }
}

/// The workspace's members, and every package of its build (members, vendored crates and
/// dependencies) with the packages it uses (normal, dev or build, on any platform).
#[derive(Debug, Default)]
struct Packages {
    members: Vec<String>,
    uses: Vec<(String, Vec<String>)>,
}

pub fn members() -> Result<Vec<String>> {
    let text = output(
        "cargo",
        &["metadata", "--no-deps", "--format-version", "1", "--locked"],
    )?;
    let metadata: serde_json::Value =
        serde_json::from_str(&text).map_err(|cause| cause.to_string())?;
    Ok(packages_in(&metadata).members)
}

/// The workspace's packages, from `cargo metadata` with its resolved dependencies (half a second).
fn workspace_packages() -> Result<Packages> {
    let text = output("cargo", &["metadata", "--format-version", "1", "--locked"])?;
    let metadata: serde_json::Value =
        serde_json::from_str(&text).map_err(|cause| cause.to_string())?;
    Ok(packages_in(&metadata))
}

fn packages_in(metadata: &serde_json::Value) -> Packages {
    let names: std::collections::HashMap<&str, &str> = metadata["packages"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|package| Some((package["id"].as_str()?, package["name"].as_str()?)))
        .collect();
    let name = |id: &serde_json::Value| id.as_str().and_then(|id| names.get(id)).copied();
    let members = metadata["workspace_members"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(name)
        .map(str::to_string)
        .collect();
    let uses = metadata["resolve"]["nodes"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|node| {
            let uses = node["deps"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|dependency| name(&dependency["pkg"]))
                .map(str::to_string)
                .collect();
            Some((name(&node["id"])?.to_string(), uses))
        })
        .collect();
    Packages { members, uses }
}

/// The changed packages and every package that depends on one of them, directly or not: a change
/// to the core runs the app's tests as well as its own.
fn with_dependents(changed: &[String], dependencies: &[(String, Vec<String>)]) -> Vec<String> {
    let mut packages = changed.to_vec();
    loop {
        let before = packages.len();
        for (name, uses) in dependencies {
            if !packages.contains(name) && uses.iter().any(|used| packages.contains(used)) {
                packages.push(name.clone());
            }
        }
        if packages.len() == before {
            break;
        }
    }
    packages.sort();
    packages.dedup();
    packages
}

/// The local commits a push sends to main, from the hook's standard input.
pub fn main_pushes(input: &str) -> Vec<(String, String)> {
    input
        .lines()
        .filter_map(|line| {
            let fields: Vec<&str> = line.split_whitespace().collect();
            let [local_ref, local_sha, remote_ref, ..] = fields.as_slice() else {
                return None;
            };
            (*remote_ref == "refs/heads/main" && !local_sha.bytes().all(|b| b == b'0'))
                .then(|| ((*local_ref).to_string(), (*local_sha).to_string()))
        })
        .collect()
}

/// Why `check` cannot vouch for this push: it runs on the working tree, so the pushed commit must
/// be HEAD and nothing may be uncommitted or untracked.
pub fn push_problem(pushes: &[(String, String)], head: &str, status: &str) -> Option<String> {
    if let Some((reference, sha)) = pushes.iter().find(|(_, sha)| sha != head) {
        return Some(format!(
            "{reference} ({}) is not the checked-out HEAD; check it out to verify it.",
            &sha[..sha.len().min(12)]
        ));
    }
    (!status.trim().is_empty()).then(|| {
        format!(
            "the working tree has uncommitted or untracked files, which `cargo xtask check` would include:\n{}",
            status.trim_end()
        )
    })
}

/// The pre-push hook: pushes to main must pass the full `check` first; other branches push
/// freely (CI tests them). Skip on purpose with `KCHESS_SKIP_PRE_PUSH=1`.
pub fn pre_push() -> Result {
    let mut input = String::new();
    std::io::stdin()
        .read_to_string(&mut input)
        .map_err(|cause| cause.to_string())?;
    let pushes = main_pushes(&input);
    if pushes.is_empty() {
        return Ok(());
    }
    if std::env::var("KCHESS_SKIP_PRE_PUSH").as_deref() == Ok("1") {
        say("KCHESS_SKIP_PRE_PUSH=1: pushing to main without `cargo xtask check`.");
        return Ok(());
    }
    let head = output("git", &["rev-parse", "HEAD"])?;
    let status = output(
        "git",
        &["status", "--porcelain", "--untracked-files=normal"],
    )?;
    if let Some(problem) = push_problem(&pushes, head.trim(), &status) {
        return Err(format!(
            "Push to main refused: {problem}\nSkip on purpose with KCHESS_SKIP_PRE_PUSH=1 git push …"
        ));
    }
    say("Pushing to main: running `cargo xtask check`…");
    check(&[]).map_err(|cause| format!("Push to main refused: {cause}"))
}

/// Point Git at the repository's hooks, unless the clone already uses others on purpose.
pub fn install_hooks() -> Result {
    let current = output("git", &["config", "--get", "core.hooksPath"]).unwrap_or_default();
    if !current.trim().is_empty() && current.trim() != ".githooks" {
        say(&format!(
            "core.hooksPath is {}; leaving it.",
            current.trim()
        ));
        return Ok(());
    }
    run("git", &["config", "core.hooksPath", ".githooks"])
}

fn is_workflow(file: &str) -> bool {
    file.starts_with(".github/workflows/") || file.starts_with(".github/actions/")
}

/// Whether `file` is a document that no build, check or CI job reads: `docs/`, the site and the
/// top-level Markdown, but the notices (`licenses`).
pub fn is_document(file: &str) -> bool {
    file.starts_with("docs/")
        || file.starts_with("site/")
        || (!file.contains('/') && file.ends_with(".md") && !crate::licenses::reads(file))
}

/// Files outside xtask's sources that packaging is made from.
const PACKAGING_FILES: [&str; 8] = [
    "rust-toolchain.toml",
    ".cargo/config.toml",
    "apps/gpui/build.rs",
    "crates/kchess-core-engine/src/engine/managed/shipped.rs",
    "tooling/windows-upgrade-test.ps1",
    ".github/workflows/ci.yml",
    ".github/workflows/release.yml",
    ".github/workflows/windows-upgrade.yml",
];

/// The manifests packaging reads only in part: a change to one counts when `changes_packaging`
/// says it does. From 2026-11-13 to 11-20 the packaging jobs ran on 62 of 76 pull request runs,
/// most of them moving a page out of the app into a crate of its own: that changes both files and
/// packages nothing new, and the slowest of those jobs, the Windows upgrade's build, is the
/// longest of a run.
const PARTLY_PACKAGING: [&str; 2] = ["Cargo.toml", "Cargo.lock"];

/// Whether the change of `file` (one of `PARTLY_PACKAGING`) from `old` to `new` may change a
/// package: anything in the root manifest but its member list, its members' path dependencies and
/// its lints (the version, a profile, a patch, an outside dependency), and in the lock, any
/// package from outside the workspace. A file added or removed counts.
fn changes_packaging(file: &str, old: Option<&str>, new: Option<&str>) -> bool {
    let (Some(old), Some(new)) = (old, new) else {
        return true;
    };
    if file == "Cargo.lock" {
        outside_packages(old) != outside_packages(new)
    } else {
        packaging_lines(old) != packaging_lines(new)
    }
}

/// The root manifest's lines packaging reads, each with its section, sorted, without comments,
/// blank lines, the member list, path-only dependencies on members and the lints' sections.
fn packaging_lines(manifest: &str) -> Vec<(String, String)> {
    let mut section = String::new();
    let mut in_members = false;
    let mut lines = Vec::new();
    for line in manifest.lines().map(str::trim) {
        if in_members {
            in_members = !line.contains(']');
            continue;
        }
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if line.starts_with('[') {
            section = line.to_string();
            continue;
        }
        if section == "[workspace]" && line.starts_with("members") {
            in_members = !line.contains(']');
            continue;
        }
        let member_path = section == "[workspace.dependencies]"
            && line
                .split_once('=')
                .map(|(_, value)| value.trim())
                .and_then(|value| value.strip_prefix('{')?.strip_suffix('}'))
                .is_some_and(|table| {
                    let table = table.trim();
                    table.starts_with("path") && !table.contains(',')
                });
        if member_path || section.starts_with("[workspace.lints") {
            continue;
        }
        lines.push((section.clone(), line.to_string()));
    }
    lines.sort();
    lines
}

/// The lock's packages from outside the workspace (those with a `source`): name, version, source
/// and checksum, sorted.
fn outside_packages(lock: &str) -> Vec<String> {
    let mut packages: Vec<String> = lock
        .split("[[package]]")
        .filter(|block| block.lines().any(|line| line.starts_with("source = ")))
        .map(|block| {
            block
                .lines()
                .filter(|line| {
                    ["name = ", "version = ", "source = ", "checksum = "]
                        .iter()
                        .any(|key| line.starts_with(key))
                })
                .collect::<Vec<_>>()
                .join("\n")
        })
        .collect();
    packages.sort();
    packages
}

/// Folders packaging is made from: the app's icons and bundle files, the shipped speech helper,
/// the release crate, xtask's packaging and the repository's own actions.
const PACKAGING_DIRS: [&str; 5] = [
    "apps/gpui/build/",
    "crates/kchess-voice/",
    "crates/kchess-delta/",
    "tooling/xtask/src/package/",
    ".github/actions/",
];

/// The xtask modules packaging runs: those `package/` and `deltas` (the update patches, which
/// the Windows upgrade test applies) name (`crate::<module>`), and those they name in turn, read
/// from the sources in `repo`.
fn packaging_modules(repo: &Path) -> Result<Vec<String>> {
    let src = repo.join("tooling/xtask/src");
    let mut files: Vec<std::path::PathBuf> = std::fs::read_dir(src.join("package"))
        .map_err(|cause| cause.to_string())?
        .flatten()
        .map(|entry| entry.path())
        .chain([src.join("deltas.rs")])
        .collect();
    let mut modules = vec!["deltas".to_string()];
    while let Some(file) = files.pop() {
        let text = std::fs::read_to_string(&file).map_err(|cause| cause.to_string())?;
        // What packaging runs: the code before the file's tests, which may name anything.
        let text = text
            .find("#[cfg(test)]\nmod tests")
            .map_or(text.as_str(), |at| &text[..at]);
        for (at, _) in text.match_indices("crate::") {
            let rest = &text[at + "crate::".len()..];
            let names: Vec<&str> = match rest.strip_prefix('{') {
                Some(list) => list
                    .split('}')
                    .next()
                    .unwrap_or_default()
                    .split(',')
                    .map(|name| name.split("::").next().unwrap_or_default().trim())
                    .collect(),
                None => rest
                    .split(|c: char| !c.is_alphanumeric() && c != '_')
                    .next()
                    .into_iter()
                    .collect(),
            };
            for name in names {
                let path = src.join(format!("{name}.rs"));
                if name != "package" && path.is_file() && !modules.iter().any(|m| m == name) {
                    modules.push(name.to_string());
                    files.push(path);
                }
            }
        }
    }
    modules.sort();
    Ok(modules)
}

/// Whether a change to `file` may change what packaging makes, `modules` being xtask's
/// packaging modules (`packaging_modules`).
fn is_packaging(file: &str, modules: &[String]) -> bool {
    // These actions run tests, report their status, or upload the finished App Store package.
    // The installer jobs in CI call none of them, so rebuilding installers cannot check them.
    if let Some((action, _)) = file
        .strip_prefix(".github/actions/")
        .and_then(|path| path.split_once('/'))
        && matches!(
            action,
            "engines"
                | "headless-tests"
                | "install-asc"
                | "install-tools"
                | "scheduled-report"
                | "vendor-gpui"
                | "windows-linker"
        )
    {
        return false;
    }
    PACKAGING_FILES.contains(&file)
        || PACKAGING_DIRS.iter().any(|dir| file.starts_with(dir))
        || file
            .strip_prefix("tooling/xtask/src/")
            .and_then(|name| name.strip_suffix(".rs"))
            .is_some_and(|name| modules.iter().any(|module| module == name))
}

/// `scope <base>`: what the commits since `base` change, for CI's `changes` job: `code=true`
/// when one changes more than documents (`is_document`), `packaging=true` when one may change a
/// package (`is_packaging`).
pub fn scope(args: &[String]) -> Result {
    let base = args
        .first()
        .ok_or("scope needs the commit to compare with.")?;
    print!("{}", scope_report(&root(), base)?);
    Ok(())
}

/// What `scope` prints for the commits of `repo` since `base`.
fn scope_report(repo: &Path, base: &str) -> Result<String> {
    let files = changed_files(repo, base, false)?;
    let modules = packaging_modules(repo)?;
    let code = files.iter().any(|file| !is_document(file));
    let at = |commit: &str, file: &str| {
        crate::util::git(repo, &["show", &format!("{commit}:{file}")], &[0]).ok()
    };
    let packaging = files.iter().any(|file| {
        if PARTLY_PACKAGING.contains(&file.as_str()) {
            changes_packaging(file, at(base, file).as_deref(), at("HEAD", file).as_deref())
        } else {
            is_packaging(file, &modules)
        }
    });
    Ok(format!("code={code}\npackaging={packaging}\n"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_gpui_libraries_name_their_packages() {
        assert!(missing_gpui_libraries(|_| true).is_empty());
        assert_eq!(
            missing_gpui_libraries(|library| library != "alsa" && library != "vulkan"),
            ["libasound2-dev", "libvulkan-dev"]
        );
    }

    #[test]
    fn the_install_action_has_them() {
        let action =
            std::fs::read_to_string(root().join(".github/actions/install-gpui-libs/action.yml"))
                .expect("the install action");
        for (_, package) in GPUI_LIBRARIES {
            assert!(
                action.contains(package),
                "install-gpui-libs installs {package}"
            );
        }
    }

    #[test]
    fn only_pushes_to_main_are_checked() {
        let input = "refs/heads/main abc123 refs/heads/main 000\n\
                     refs/heads/topic def456 refs/heads/topic 000\n\
                     (delete) 0000000000 refs/heads/main 111\n";
        assert_eq!(
            main_pushes(input),
            [("refs/heads/main".to_string(), "abc123".to_string())]
        );
    }

    #[test]
    fn a_push_must_be_the_clean_head() {
        let pushes = [("refs/heads/main".to_string(), "abc123".to_string())];
        assert_eq!(push_problem(&pushes, "abc123", ""), None);
        assert!(
            push_problem(&pushes, "fff", "")
                .unwrap()
                .contains("not the checked-out HEAD")
        );
        assert!(
            push_problem(&pushes, "abc123", "?? new.rs\n")
                .unwrap()
                .contains("untracked")
        );
    }

    #[test]
    fn a_change_tests_every_package_that_depends_on_it() {
        let dependencies = [
            (
                "app".to_string(),
                vec!["core".to_string(), "domain".to_string()],
            ),
            ("core".to_string(), vec!["domain".to_string()]),
            ("domain".to_string(), vec![]),
            ("tooling".to_string(), vec![]),
        ];
        assert_eq!(
            with_dependents(&["domain".into()], &dependencies),
            ["app", "core", "domain"]
        );
        assert_eq!(with_dependents(&["app".into()], &dependencies), ["app"]);
        assert_eq!(
            with_dependents(&["tooling".into(), "core".into()], &dependencies),
            ["app", "core", "tooling"]
        );
    }

    #[test]
    fn the_app_tests_under_cargo_test_and_the_rest_under_nextest() {
        let strings = |list: &[&str]| list.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(
            test_commands(&strings(&["kchess-core", "kchess-gpui"]), true),
            [
                strings(&[
                    "nextest",
                    "run",
                    "--locked",
                    "--no-tests=warn",
                    "-p",
                    "kchess-core"
                ]),
                strings(&["test", "--locked", "-p", "kchess-gpui"]),
            ]
        );
        assert_eq!(
            test_commands(&[], true),
            [
                strings(&[
                    "nextest",
                    "run",
                    "--locked",
                    "--no-tests=warn",
                    "--workspace",
                    "--exclude",
                    "kchess-gpui"
                ]),
                strings(&["test", "--locked", "-p", "kchess-gpui"]),
            ]
        );
        assert_eq!(
            test_commands(&strings(&["kchess-gpui"]), true),
            [strings(&["test", "--locked", "-p", "kchess-gpui"])]
        );
        assert_eq!(
            test_commands(&strings(&["xtask"]), false),
            [strings(&["test", "--locked", "-p", "xtask"])]
        );
    }

    #[test]
    fn files_belong_to_their_nearest_package() {
        assert_eq!(
            package_of("crates/kchess-domain/src/lib.rs").as_deref(),
            Some("kchess-domain")
        );
        assert_eq!(
            package_of("tooling/xtask/src/check.rs").as_deref(),
            Some("xtask")
        );
        assert_eq!(package_of("README.md"), None);
    }

    /// 2026-11-07: dropping kchess-electron-legacy took the notices' only `windows-sys` row with
    /// it while the app still ships it; `check-fast` passed and CI's notices check failed.
    /// 2026-11-11: an edit to `.github/dependabot.yml` or `.config/hakari.toml`, both read by the
    /// workspace hack's check, reported "No change since main reaches the workspace's build".
    #[test]
    fn a_change_runs_each_step_that_reads_it() {
        let steps = |files: &[&str], selection: Selection| {
            let files: Vec<String> = files.iter().map(|file| file.to_string()).collect();
            steps_for(&files, &selection)
                .into_iter()
                .map(|(name, _)| name)
                .collect::<Vec<_>>()
        };
        let both = ["notices", "workspace hack"];
        assert_eq!(
            steps(&["crates/kchess-core/Cargo.toml"], Selection::Nothing),
            both
        );
        assert_eq!(steps(&["Cargo.lock"], Selection::Nothing), both);
        assert_eq!(
            steps(&["THIRD_PARTY_NOTICES.md"], Selection::Nothing),
            ["notices"]
        );
        assert_eq!(
            steps(&[".github/dependabot.yml"], Selection::Nothing),
            ["workspace hack"]
        );
        assert_eq!(
            steps(&[".config/hakari.toml"], Selection::Nothing),
            ["workspace hack"]
        );
        assert_eq!(
            steps(&["fuzz/fuzz_targets/pgn.rs"], Selection::Nothing),
            ["fuzz targets"]
        );
        assert_eq!(
            steps(
                &["crates/kchess-domain/src/tree.rs"],
                Selection::Packages(vec!["kchess-domain".into(), "kchess-core".into()])
            ),
            ["fuzz targets"]
        );
        assert_eq!(
            steps(
                &["crates/kchess-readers/src/chesscom.rs"],
                Selection::Packages(vec!["kchess-readers".into(), "kchess-core".into()])
            ),
            ["fuzz targets"]
        );
        assert_eq!(steps(&[], Selection::Everything), ["fuzz targets"]);
        assert!(
            steps(
                &["crates/kchess-core/src/core.rs", "docs/releasing.md"],
                Selection::Packages(vec!["kchess-core".into()])
            )
            .is_empty()
        );
    }

    /// CI's `changes` job asks `scope`: documents alone run none of CI's code jobs, and each file
    /// packaging is made from runs the package jobs. A change to the code packaging runs (util.rs,
    /// the patches, kchess-delta) once skipped the jobs that test it.
    #[test]
    fn scope_tells_documents_and_packaging_apart() {
        for file in [
            "docs/releasing.md",
            "site/index.html",
            "AGENTS.md",
            "README.md",
        ] {
            assert!(is_document(file), "{file}");
            assert_eq!(scope_of(file, package_of(file)), Scope::Nothing, "{file}");
        }
        for file in [
            "THIRD_PARTY_NOTICES.md",
            "apps/gpui/WHATS_NEW.md",
            "apps/gpui/whats-new/missed-puzzles-return.added.md",
            "deny.toml",
        ] {
            assert!(!is_document(file), "{file}");
        }
        // The next release's items are read by the app's tests, which check them.
        let item = "apps/gpui/whats-new/missed-puzzles-return.added.md";
        assert_eq!(
            scope_of(item, package_of(item)),
            Scope::Packages(vec!["kchess-gpui".into()])
        );
        let modules = packaging_modules(&root()).unwrap();
        for module in ["deltas", "fairy", "pinned", "util", "voice"] {
            assert!(modules.iter().any(|m| m == module), "{module}: {modules:?}");
        }
        for file in [
            "tooling/xtask/src/package/mac.rs",
            "tooling/xtask/src/util.rs",
            "crates/kchess-delta/src/lib.rs",
            "crates/kchess-voice/src/main.rs",
            "crates/kchess-core-engine/src/engine/managed/shipped.rs",
            ".cargo/config.toml",
            ".github/actions/install-nsis/action.yml",
            ".github/actions/restore-release-binaries/action.yml",
            ".github/actions/rust-cache/action.yml",
            ".github/actions/snap/action.yml",
            ".github/workflows/release.yml",
        ] {
            assert!(is_packaging(file, &modules), "{file}");
        }
        for file in [
            "crates/kchess-ui-explorer/src/lib.rs",
            "tooling/xtask/src/bench.rs",
            "docs/releasing.md",
            ".github/workflows/fuzz.yml",
            ".github/actions/engines/action.yml",
            ".github/actions/headless-tests/action.yml",
            ".github/actions/install-asc/action.yml",
            ".github/actions/install-tools/action.yml",
            ".github/actions/scheduled-report/action.yml",
            ".github/actions/vendor-gpui/action.yml",
            ".github/actions/windows-linker/action.yml",
        ] {
            assert!(!is_packaging(file, &modules), "{file}");
        }
    }

    /// Moving a page into a crate of its own changes the manifest's members, its path
    /// dependencies and the lock's own packages: no package changes. Anything else does.
    #[test]
    fn only_what_packages_read_of_the_manifests_counts() {
        let manifest = r#"[workspace]
resolver = "3"
members = ["crates/a", "apps/gpui"]

[workspace.package]
version = "2026.11.7"

[workspace.lints.clippy]
all = "warn"

[workspace.dependencies]
kchess-a = { path = "crates/a" }
serde = { version = "1", default-features = false }

[profile.release]
lto = "fat"
"#;
        let same = |new: &str| !changes_packaging("Cargo.toml", Some(manifest), Some(new));
        assert!(same(&manifest.replace(
            r#"members = ["crates/a", "apps/gpui"]"#,
            r#"members = ["crates/a", "crates/b", "apps/gpui"]"#
        )));
        assert!(same(&manifest.replace(
            r#"members = ["crates/a", "apps/gpui"]"#,
            "members = [\n    \"crates/a\",\n    \"crates/b\",\n]"
        )));
        assert!(same(&manifest.replace(
            "serde = ",
            "kchess-b = { path = \"crates/b\" }\nserde = "
        )));
        assert!(same(&manifest.replace("all = \"warn\"", "all = \"deny\"")));
        assert!(same(
            &manifest.replace("lto = \"fat\"", "# A comment.\nlto = \"fat\"")
        ));
        assert!(!same(&manifest.replace("2026.11.7", "2026.11.8")));
        assert!(!same(&manifest.replace("lto = \"fat\"", "lto = \"thin\"")));
        assert!(!same(
            &manifest.replace("version = \"1\"", "version = \"2\"")
        ));
        assert!(!same(&manifest.replace(
            "kchess-a = { path = \"crates/a\" }",
            "kchess-a = { path = \"crates/a\", features = [\"x\"] }"
        )));
        assert!(!same(&format!(
            "{manifest}\n[patch.crates-io]\nx = {{ path = \"x\" }}\n"
        )));
        // A member on the line after `members` is still the list.
        assert!(!same(
            &manifest.replace("resolver = \"3\"", "resolver = \"2\"")
        ));

        let lock = r#"version = 4

[[package]]
name = "kchess-a"
version = "2026.11.7"
dependencies = [
 "serde",
]

[[package]]
name = "serde"
version = "1.0.1"
source = "registry+https://github.com/rust-lang/crates.io-index"
checksum = "aa"
"#;
        let same = |new: &str| !changes_packaging("Cargo.lock", Some(lock), Some(new));
        assert!(same(&format!(
            "{lock}\n[[package]]\nname = \"kchess-b\"\nversion = \"2026.11.7\"\ndependencies = [\n \"serde\",\n]\n"
        )));
        assert!(same(&lock.replace(" \"serde\",\n", "")));
        assert!(!same(
            &lock.replace("1.0.1", "1.0.2").replace("\"aa\"", "\"bb\"")
        ));
        assert!(!same(&format!(
            "{lock}\n[[package]]\nname = \"zip\"\nversion = \"9.0.0\"\nsource = \"registry+x\"\nchecksum = \"cc\"\n"
        )));
        assert!(changes_packaging("Cargo.lock", None, Some(lock)));
        assert!(changes_packaging("Cargo.toml", Some(manifest), None));
    }

    /// A build like the workspace's: the app uses the vendored GPUI, which uses its Apple backend.
    fn packages() -> Packages {
        let strings = |list: &[&str]| list.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let uses = |name: &str, list: &[&str]| (name.to_string(), strings(list));
        Packages {
            members: strings(&[
                "kchess-cli",
                "kchess-core",
                "kchess-domain",
                "kchess-gpui",
                "kchess-readers",
                "kchess-testkit",
                "xtask",
            ]),
            uses: vec![
                uses("kchess-gpui", &["gpui-pre", "kchess-core", "serde"]),
                uses("gpui-pre", &["gpui-pre-apple", "serde"]),
                uses("gpui-pre-apple", &[]),
                uses("kchess-cli", &["kchess-core"]),
                uses("kchess-core", &["kchess-domain", "serde"]),
                uses("kchess-domain", &["kchess-testkit", "serde"]),
                uses("kchess-readers", &["kchess-testkit"]),
                uses("kchess-testkit", &["serde"]),
                uses("serde", &[]),
                uses("xtask", &["serde"]),
            ],
        }
    }

    /// 2026-11-07: committing the release key (`apps/gpui/update-key.pub`, read by
    /// `include_str!`) ran no tests, and CI found four the key broke.
    /// 2026-11-10: a change to `.cargo/config.toml`, `rust-toolchain.toml` or
    /// `.config/nextest.toml` alone ran nothing ("No Rust changes since main."), and one to
    /// `vendor/gpui-pre` tested the vendored crate instead of the app that builds it.
    #[test]
    fn each_change_tests_what_reads_it() {
        let all = |member: &[&str]| member.iter().map(|s| s.to_string()).collect();
        let cases: [(&[&str], Selection); 21] = [
            (&[".cargo/config.toml"], Selection::Everything),
            (&[".cargo/config"], Selection::Everything),
            (&["rust-toolchain.toml"], Selection::Everything),
            (&[".config/nextest.toml"], Selection::Everything),
            (&["tooling/macos-dev-runner.sh"], Selection::Everything),
            (&["Cargo.toml"], Selection::Everything),
            (&["Cargo.lock", "docs/releasing.md"], Selection::Everything),
            (&["docs/releasing.md", "AGENTS.md"], Selection::Nothing),
            (&["fuzz/fuzz_targets/pgn.rs"], Selection::Nothing),
            (&["clippy.toml"], Selection::Lints),
            (&["rustfmt.toml"], Selection::Lints),
            (
                &["vendor/gpui-pre/src/window.rs"],
                Selection::Packages(all(&["kchess-gpui"])),
            ),
            (
                &["vendor/gpui-pre-apple/KCHESS-PATCH.md"],
                Selection::Packages(all(&["kchess-gpui"])),
            ),
            (
                &[".github/workflows/ci.yml"],
                Selection::Packages(all(&["xtask"])),
            ),
            (
                &[".github/actions/snap/action.yml"],
                Selection::Packages(all(&["xtask"])),
            ),
            (
                &["apps/gpui/update-key.pub"],
                Selection::Packages(all(&["kchess-gpui"])),
            ),
            (
                &["crates/kchess-testkit/fixtures/rules-corpus.jsonl.gz"],
                Selection::Packages(all(&[
                    "kchess-cli",
                    "kchess-core",
                    "kchess-domain",
                    "kchess-gpui",
                    "kchess-readers",
                    "kchess-testkit",
                ])),
            ),
            (
                &["crates/kchess-domain/src/lib.rs"],
                Selection::Packages(all(&[
                    "kchess-cli",
                    "kchess-core",
                    "kchess-domain",
                    "kchess-gpui",
                    "xtask",
                ])),
            ),
            (
                &["apps/cli/src/main.rs", "clippy.toml"],
                Selection::Packages(all(&["kchess-cli", "xtask"])),
            ),
            (
                &["apps/gpui/update-key.pub", "apps/gpui/build.rs"],
                Selection::Packages(all(&["kchess-gpui", "xtask"])),
            ),
            (
                &["tooling/xtask/src/check.rs"],
                Selection::Packages(all(&["xtask"])),
            ),
        ];
        for (files, expected) in cases {
            let scopes: Vec<Scope> = files
                .iter()
                .map(|file| scope_of(file, package_of(file)))
                .collect();
            assert_eq!(select(&scopes, &packages()), expected, "{files:?}");
        }
    }

    #[test]
    fn the_packages_are_read_from_cargo_metadata() {
        let metadata = serde_json::json!({
            "packages": [
                {"id": "path+file:///r/apps/gpui#1", "name": "kchess-gpui"},
                {"id": "path+file:///r/vendor/gpui-pre#0.3.11", "name": "gpui-pre"},
                {"id": "registry+https://x#serde@1", "name": "serde"},
            ],
            "workspace_members": ["path+file:///r/apps/gpui#1"],
            "resolve": {"nodes": [
                {"id": "path+file:///r/apps/gpui#1", "deps": [
                    {"name": "gpui", "pkg": "path+file:///r/vendor/gpui-pre#0.3.11"},
                ]},
                {"id": "path+file:///r/vendor/gpui-pre#0.3.11", "deps": [
                    {"name": "serde", "pkg": "registry+https://x#serde@1"},
                ]},
                {"id": "registry+https://x#serde@1", "deps": []},
            ]},
        });
        let packages = packages_in(&metadata);
        assert_eq!(packages.members, ["kchess-gpui"]);
        assert_eq!(
            packages.uses,
            [
                ("kchess-gpui".to_string(), vec!["gpui-pre".to_string()]),
                ("gpui-pre".to_string(), vec!["serde".to_string()]),
                ("serde".to_string(), vec![]),
            ]
        );
    }

    /// The real workspace: its vendored GPUI is the app's and its UI crate's.
    #[test]
    fn a_vendored_crate_tests_the_members_that_build_it() {
        let packages = workspace_packages().unwrap();
        assert!(packages.members.contains(&APP.to_string()));
        assert!(!packages.members.contains(&"gpui-pre".to_string()));
        let scopes = [scope_of(
            "vendor/gpui-pre-macos/src/events.rs",
            package_of("vendor/gpui-pre-macos/src/events.rs"),
        )];
        assert_eq!(
            select(&scopes, &packages),
            Selection::Packages(vec![
                APP.to_string(),
                "kchess-page-analysis".to_string(),
                "kchess-page-books".to_string(),
                "kchess-page-computer".to_string(),
                "kchess-page-database".to_string(),
                "kchess-page-editor".to_string(),
                "kchess-page-friends".to_string(),
                "kchess-page-history".to_string(),
                "kchess-page-home".to_string(),
                "kchess-page-insights".to_string(),
                "kchess-page-local".to_string(),
                "kchess-page-online".to_string(),
                "kchess-page-openings".to_string(),
                "kchess-page-players".to_string(),
                "kchess-page-practice".to_string(),
                "kchess-page-puzzles".to_string(),
                "kchess-page-settings".to_string(),
                "kchess-page-studies".to_string(),
                "kchess-page-teams".to_string(),
                "kchess-page-tournaments".to_string(),
                "kchess-page-watch".to_string(),
                "kchess-ui".to_string(),
                "kchess-ui-app".to_string(),
                "kchess-ui-audio".to_string(),
                "kchess-ui-board".to_string(),
                "kchess-ui-data".to_string(),
                "kchess-ui-explorer".to_string(),
                "kchess-ui-nav".to_string(),
                "kchess-ui-reader".to_string()
            ])
        );
    }

    #[test]
    fn check_runs_the_app_tests_unless_told_another_job_does() {
        assert!(with_app_tests(&[]));
        assert!(with_app_tests(&["--other".to_string()]));
        assert!(!with_app_tests(&["--without-app-tests".to_string()]));
    }

    /// Every crate's root but xtask's and the hack's warns on functions over the line limit
    /// outside its tests, so the clippy runs `check-fast` and `check` share keep the core's
    /// functions and the app's short.
    #[test]
    fn every_root_warns_on_long_functions() {
        let text = output(
            "cargo",
            &["metadata", "--no-deps", "--format-version", "1", "--locked"],
        )
        .unwrap();
        let metadata: serde_json::Value = serde_json::from_str(&text).unwrap();
        let roots = long_function_roots(&metadata);
        for expected in [
            "crates/kchess-core/src/lib.rs",
            "crates/kchess-core-store/src/lib.rs",
            "crates/kchess-contracts/src/lib.rs",
            "crates/kchess-client/src/lib.rs",
            "crates/kchess-domain/src/lib.rs",
            "crates/kchess-service/src/bin/kchess-service.rs",
            "apps/cli/src/main.rs",
            "apps/gpui/src/main.rs",
            "crates/kchess-ui/src/lib.rs",
            "crates/kchess-ui-board/src/lib.rs",
            "crates/kchess-page-analysis/src/lib.rs",
            "crates/kchess-books/src/lib.rs",
            "crates/kchess-standin/src/lib.rs",
            "tooling/xtask/src/main.rs",
        ] {
            assert!(
                roots.iter().any(|path| path == expected),
                "{expected}: {roots:?}"
            );
        }
        // The hack and the core's test helpers are not held to it.
        for left in [
            "crates/kchess-hack/src/lib.rs",
            "crates/kchess-core/tests/support/fake_uci.rs",
        ] {
            assert!(!roots.iter().any(|path| path == left), "{left}");
        }
        let missing: Vec<&String> = roots
            .iter()
            .filter(|path| {
                !std::fs::read_to_string(root().join(path))
                    .unwrap()
                    .lines()
                    .any(|line| line == WARN_LONG)
            })
            .collect();
        assert!(missing.is_empty(), "{missing:?} lack {WARN_LONG:?}");
    }

    /// Every library and shipped program, the app too, denies `unwrap` and `expect` outside its
    /// tests in its own root, so the clippy runs `check-fast` and `check` share enforce it.
    #[test]
    fn every_crate_root_denies_unwrap_outside_tests() {
        let text = output(
            "cargo",
            &["metadata", "--no-deps", "--format-version", "1", "--locked"],
        )
        .unwrap();
        let metadata: serde_json::Value = serde_json::from_str(&text).unwrap();
        let roots = unwrap_free_roots(&metadata);
        for expected in [
            "crates/kchess-core/src/lib.rs",
            "crates/kchess-ui-board/src/lib.rs",
            "crates/kchess-service/src/bin/kchess-service.rs",
            "apps/cli/src/main.rs",
            "apps/gpui/src/main.rs",
            "crates/kchess-voice/src/main.rs",
        ] {
            assert!(
                roots.iter().any(|path| path == expected),
                "{expected}: {roots:?}"
            );
        }
        // xtask's program and the core's test helpers may unwrap.
        for allowed in [
            "tooling/xtask/src/main.rs",
            "crates/kchess-core-engine/tests/support/fake_uci.rs",
            "crates/kchess-core-testkit/src/lib.rs",
        ] {
            assert!(!roots.iter().any(|path| path == allowed), "{allowed}");
        }
        let missing: Vec<&String> = roots
            .iter()
            .filter(|path| {
                !std::fs::read_to_string(root().join(path))
                    .unwrap()
                    .lines()
                    .any(|line| line == DENY_UNWRAP)
            })
            .collect();
        assert!(
            missing.is_empty(),
            "{missing:?} lack one of {DENY_UNWRAP:?}"
        );
    }

    /// The members outside coverage run their tests on their own, the app's only when asked.
    #[test]
    fn the_uncovered_members_test_the_app_only_when_asked() {
        assert_eq!(
            uncovered(true),
            [
                APP,
                "kchess-ui",
                "kchess-ui-app",
                "kchess-ui-audio",
                "kchess-ui-data",
                "kchess-ui-board",
                "kchess-ui-nav",
                "kchess-ui-explorer",
                "kchess-ui-reader",
                "kchess-page-analysis",
                "kchess-page-books",
                "kchess-page-computer",
                "kchess-page-puzzles",
                "kchess-page-history",
                "kchess-page-insights",
                "kchess-page-database",
                "kchess-page-editor",
                "kchess-page-friends",
                "kchess-page-home",
                "kchess-page-local",
                "kchess-page-online",
                "kchess-page-openings",
                "kchess-page-players",
                "kchess-page-practice",
                "kchess-page-settings",
                "kchess-page-studies",
                "kchess-page-teams",
                "kchess-page-tournaments",
                "kchess-page-watch",
                "xtask",
                "kchess-standin",
                "kchess-core-testkit"
            ]
        );
        // CI's gpui job runs the app's and its UI crates' (`ui_tests`).
        assert_eq!(
            uncovered(false),
            ["xtask", "kchess-standin", "kchess-core-testkit"]
        );
    }

    #[test]
    fn coverage_installs_its_tools_before_it_measures() {
        let packages = covered_packages();
        let [(installs, tools), (measures, args)] =
            coverage_commands(true, &packages, "summary.json");
        assert_eq!(
            (installs, tools),
            ("rustup", vec!["component", "add", "llvm-tools-preview"])
        );
        assert_eq!((measures, args[0]), ("cargo", "llvm-cov"));
    }

    #[test]
    fn coverage_leaves_out_the_uncovered_members() {
        assert_eq!((WORKSPACE.packages)(), covered_packages());
        assert_eq!(
            (WORKSPACE.floors, WORKSPACE.report),
            (FLOORS, "summary.json")
        );
        let packages = covered_packages();
        let args = coverage_args(true, &packages, "summary.json");
        assert_eq!(args[..3], ["llvm-cov", "nextest", "--workspace"]);
        for package in [APP, "xtask", "kchess-ui", "kchess-page-watch"] {
            assert!(
                args.windows(2).any(|pair| pair == ["--exclude", package]),
                "{args:?}"
            );
        }
        assert!(
            args.ends_with(&["--output-path", "summary.json"]),
            "{args:?}"
        );
        assert!(
            args.windows(2)
                .any(|pair| pair == ["--failure-mode", "all"])
        );
        let plain = coverage_args(false, &packages, "r.json");
        assert_eq!(plain[..2], ["llvm-cov", "--workspace"]);
    }

    /// `ui-tests` measures the UI crates alone, every one of them, against floors of their own,
    /// into a report of its own (`check`'s is uploaded from another job).
    #[test]
    fn the_ui_crates_are_measured_on_their_own() {
        assert_eq!(UI.report, "ui-summary.json");
        assert_ne!(UI.report, WORKSPACE.report);
        assert_eq!(
            UI.floors,
            [("lines", 82.0), ("regions", 82.0), ("functions", 80.0)]
        );
        let packages = (UI.packages)();
        let args = coverage_args(true, &packages, "ui.json");
        let mut expected = vec!["llvm-cov", "nextest"];
        for package in members::ui() {
            expected.extend(["-p", package]);
        }
        assert_eq!(args[..expected.len()], expected[..]);
        assert_eq!(expected.len(), 2 + 2 * 28);
        assert!(!args.contains(&"--workspace"), "{args:?}");
        assert!(!args.contains(&APP), "{args:?}");
        assert!(args.ends_with(&["--output-path", "ui.json"]), "{args:?}");
        assert!(
            args.windows(2)
                .any(|pair| pair == ["--failure-mode", "all"])
        );
    }

    /// A total below its floor fails the gate, one at or above it passes; a report without a
    /// metric is refused.
    #[test]
    fn coverage_totals_are_held_to_their_floors() {
        let totals = serde_json::json!({
            "lines": {"percent": 61.5},
            "regions": {"percent": 58.99},
            "functions": {"percent": 70.0},
        });
        let floors = [("lines", 61.0), ("regions", 59.0), ("functions", 70.0)];
        let (measured, below) = against_floors(&totals, &floors).unwrap();
        assert_eq!(
            measured,
            ["lines 61.50%", "regions 58.99%", "functions 70.00%"]
        );
        assert_eq!(below, ["regions coverage 58.99% is below the 59% floor"]);
        assert!(against_floors(&serde_json::json!({}), &floors).is_err());
    }

    /// Each UI crate has a floor of its own, and only they do: a new UI crate names its floor.
    #[test]
    fn every_ui_crate_has_a_floor_of_its_own() {
        let mut floored: Vec<_> = UI
            .crate_floors
            .iter()
            .map(|(package, _)| *package)
            .collect();
        let mut ui: Vec<_> = members::ui().collect();
        floored.sort_unstable();
        ui.sort_unstable();
        assert_eq!(floored, ui);
        assert!(WORKSPACE.crate_floors.is_empty());
    }

    /// A crate's lines are summed over its files, wherever the checkout is and on Windows too;
    /// one below its floor fails, and one with no files in the report is refused.
    #[test]
    fn each_crate_is_held_to_its_own_floor() {
        let file = |name: &str, covered: u64, count: u64| serde_json::json!({"filename": name, "summary": {"lines": {"covered": covered, "count": count}}});
        let files = serde_json::json!([
            file("/w/KChess-V2/crates/kchess-page-a/src/lib.rs", 30, 100),
            file("C:\\w\\crates\\kchess-page-a\\src\\b.rs", 10, 100),
            file("/w/crates/kchess-page-ab/src/lib.rs", 90, 100),
            file("/w/crates/kchess-other/src/lib.rs", 0, 100),
        ]);
        let floors = [("kchess-page-a", 20.0), ("kchess-page-ab", 91.0)];
        let (measured, below) = crates_against_floors(&files, &floors).unwrap();
        assert_eq!(measured, ["kchess-page-a 20.00%", "kchess-page-ab 90.00%"]);
        assert_eq!(
            below,
            ["kchess-page-ab's line coverage 90.00% is below its 91% floor"]
        );
        let (_, below) = crates_against_floors(&files, &[("kchess-page-a", 21.0)]).unwrap();
        assert_eq!(below.len(), 1);
        assert!(crates_against_floors(&files, &[("kchess-missing", 1.0)]).is_err());
    }

    /// A scratch repository with xtask's packaging sources: `package/` names a module by path,
    /// in a list, the package itself and a type that is no module.
    fn scratch_repository() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("tooling/xtask/src");
        std::fs::create_dir_all(src.join("package")).unwrap();
        let write = |path: &str, text: &str| std::fs::write(src.join(path), text).unwrap();
        write(
            "package/mod.rs",
            "use crate::package::mac;\nuse crate::{util::run, Result};\nfn f() { crate::helper::go() }\n",
        );
        write("deltas.rs", "use crate::sums;\n");
        write("util.rs", "use crate::Result;\n");
        write("helper.rs", "use crate::util;\n");
        write("sums.rs", "\n");
        write("unrelated.rs", "\n");
        dir
    }

    fn git_in(dir: &Path, args: &[&str]) -> String {
        crate::util::git(dir, args, &[0]).unwrap()
    }

    fn commit(dir: &Path, message: &str) {
        git_in(dir, &["add", "-A"]);
        git_in(
            dir,
            &[
                "-c",
                "user.name=t",
                "-c",
                "user.email=t@t",
                "-c",
                "commit.gpgsign=false",
                "commit",
                "-qm",
                message,
            ],
        );
    }

    #[test]
    fn packaging_modules_follow_what_packaging_names() {
        let repo = scratch_repository();
        assert_eq!(
            packaging_modules(repo.path()).unwrap(),
            ["deltas", "helper", "sums", "util"]
        );
    }

    /// The files changed since a commit, committed or not, and what `scope` says of them.
    #[test]
    fn changes_since_a_commit_are_read_from_git() {
        let repo = scratch_repository();
        let dir = repo.path();
        git_in(dir, &["init", "-q"]);
        commit(dir, "first");
        let base = git_in(dir, &["rev-parse", "HEAD"]).trim().to_string();
        assert_eq!(
            changed_files(dir, &base, false).unwrap(),
            Vec::<String>::new()
        );
        assert_eq!(
            scope_report(dir, &base).unwrap(),
            "code=false\npackaging=false\n"
        );

        std::fs::create_dir_all(dir.join("docs")).unwrap();
        std::fs::write(dir.join("docs/a.md"), "a\n").unwrap();
        commit(dir, "docs");
        assert_eq!(changed_files(dir, &base, false).unwrap(), ["docs/a.md"]);
        assert_eq!(
            scope_report(dir, &base).unwrap(),
            "code=false\npackaging=false\n"
        );

        std::fs::write(dir.join("tooling/xtask/src/unrelated.rs"), "fn a() {}\n").unwrap();
        commit(dir, "code");
        assert_eq!(
            scope_report(dir, &base).unwrap(),
            "code=true\npackaging=false\n"
        );

        // A manifest added since the base counts; a new member in it then does not.
        std::fs::write(dir.join("Cargo.toml"), "[workspace]\nmembers = [\"a\"]\n").unwrap();
        commit(dir, "manifest");
        assert_eq!(
            scope_report(dir, &base).unwrap(),
            "code=true\npackaging=true\n"
        );
        let manifest = git_in(dir, &["rev-parse", "HEAD"]).trim().to_string();
        std::fs::write(
            dir.join("Cargo.toml"),
            "[workspace]\nmembers = [\"a\", \"b\"]\n",
        )
        .unwrap();
        commit(dir, "member");
        assert_eq!(
            scope_report(dir, &manifest).unwrap(),
            "code=true\npackaging=false\n"
        );

        std::fs::write(dir.join("tooling/xtask/src/helper.rs"), "fn b() {}\n").unwrap();
        commit(dir, "packaging");
        assert_eq!(
            scope_report(dir, &base).unwrap(),
            "code=true\npackaging=true\n"
        );

        // Uncommitted: an edit and a new file, beside the commits.
        let head = git_in(dir, &["rev-parse", "HEAD"]).trim().to_string();
        std::fs::write(dir.join("tooling/xtask/src/sums.rs"), "fn c() {}\n").unwrap();
        std::fs::write(dir.join("new.rs"), "\n").unwrap();
        assert_eq!(
            changed_files(dir, &head, true).unwrap(),
            ["tooling/xtask/src/sums.rs", "new.rs"]
        );
        assert_eq!(
            changed_files(dir, &head, false).unwrap(),
            Vec::<String>::new()
        );
    }
}

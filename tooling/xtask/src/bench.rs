//! `bench`: the GPUI app's frame benchmarks (`apps/gpui/src/bench.rs`) for one or more builds.
//! Each run gets a fresh throwaway profile; the builds alternate run by run (odd runs reverse the
//! order), so a change in the machine's load falls on all of them; the report gives medians.
//!
//! A build is the binary of `cargo build --release -p kchess-gpui --features bench`
//! (`target/release/KChess`), copied aside, since the next build replaces it. Nothing else should
//! run while measuring. A run whose window was covered for a while (`visible_fraction` below 1)
//! draws no frames then; it is reported and left out.
//!
//! `--fail-above <ratio>` makes it a gate: it fails when the first build's frames cost over
//! `ratio` times the last build's in any scenario (`GATED`), or a scenario drew no frames
//! (docs/benchmarks/frame-guards.md).

use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus, Stdio};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::util::{Result, say};

const SCENARIOS: [&str; 11] = [
    "home-idle",
    "local-clock",
    "board-animation",
    "analysis-engine",
    "analysis-stepping",
    "openings-shell",
    "lichess-idle",
    "lichess-game",
    "lichess-tv",
    "pages-tour",
    "local-move",
];

/// The figures compared, as the app reports them.
const METRICS: [&str; 16] = [
    "draws_per_s",
    "latency_ms_p50",
    "latency_ms_p95",
    "draw_ms_p50",
    "draw_ms_p95",
    "draw_ms_per_s",
    "main_thread_busy_fraction",
    "process_cpu_fraction",
    "max_rss_mib",
    "journal_entries_lost",
    "page_open_ms_p50",
    "page_open_ms_p95",
    "input_to_frame_ms_p50",
    "input_to_frame_ms_p95",
    "launch_window_ms",
    "launch_ready_ms",
];

const BUDGETS: [(&str, f64); 3] = [
    ("launch_window_ms", 500.),
    ("launch_ready_ms", 2000.),
    ("input_to_frame_ms_p95", 50.),
];

struct Options {
    builds: Vec<(String, PathBuf)>,
    runs: usize,
    seconds: u64,
    scenarios: Vec<String>,
    out: Option<PathBuf>,
    fail_above: Option<f64>,
    budgets: bool,
}

/// The figures the gate compares, each with the least rise that counts: a frame of 0.3 ms
/// that doubles is noise on a shared runner, one of 1.4 ms that grows to 9 is not (#211, the
/// voice bar asking macOS about the microphone on every frame).
const GATED: [(&str, f64); 2] = [("draw_ms_p50", 1.), ("main_thread_busy_fraction", 0.1)];

fn options(args: &[String]) -> Result<Options> {
    let mut options = Options {
        builds: Vec::new(),
        runs: 5,
        seconds: 30,
        scenarios: SCENARIOS.iter().map(|name| name.to_string()).collect(),
        out: None,
        fail_above: None,
        budgets: false,
    };
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        let mut value = || {
            args.next()
                .cloned()
                .ok_or_else(|| format!("{arg} needs a value."))
        };
        match arg.as_str() {
            "--build" => {
                let build = value()?;
                let (label, path) = build.split_once('=').ok_or("--build is label=binary.")?;
                options
                    .builds
                    .push((label.to_string(), PathBuf::from(path)));
            }
            "--runs" => options.runs = value()?.parse().map_err(|_| "--runs is a count.")?,
            "--seconds" => {
                options.seconds = value()?.parse().map_err(|_| "--seconds is a count.")?
            }
            "--scenarios" => {
                options.scenarios = value()?.split(',').map(str::to_string).collect();
            }
            "--out" => options.out = Some(PathBuf::from(value()?)),
            "--budgets" => options.budgets = true,
            "--fail-above" => {
                let ratio: f64 = value()?.parse().map_err(|_| "--fail-above is a ratio.")?;
                if ratio <= 1. {
                    return Err("--fail-above is a ratio over 1.".into());
                }
                options.fail_above = Some(ratio);
            }
            other => return Err(format!("Unknown bench option {other}.")),
        }
    }
    if options.builds.is_empty() {
        return Err("Name at least one --build label=binary.".into());
    }
    Ok(options)
}

/// `cargo xtask bench --build <label>=<binary> [--build …] [--runs 5] [--seconds 30]
/// [--scenarios a,b] [--out results.json] [--fail-above <ratio>] [--budgets]`
pub fn run(args: &[String]) -> Result {
    let options = options(args)?;
    let engine = crate::app::engine()?;
    let mut results: Vec<Value> = Vec::new();
    for run in 1..=options.runs {
        for scenario in &options.scenarios {
            let mut builds: Vec<&(String, PathBuf)> = options.builds.iter().collect();
            if run % 2 == 1 {
                builds.reverse();
            }
            for (label, binary) in builds {
                say(&format!("run {run}: {scenario} on {label}"));
                let report = measure(binary, scenario, options.seconds, &engine)?;
                if report["visible_fraction"].as_f64().unwrap_or(1.) < 1. {
                    say(&format!(
                        "  left out: the window was covered ({label}, run {run})"
                    ));
                    continue;
                }
                say(&format!(
                    "  ended on {} as {}, {} moves in the online game",
                    report["page"], report["account"], report["online_moves"]
                ));
                results.push(json!({ "build": label, "run": run, "report": report }));
            }
        }
    }
    if let Some(out) = &options.out {
        let text = serde_json::to_string_pretty(&results).map_err(|e| e.to_string())?;
        std::fs::write(out, text).map_err(|e| format!("Could not write {}: {e}", out.display()))?;
    }
    print!("{}", summary(&options, &results));
    gate(&options, &results)?;
    within_budgets(&options, &results)
}

fn within_budgets(options: &Options, results: &[Value]) -> Result {
    if !options.budgets {
        return Ok(());
    }
    let over = over_budget(options, results);
    if over.is_empty() {
        return Ok(());
    }
    Err(format!(
        "{} is over its budgets:\n  {}",
        options.builds[0].0,
        over.join("\n  ")
    ))
}

fn over_budget(options: &Options, results: &[Value]) -> Vec<String> {
    let label = &options.builds[0].0;
    let mut over = Vec::new();
    for scenario in &options.scenarios {
        for (metric, budget) in BUDGETS {
            let figure = median(
                results
                    .iter()
                    .filter(|r| {
                        r["build"] == label.as_str() && r["report"]["scenario"] == scenario.as_str()
                    })
                    .filter_map(|r| r["report"][metric].as_f64())
                    .collect(),
            );
            if let Some(figure) = figure.filter(|figure| *figure > budget) {
                over.push(format!(
                    "{scenario} {metric}: {figure:.1} ms, over its {budget:.0} ms"
                ));
            }
        }
    }
    over
}

/// With `--fail-above`, an error naming each regression (`regressions`).
fn gate(options: &Options, results: &[Value]) -> Result {
    let Some(ratio) = options.fail_above else {
        return Ok(());
    };
    let found = regressions(options, results, ratio);
    if found.is_empty() {
        return Ok(());
    }
    Err(format!(
        "Frames cost more on {} than on {}:\n  {}",
        options.builds[0].0,
        options.builds[options.builds.len() - 1].0,
        found.join("\n  ")
    ))
}

/// What the gate fails on: each scenario's `GATED` figure whose median on the first build is over
/// `ratio` times the last build's and over it by more than its least rise, or that either build
/// never measured, and each scenario that drew no frames on a build: one that drew nothing proves
/// nothing, and its times are 0 (a GitHub macOS runner draws none; frame-guards.md).
fn regressions(options: &Options, results: &[Value], ratio: f64) -> Vec<String> {
    let (new, base) = (
        &options.builds[0].0,
        &options.builds[options.builds.len() - 1].0,
    );
    let figure = |label: &str, scenario: &str, metric: &str| {
        median(
            results
                .iter()
                .filter(|r| r["build"] == label && r["report"]["scenario"] == scenario)
                .filter_map(|r| r["report"][metric].as_f64())
                .collect(),
        )
    };
    let mut found = Vec::new();
    for scenario in &options.scenarios {
        for label in [new, base] {
            if figure(label, scenario, "draws_per_s").is_some_and(|draws| draws <= 0.) {
                found.push(format!("{scenario}: drew no frames on {label}"));
            }
        }
        for (metric, least) in GATED {
            match (
                figure(new, scenario, metric),
                figure(base, scenario, metric),
            ) {
                (Some(now), Some(was)) if now > was * ratio && now - was > least => {
                    found.push(format!(
                        "{scenario} {metric}: {now:.3} against {was:.3} (×{:.2})",
                        now / was
                    ))
                }
                (Some(_), Some(_)) => {}
                _ => found.push(format!("{scenario} {metric}: not measured on both builds")),
            }
        }
    }
    found
}

/// The line a scenario's Lichess game and TV feed play, one move every
/// `kchess_standin::lichess::LINE_MOVE_EVERY`: 24 plies of the Ruy Lopez, as the app's own
/// benchmarks step through, each with the position it reaches.
const LINE: [(&str, &str); 24] = [
    (
        "e2e4",
        "rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq - 0 1",
    ),
    (
        "e7e5",
        "rnbqkbnr/pppp1ppp/8/4p3/4P3/8/PPPP1PPP/RNBQKBNR w KQkq - 0 2",
    ),
    (
        "g1f3",
        "rnbqkbnr/pppp1ppp/8/4p3/4P3/5N2/PPPP1PPP/RNBQKB1R b KQkq - 1 2",
    ),
    (
        "b8c6",
        "r1bqkbnr/pppp1ppp/2n5/4p3/4P3/5N2/PPPP1PPP/RNBQKB1R w KQkq - 2 3",
    ),
    (
        "f1b5",
        "r1bqkbnr/pppp1ppp/2n5/1B2p3/4P3/5N2/PPPP1PPP/RNBQK2R b KQkq - 3 3",
    ),
    (
        "a7a6",
        "r1bqkbnr/1ppp1ppp/p1n5/1B2p3/4P3/5N2/PPPP1PPP/RNBQK2R w KQkq - 0 4",
    ),
    (
        "b5a4",
        "r1bqkbnr/1ppp1ppp/p1n5/4p3/B3P3/5N2/PPPP1PPP/RNBQK2R b KQkq - 1 4",
    ),
    (
        "g8f6",
        "r1bqkb1r/1ppp1ppp/p1n2n2/4p3/B3P3/5N2/PPPP1PPP/RNBQK2R w KQkq - 2 5",
    ),
    (
        "e1g1",
        "r1bqkb1r/1ppp1ppp/p1n2n2/4p3/B3P3/5N2/PPPP1PPP/RNBQ1RK1 b kq - 3 5",
    ),
    (
        "f8e7",
        "r1bqk2r/1pppbppp/p1n2n2/4p3/B3P3/5N2/PPPP1PPP/RNBQ1RK1 w kq - 4 6",
    ),
    (
        "f1e1",
        "r1bqk2r/1pppbppp/p1n2n2/4p3/B3P3/5N2/PPPP1PPP/RNBQR1K1 b kq - 5 6",
    ),
    (
        "b7b5",
        "r1bqk2r/2ppbppp/p1n2n2/1p2p3/B3P3/5N2/PPPP1PPP/RNBQR1K1 w kq - 0 7",
    ),
    (
        "a4b3",
        "r1bqk2r/2ppbppp/p1n2n2/1p2p3/4P3/1B3N2/PPPP1PPP/RNBQR1K1 b kq - 1 7",
    ),
    (
        "d7d6",
        "r1bqk2r/2p1bppp/p1np1n2/1p2p3/4P3/1B3N2/PPPP1PPP/RNBQR1K1 w kq - 0 8",
    ),
    (
        "c2c3",
        "r1bqk2r/2p1bppp/p1np1n2/1p2p3/4P3/1BP2N2/PP1P1PPP/RNBQR1K1 b kq - 0 8",
    ),
    (
        "e8g8",
        "r1bq1rk1/2p1bppp/p1np1n2/1p2p3/4P3/1BP2N2/PP1P1PPP/RNBQR1K1 w - - 1 9",
    ),
    (
        "h2h3",
        "r1bq1rk1/2p1bppp/p1np1n2/1p2p3/4P3/1BP2N1P/PP1P1PP1/RNBQR1K1 b - - 0 9",
    ),
    (
        "c6a5",
        "r1bq1rk1/2p1bppp/p2p1n2/np2p3/4P3/1BP2N1P/PP1P1PP1/RNBQR1K1 w - - 1 10",
    ),
    (
        "b3c2",
        "r1bq1rk1/2p1bppp/p2p1n2/np2p3/4P3/2P2N1P/PPBP1PP1/RNBQR1K1 b - - 2 10",
    ),
    (
        "c7c5",
        "r1bq1rk1/4bppp/p2p1n2/npp1p3/4P3/2P2N1P/PPBP1PP1/RNBQR1K1 w - - 0 11",
    ),
    (
        "d2d4",
        "r1bq1rk1/4bppp/p2p1n2/npp1p3/3PP3/2P2N1P/PPB2PP1/RNBQR1K1 b - - 0 11",
    ),
    (
        "d8c7",
        "r1b2rk1/2q1bppp/p2p1n2/npp1p3/3PP3/2P2N1P/PPB2PP1/RNBQR1K1 w - - 1 12",
    ),
    (
        "b1d2",
        "r1b2rk1/2q1bppp/p2p1n2/npp1p3/3PP3/2P2N1P/PPBN1PP1/R1BQR1K1 b - - 2 12",
    ),
    (
        "c5d4",
        "r1b2rk1/2q1bppp/p2p1n2/np2p3/3pP3/2P2N1P/PPBN1PP1/R1BQR1K1 w - - 0 13",
    ),
];

/// What a scenario plays on the stand-in Lichess, or `None` if it does not use Lichess.
fn lichess_script(scenario: &str) -> Option<kchess_standin::lichess::Script> {
    use kchess_standin::lichess::Script;
    match scenario {
        "lichess-idle" | "pages-tour" => Some(Script::Idle),
        "lichess-game" => Some(Script::Game),
        "lichess-tv" => Some(Script::Tv),
        _ => None,
    }
}

/// One run of one scenario, on a profile of its own. The `lichess-*` scenarios and `pages-tour`
/// sign in to the stand-in Lichess the app's end-to-end tests use (`kchess_standin::lichess`),
/// through the core's test origin.
fn measure(binary: &Path, scenario: &str, seconds: u64, engine: &Path) -> Result<Value> {
    let profile = tempfile::tempdir().map_err(|e| format!("No temporary profile: {e}"))?;
    let out = profile.path().join("bench.json");
    let lichess =
        lichess_script(scenario).map(|script| kchess_standin::lichess::bench(script, &LINE));
    let unanswered = kchess_standin::lichess::unknown();
    let app = |bench: &str| {
        let mut command = Command::new(binary);
        if let Some(base) = &lichess {
            command
                .env("KCHESS_STORE_DEBUG", "1")
                .env("KCHESS_TEST_LICHESS_BASE", base);
        }
        command
            .env("KCHESS_USER_DATA_DIR", profile.path().join("profile"))
            .env("KCHESS_ENGINE_PATH", engine)
            .env("KCHESS_BENCH", bench);
        command
    };
    if lichess.is_some() {
        // Signed in by an earlier launch, as someone who plays on Lichess is.
        run_app(&mut app("lichess-login"), binary, SLACK)?;
    }
    let status = run_app(
        app(scenario)
            .env("KCHESS_BENCH_SECONDS", seconds.to_string())
            .env("KCHESS_BENCH_OUT", &out),
        binary,
        Duration::from_secs(seconds) + SLACK,
    )?;
    if lichess.is_some() {
        for path in kchess_standin::lichess::unknown() {
            if !unanswered.contains(&path) {
                say(&format!("  Lichess stand-in has no answer for {path}"));
            }
        }
    }
    let text = std::fs::read_to_string(&out).map_err(|e| {
        format!(
            "{} wrote no report for {scenario} ({status}): {e}",
            binary.display()
        )
    })?;
    serde_json::from_str(&text).map_err(|e| format!("An unreadable report for {scenario}: {e}"))
}

/// How long a launch may run past its scenario before it is taken for hung. Starting, signing in
/// (which gives up after 20 s) and writing the report take seconds; an app built without
/// `--features bench` never starts the scenario and would otherwise hold the run for good.
const SLACK: Duration = Duration::from_secs(120);

/// Runs the app as `command`, its output dropped, and stops it once it has run for `limit`.
fn run_app(command: &mut Command, binary: &Path, limit: Duration) -> Result<ExitStatus> {
    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("Could not start {}: {e}", binary.display()))?;
    let started = Instant::now();
    loop {
        if let Some(status) = child
            .try_wait()
            .map_err(|e| format!("Could not wait for {}: {e}", binary.display()))?
        {
            return Ok(status);
        }
        if started.elapsed() >= limit {
            child.kill().ok();
            child.wait().ok();
            return Err(format!(
                "{} was still running after {} s and was stopped. Was it built with `--features bench`?",
                binary.display(),
                limit.as_secs()
            ));
        }
        std::thread::sleep(Duration::from_millis(100).min(limit));
    }
}

fn median(mut values: Vec<f64>) -> Option<f64> {
    values.sort_by(f64::total_cmp);
    let middle = values.len() / 2;
    match values.len() {
        0 => None,
        n if n % 2 == 1 => Some(values[middle]),
        _ => Some((values[middle - 1] + values[middle]) / 2.),
    }
}

/// Each scenario's medians by build, and the first build's over the last's.
fn summary(options: &Options, results: &[Value]) -> String {
    let mut text = String::new();
    for scenario in &options.scenarios {
        text.push_str(&format!("\n{scenario}\n"));
        for metric in METRICS {
            let medians: Vec<Option<f64>> = options
                .builds
                .iter()
                .map(|(label, _)| {
                    median(
                        results
                            .iter()
                            .filter(|result| {
                                result["build"] == label.as_str()
                                    && result["report"]["scenario"] == scenario.as_str()
                            })
                            .filter_map(|result| result["report"][metric].as_f64())
                            .collect(),
                    )
                })
                .collect();
            text.push_str(&format!("  {metric:<27}"));
            text.push_str(&row(options, &medians));
        }
        page_opens(
            &mut text,
            options,
            results,
            scenario,
            "first_open_ms",
            "first",
        );
        page_opens(
            &mut text,
            options,
            results,
            scenario,
            "page_open_ms",
            "open",
        );
    }
    text
}

/// `pages-tour`'s opening of each page (`key`: the first, or again): the median of its runs',
/// by build.
fn page_opens(
    text: &mut String,
    options: &Options,
    results: &[Value],
    scenario: &str,
    key: &str,
    title: &str,
) {
    let mut pages: Vec<String> = Vec::new();
    for result in results
        .iter()
        .filter(|r| r["report"]["scenario"] == scenario)
    {
        for page in result["report"][key]
            .as_object()
            .into_iter()
            .flat_map(|pages| pages.keys())
        {
            if !pages.contains(page) {
                pages.push(page.clone());
            }
        }
    }
    for page in pages {
        text.push_str(&format!("  {title} {page:<22}"));
        let medians: Vec<Option<f64>> = options
            .builds
            .iter()
            .map(|(label, _)| {
                median(
                    results
                        .iter()
                        .filter(|r| {
                            r["build"] == label.as_str() && r["report"]["scenario"] == scenario
                        })
                        .filter_map(|r| r["report"][key][page.as_str()].as_f64())
                        .collect(),
                )
            })
            .collect();
        text.push_str(&row(options, &medians));
    }
}

/// One figure's medians, a column per build, then the first build's over the last's, and the
/// line's end.
fn row(options: &Options, medians: &[Option<f64>]) -> String {
    let mut text = String::new();
    for ((label, _), value) in options.builds.iter().zip(medians) {
        match value {
            Some(value) => text.push_str(&format!("  {label}={value:>9.3}")),
            None => text.push_str(&format!("  {label}=        -")),
        }
    }
    if let (Some(Some(first)), Some(Some(last))) = (medians.first(), medians.last())
        && medians.len() > 1
        && *last != 0.
    {
        text.push_str(&format!("  ×{:.2}", first / last));
    }
    text.push('\n');
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An app that never ends its run (one built without `--features bench` never starts the
    /// scenario) is stopped at its limit, saying what may be wrong; one that ends is waited for.
    #[cfg(unix)]
    #[test]
    fn an_app_that_never_ends_its_run_is_stopped() {
        let binary = Path::new("app");
        let started = Instant::now();
        let failure = run_app(
            Command::new("sh").args(["-c", "sleep 30"]),
            binary,
            Duration::from_millis(500),
        )
        .unwrap_err();
        assert!(failure.contains("--features bench"), "{failure}");
        assert!(started.elapsed() < Duration::from_secs(10));
        let status = run_app(
            Command::new("sh").args(["-c", "exit 3"]),
            binary,
            Duration::from_secs(60),
        )
        .unwrap();
        assert_eq!(status.code(), Some(3));
    }

    #[test]
    fn a_median_is_the_middle_run_or_the_mean_of_the_two() {
        assert_eq!(median(vec![]), None);
        assert_eq!(median(vec![3., 1., 2.]), Some(2.));
        assert_eq!(median(vec![4., 1., 3., 2.]), Some(2.5));
    }

    /// Each scenario's figures are the medians of its runs, by build, with the first build's
    /// over the last's; a figure a build never reported shows as a dash.
    #[test]
    fn the_summary_compares_the_builds_medians() {
        let options = Options {
            builds: vec![("new".into(), "a".into()), ("old".into(), "b".into())],
            runs: 3,
            seconds: 1,
            scenarios: vec!["home-idle".into()],
            budgets: false,
            out: None,
            fail_above: None,
        };
        let run = |build: &str, draws: f64| {
            json!({
                "build": build,
                "report": {"scenario": "home-idle", "draws_per_s": draws, "page_open_ms": {"play": draws}}
            })
        };
        let results = [
            run("new", 60.),
            run("new", 30.),
            run("new", 50.),
            run("old", 25.),
        ];
        let text = summary(&options, &results);
        assert!(text.starts_with("\nhome-idle\n"), "{text}");
        assert!(
            text.contains(&format!(
                "  {:<27}  new=   50.000  old=   25.000  ×2.00\n",
                "draws_per_s"
            )),
            "{text}"
        );
        assert!(
            text.contains(&format!(
                "  {:<27}  new=        -  old=        -\n",
                "latency_ms_p50"
            )),
            "{text}"
        );
        assert!(
            text.contains(&format!(
                "  open {:<22}  new=   50.000  old=   25.000  ×2.00\n",
                "play"
            )),
            "{text}"
        );
    }

    fn gated(build: &str, draw: f64, busy: f64) -> Value {
        json!({
            "build": build,
            "report": {"scenario": "analysis-stepping", "draw_ms_p50": draw, "main_thread_busy_fraction": busy}
        })
    }

    fn two_builds() -> Options {
        Options {
            builds: vec![("main".into(), "a".into()), ("base".into(), "b".into())],
            runs: 1,
            seconds: 1,
            scenarios: vec!["analysis-stepping".into()],
            out: None,
            fail_above: Some(2.),
            budgets: false,
        }
    }

    #[test]
    fn a_launch_or_a_move_over_its_budget_fails() {
        let options = Options {
            scenarios: vec!["local-move".into()],
            budgets: true,
            ..two_builds()
        };
        let run = |window: f64, ready: f64, input: f64| {
            json!({
                "build": "main",
                "report": {"scenario": "local-move", "launch_window_ms": window,
                    "launch_ready_ms": ready, "input_to_frame_ms_p95": input}
            })
        };
        assert!(within_budgets(&options, &[run(120., 900., 18.)]).is_ok());
        assert_eq!(
            over_budget(&options, &[run(800., 900., 70.)]),
            [
                "local-move launch_window_ms: 800.0 ms, over its 500 ms",
                "local-move input_to_frame_ms_p95: 70.0 ms, over its 50 ms",
            ]
        );
        let unasked = Options {
            budgets: false,
            ..options
        };
        assert!(within_budgets(&unasked, &[run(800., 9000., 70.)]).is_ok());
    }

    /// #211 on CI's terms: the analysis board's frames went from 1.4 to 9 ms and its main thread
    /// from 17% to 91% busy.
    #[test]
    fn the_gate_fails_on_the_voice_bar_regression() {
        let results = [gated("main", 9.15, 0.91), gated("base", 1.38, 0.17)];
        assert_eq!(
            regressions(&two_builds(), &results, 2.),
            [
                "analysis-stepping draw_ms_p50: 9.150 against 1.380 (×6.63)",
                "analysis-stepping main_thread_busy_fraction: 0.910 against 0.170 (×5.35)",
            ]
        );
    }

    /// Faster, a little slower, or twice as slow by less than the least rise: no regression.
    #[test]
    fn the_gate_passes_noise_and_gains() {
        for (draw, busy) in [(0.9, 0.1), (1.38, 0.17), (2.7, 0.33), (0.6, 0.08)] {
            let results = [gated("main", draw, busy), gated("base", 1.38, 0.17)];
            assert!(
                regressions(&two_builds(), &results, 2.).is_empty(),
                "{draw} {busy}"
            );
        }
        // Small frames that doubled: under the least rise.
        let results = [gated("main", 0.9, 0.05), gated("base", 0.3, 0.02)];
        assert!(regressions(&two_builds(), &results, 2.).is_empty());
        // Over the ratio by more than the least rise in only one figure.
        let results = [gated("main", 2.5, 0.2), gated("base", 1., 0.15)];
        assert_eq!(
            regressions(&two_builds(), &results, 2.),
            ["analysis-stepping draw_ms_p50: 2.500 against 1.000 (×2.50)"]
        );
        // Exactly at the ratio is not over it.
        let results = [gated("main", 4., 0.2), gated("base", 2., 0.15)];
        assert!(regressions(&two_builds(), &results, 2.).is_empty());
        // Exactly the least rise over is not more than it.
        let results = [gated("main", 1.5, 0.15), gated("base", 0.5, 0.05)];
        assert!(regressions(&two_builds(), &results, 2.).is_empty());
    }

    #[test]
    fn the_gate_fails_only_when_asked() {
        let slower = [gated("main", 9.15, 0.91), gated("base", 1.38, 0.17)];
        let same = [gated("main", 1.38, 0.17), gated("base", 1.38, 0.17)];
        let error = gate(&two_builds(), &slower).unwrap_err();
        assert!(
            error.starts_with(
                "Frames cost more on main than on base:\n  analysis-stepping draw_ms_p50"
            ),
            "{error}"
        );
        assert!(gate(&two_builds(), &same).is_ok());
        let unasked = Options {
            fail_above: None,
            ..two_builds()
        };
        assert!(gate(&unasked, &slower).is_ok());
    }

    /// What a GitHub macOS runner reports: no frames, so times of 0 on both builds.
    #[test]
    fn the_gate_fails_a_scenario_that_drew_no_frames() {
        let idle = |build: &str, draws: f64| {
            json!({
                "build": build,
                "report": {"scenario": "analysis-stepping", "draws_per_s": draws,
                    "draw_ms_p50": 0., "main_thread_busy_fraction": 0.002}
            })
        };
        assert_eq!(
            regressions(&two_builds(), &[idle("main", 0.), idle("base", 0.)], 2.),
            [
                "analysis-stepping: drew no frames on main",
                "analysis-stepping: drew no frames on base",
            ]
        );
        assert_eq!(
            regressions(&two_builds(), &[idle("main", 0.), idle("base", 120.)], 2.),
            ["analysis-stepping: drew no frames on main"]
        );
        assert!(
            regressions(&two_builds(), &[idle("main", 120.), idle("base", 0.5)], 2.).is_empty()
        );
    }

    #[test]
    fn the_gate_fails_a_scenario_that_measured_nothing() {
        let results = [gated("base", 1.38, 0.17)];
        assert_eq!(
            regressions(&two_builds(), &results, 2.),
            [
                "analysis-stepping draw_ms_p50: not measured on both builds",
                "analysis-stepping main_thread_busy_fraction: not measured on both builds",
            ]
        );
    }

    #[test]
    fn the_gate_takes_a_ratio_over_one() {
        let args = |ratio: &str| ["--build", "a=b", "--fail-above", ratio].map(str::to_string);
        assert_eq!(options(&args("2.5")).unwrap().fail_above, Some(2.5));
        assert!(options(&args("1")).is_err());
        assert!(options(&args("fast")).is_err());
        assert_eq!(
            options(&["--build".into(), "a=b".into()])
                .unwrap()
                .fail_above,
            None
        );
    }
}

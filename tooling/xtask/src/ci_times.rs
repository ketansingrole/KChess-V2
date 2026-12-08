//! `cargo xtask ci-times [--days <n>]`: how long CI took over the last n days (7), job by job, the
//! tests that failed on main or on more than one branch, and those that failed and then passed on
//! the same commit. The weekly CI times workflow writes it to its run's summary, so a slower job or
//! a new flaky test shows within a week.

use std::collections::BTreeMap;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::util::{Result, output, repository, say};

/// Asks GitHub through `gh` with these arguments; the tests answer it themselves.
type Gh<'a> = &'a (dyn Fn(&[&str]) -> Result<String> + Sync);

/// How many reads are asked of GitHub at once. A read waits on GitHub one to four seconds, so a
/// week of 887 CI runs read one at a time outlasted the workflow's 35 minutes on 2026-12-07.
const READS_AT_ONCE: usize = 8;

/// `gh`'s answer to each of `requests`, in their order, `READS_AT_ONCE` asked at a time.
fn answers(gh: Gh, requests: &[Vec<String>]) -> Vec<Result<String>> {
    let next = std::sync::atomic::AtomicUsize::new(0);
    let answers: Vec<std::sync::Mutex<Option<Result<String>>>> = requests
        .iter()
        .map(|_| std::sync::Mutex::new(None))
        .collect();
    std::thread::scope(|scope| {
        for _ in 0..READS_AT_ONCE.min(requests.len()) {
            scope.spawn(|| {
                loop {
                    let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    let Some(request) = requests.get(i) else {
                        break;
                    };
                    let args: Vec<&str> = request.iter().map(String::as_str).collect();
                    *answers[i].lock().unwrap_or_else(|e| e.into_inner()) = Some(gh(&args));
                }
            });
        }
    });
    answers
        .into_iter()
        .map(|answer| {
            answer
                .into_inner()
                .unwrap_or_else(|e| e.into_inner())
                .unwrap_or_else(|| Err("No answer was read.".into()))
        })
        .collect()
}

/// The completed CI runs, one per line: id, event, branch, commit, conclusion, created (Unix
/// seconds).
const RUNS: &str = r#".workflow_runs[] | select(.status == "completed") | [.id, .event, .head_branch, .head_sha, .conclusion, (.created_at | fromdate)] | @tsv"#;

/// A run's jobs over all its attempts, one per line: id, attempt, name, conclusion, started and
/// completed (Unix seconds).
const JOBS: &str = r#".jobs[] | select(.started_at and .completed_at) | [.id, .run_attempt, .name, .conclusion, (.started_at | fromdate), (.completed_at | fromdate)] | @tsv"#;

pub fn run(args: &[String]) -> Result {
    let days = days(args)?;
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|cause| cause.to_string())?
        .as_secs();
    let ask = |args: &[&str]| output("gh", args);
    let pause = |attempt| std::thread::sleep(pause_before(attempt));
    print!(
        "{}",
        report_for(days, now, &|args| read_again_on_server_error(
            &ask, &pause, args
        ))?
    );
    Ok(())
}

/// How many times a read is asked in all while GitHub answers it with a server error.
const READS: u32 = 3;

/// Asks `gh` again, after a pause, while GitHub answers a server error (HTTP 5xx): every call this
/// report makes only reads, so asking again changes nothing. GitHub answered 502 to one of a
/// week's hundreds of reads on 2026-11-16, and the whole report failed. Any other error is final.
fn read_again_on_server_error(gh: Gh, pause: &dyn Fn(u32), args: &[&str]) -> Result<String> {
    let mut answer = gh(args);
    // Bounded by its attempts, whatever the answers: never a loop that waits on GitHub forever.
    for attempt in 1..READS {
        match &answer {
            Err(error) if server_error(error) => {
                say(&format!(
                    "GitHub answered a server error; asking again: {error}"
                ));
                pause(attempt);
                answer = gh(args);
            }
            _ => break,
        }
    }
    answer
}

/// The pause before asking a read again for the `attempt`th time: ten seconds more each time.
fn pause_before(attempt: u32) -> std::time::Duration {
    std::time::Duration::from_secs(10 * u64::from(attempt))
}

/// `gh`'s report of an HTTP 5xx answer ("gh: Server Error (HTTP 502)").
fn server_error(error: &str) -> bool {
    error
        .split("(HTTP ")
        .skip(1)
        .any(|rest| rest.len() >= 4 && rest.starts_with('5') && rest.as_bytes()[3] == b')')
}

fn days(args: &[String]) -> Result<u64> {
    match args {
        [] => Ok(7),
        [flag, n] if flag == "--days" => n
            .parse()
            .ok()
            .filter(|days| *days > 0)
            .ok_or_else(|| format!("--days needs a number of days, not {n}.")),
        _ => Err("ci-times takes only --days <n>.".into()),
    }
}

/// The report of the `days` before `now` (Unix seconds), from what `gh` answers.
fn report_for(days: u64, now: u64, gh: Gh) -> Result<String> {
    let since = date(now.saturating_sub(days * 86_400));
    let repo = repository();
    say(&format!("Reading CI's runs since {since}…"));
    let runs = parse_runs(&gh(&[
        "api",
        "--paginate",
        &format!("repos/{repo}/actions/workflows/ci.yml/runs?per_page=100&created=>={since}"),
        "--jq",
        RUNS,
    ])?);
    let (runs, jobs, unread) = read_jobs(&repo, runs, gh)?;
    // Every failed job's log: a flaky test is mostly met by a new push, not by running the same
    // commit again (2026-11-13 to 11-20: 22 failed runs, none run again, and "no flaky test").
    let failed_jobs: Vec<&Job> = jobs
        .iter()
        .filter(|job| job.conclusion == "failure" && job.name != "ci-passed")
        .collect();
    let requests: Vec<Vec<String>> = failed_jobs
        .iter()
        .map(|job| {
            vec![
                "api".into(),
                "--allow-escape-sequences".into(),
                format!("repos/{repo}/actions/jobs/{}/logs", job.id),
            ]
        })
        .collect();
    // A log GitHub no longer keeps names no test; the job still counts.
    let failed: Vec<(Job, Vec<String>)> = failed_jobs
        .into_iter()
        .zip(answers(gh, &requests))
        .map(|(job, log)| (job.clone(), failed_tests(&log.unwrap_or_default())))
        .collect();
    let flaky_ids: Vec<u64> = flaky_failures(&runs, &jobs)
        .iter()
        .map(|job| job.id)
        .collect();
    let flaky: Vec<(Job, Vec<String>)> = failed
        .iter()
        .filter(|(job, _)| flaky_ids.contains(&job.id))
        .cloned()
        .collect();
    let mut out = report(days, &since, &repo, &runs, &jobs, &failed, &flaky);
    out += &unread_note(&repo, &unread);
    Ok(out)
}

/// Each run's jobs, with the runs whose jobs were read and the ids of those GitHub kept answering
/// with a server error. GitHub has spells of answering 502 to a share of reads, minutes long: on
/// 2026-12-07 one run's three reads in a row did, and the whole week's report failed with them
/// (#938), while minutes later 80 reads in a row were answered. Such a run is left out and named;
/// any other error, or no run read at all, still fails the report.
fn read_jobs(repo: &str, runs: Vec<Run>, gh: Gh) -> Result<(Vec<Run>, Vec<Job>, Vec<u64>)> {
    let (mut read, mut jobs, mut unread) = (Vec::new(), Vec::new(), Vec::new());
    let mut last_error = None;
    let requests: Vec<Vec<String>> = runs
        .iter()
        .map(|run| {
            vec![
                "api".into(),
                "--paginate".into(),
                format!(
                    "repos/{repo}/actions/runs/{}/jobs?per_page=100&filter=all",
                    run.id
                ),
                "--jq".into(),
                JOBS.into(),
            ]
        })
        .collect();
    for (run, answer) in runs.into_iter().zip(answers(gh, &requests)) {
        match answer {
            Ok(tsv) => {
                jobs.extend(parse_jobs(run.id, &tsv));
                read.push(run);
            }
            Err(error) if server_error(&error) => {
                unread.push(run.id);
                last_error = Some(error);
            }
            Err(error) => return Err(error),
        }
    }
    match last_error {
        Some(error) if read.is_empty() => Err(error),
        _ => Ok((read, jobs, unread)),
    }
}

/// The runs left out because GitHub answered their jobs with a server error, or nothing.
fn unread_note(repo: &str, unread: &[u64]) -> String {
    if unread.is_empty() {
        return String::new();
    }
    let links: Vec<String> = unread
        .iter()
        .map(|id| format!("[run {id}](https://github.com/{repo}/actions/runs/{id})"))
        .collect();
    format!(
        "\nLeft out, as GitHub answered their jobs with a server error: {}.\n",
        links.join(", ")
    )
}

#[derive(Debug, Clone, PartialEq)]
struct Run {
    id: u64,
    event: String,
    branch: String,
    sha: String,
    conclusion: String,
    created: u64,
}

#[derive(Debug, Clone, PartialEq)]
struct Job {
    id: u64,
    run: u64,
    attempt: u32,
    name: String,
    conclusion: String,
    started: u64,
    completed: u64,
}

impl Job {
    fn minutes(&self) -> f64 {
        self.completed.saturating_sub(self.started) as f64 / 60.0
    }

    /// Ran to a result: neither skipped nor cancelled.
    fn finished(&self) -> bool {
        matches!(self.conclusion.as_str(), "success" | "failure")
    }
}

fn parse_runs(tsv: &str) -> Vec<Run> {
    tsv.lines()
        .filter_map(|line| match line.split('\t').collect::<Vec<_>>()[..] {
            [id, event, branch, sha, conclusion, created] => Some(Run {
                id: id.parse().ok()?,
                event: event.into(),
                branch: branch.into(),
                sha: sha.into(),
                conclusion: conclusion.into(),
                created: created.parse().ok()?,
            }),
            _ => None,
        })
        .collect()
}

fn parse_jobs(run: u64, tsv: &str) -> Vec<Job> {
    tsv.lines()
        .filter_map(|line| match line.split('\t').collect::<Vec<_>>()[..] {
            [id, attempt, name, conclusion, started, completed] => Some(Job {
                id: id.parse().ok()?,
                run,
                attempt: attempt.parse().ok()?,
                name: name.into(),
                conclusion: conclusion.into(),
                started: started.parse().ok()?,
                completed: completed.parse().ok()?,
            }),
            _ => None,
        })
        .collect()
}

/// A matrix job under its job's name and platform: `fuzz (3)` is `fuzz`, and
/// `headless (windows-latest, -p kchess-cli …)` is `headless (windows-latest)`.
fn normalize(name: &str) -> String {
    let Some((job, rest)) = name.split_once(" (") else {
        return name.to_string();
    };
    let inner = rest.strip_suffix(')').unwrap_or(rest);
    if inner.chars().all(|c| c.is_ascii_digit()) {
        return job.to_string();
    }
    let platform = inner.split(", ").next().unwrap_or(inner);
    format!("{job} ({platform})")
}

/// The jobs that failed on a commit where the same job, by its full name, also passed: in a
/// later attempt of the run, or in another run of that commit.
fn flaky_failures(runs: &[Run], jobs: &[Job]) -> Vec<Job> {
    let sha: BTreeMap<u64, &str> = runs.iter().map(|run| (run.id, run.sha.as_str())).collect();
    let mut by_job: BTreeMap<(&str, &str), (bool, Vec<&Job>)> = BTreeMap::new();
    // `ci-passed` fails whenever another job does, and passes once they all do.
    for job in jobs
        .iter()
        .filter(|job| job.finished() && job.name != "ci-passed")
    {
        let Some(commit) = sha.get(&job.run) else {
            continue;
        };
        let entry = by_job.entry((commit, job.name.as_str())).or_default();
        if job.conclusion == "success" {
            entry.0 = true;
        } else {
            entry.1.push(job);
        }
    }
    by_job
        .into_values()
        .filter(|(passed, _)| *passed)
        .flat_map(|(_, failed)| failed.into_iter().cloned())
        .collect()
}

/// A test that failed in more than one place: how many times, on how many branches, whether on
/// main, and the newest run it failed in.
#[derive(Debug, PartialEq)]
struct Recurring {
    name: String,
    times: usize,
    branches: usize,
    on_main: bool,
    last_run: u64,
}

/// The tests of `failed` (each failed job with the tests its log names) that failed on main, which
/// every change reaches only after passing them in its pull request, or on two branches or more:
/// most likely flaky, though no run of one commit both failed and passed them. Most first.
fn recurring_failures(runs: &[Run], failed: &[(Job, Vec<String>)]) -> Vec<Recurring> {
    let by_id: BTreeMap<u64, &Run> = runs.iter().map(|run| (run.id, run)).collect();
    let mut tests: BTreeMap<&str, (usize, Vec<&str>, bool, u64)> = BTreeMap::new();
    for (job, names) in failed {
        let Some(run) = by_id.get(&job.run) else {
            continue;
        };
        let on_main = run.branch == "main" && run.event != "pull_request";
        for name in names {
            let entry = tests.entry(name).or_default();
            entry.0 += 1;
            if !entry.1.contains(&run.branch.as_str()) {
                entry.1.push(&run.branch);
            }
            entry.2 |= on_main;
            entry.3 = entry.3.max(job.run);
        }
    }
    let mut recurring: Vec<Recurring> = tests
        .into_iter()
        .filter(|(_, (_, branches, on_main, _))| *on_main || branches.len() > 1)
        .map(|(name, (times, branches, on_main, last_run))| Recurring {
            name: name.to_string(),
            times,
            branches: branches.len(),
            on_main,
            last_run,
        })
        .collect();
    recurring.sort_by(|a, b| b.times.cmp(&a.times).then(a.name.cmp(&b.name)));
    recurring
}

/// The tests a job's log reports failed, each once: nextest's `FAIL [` and `TIMEOUT [` lines, or
/// where nextest did not run, `cargo test`'s `test … ... FAILED`. nextest's output also carries the
/// failed test's own `cargo test` lines, under a shorter name.
fn failed_tests(log: &str) -> Vec<String> {
    let mut nextest: Vec<String> = Vec::new();
    let mut libtest: Vec<String> = Vec::new();
    for line in log.lines().map(strip_escapes) {
        let (tests, name) = if let Some(at) = line.find("FAIL [").or_else(|| line.find("TIMEOUT ["))
        {
            let name = line[at..].split_once("] ").map(|(_, rest)| {
                let rest = rest.trim();
                // nextest numbers each test: `( 687/1109) crate::binary name`.
                match rest.strip_prefix('(') {
                    Some(numbered) => numbered.split_once(") ").map_or(rest, |(_, name)| name),
                    None => rest,
                }
                .trim()
                .to_string()
            });
            (&mut nextest, name)
        } else {
            let name = line
                .trim_end()
                .strip_suffix(" ... FAILED")
                .and_then(|head| head.split_once("test ").map(|(_, name)| name.to_string()));
            (&mut libtest, name)
        };
        if let Some(name) = name.filter(|name| !name.is_empty())
            && !tests.contains(&name)
        {
            tests.push(name);
        }
    }
    if nextest.is_empty() { libtest } else { nextest }
}

/// A log line without its terminal colours (`ESC [ … m`).
fn strip_escapes(line: &str) -> String {
    let mut plain = String::with_capacity(line.len());
    let mut chars = line.chars();
    while let Some(c) = chars.next() {
        if c == '\u{1b}' {
            for c in chars.by_ref() {
                if c.is_ascii_alphabetic() {
                    break;
                }
            }
        } else {
            plain.push(c);
        }
    }
    plain
}

/// The value below which `share` of the `sorted` values fall (nearest rank).
fn percentile(sorted: &[f64], share: f64) -> f64 {
    if sorted.is_empty() {
        return 0.0;
    }
    let rank = (share * sorted.len() as f64).ceil() as usize;
    sorted[rank.clamp(1, sorted.len()) - 1]
}

fn row(label: &str, mut minutes: Vec<f64>, extra: &str) -> String {
    minutes.sort_by(f64::total_cmp);
    format!(
        "| {label} | {}{extra} | {:.1} min | {:.1} min | {:.1} min |\n",
        minutes.len(),
        percentile(&minutes, 0.5),
        percentile(&minutes, 0.9),
        minutes.last().copied().unwrap_or(0.0),
    )
}

/// The Markdown report.
fn report(
    days: u64,
    since: &str,
    repo: &str,
    runs: &[Run],
    jobs: &[Job],
    failed: &[(Job, Vec<String>)],
    flaky: &[(Job, Vec<String>)],
) -> String {
    let mut out = format!("## CI times: the last {days} days (since {since})\n\n");
    out += &run_times(runs, jobs);
    out += &job_times(jobs);
    out += &recurring_table(repo, runs, failed);
    out += &flaky_tables(repo, flaky);
    out
}

/// A run's own time: from its creation to its first attempt's last job, for the runs no newer
/// push cancelled.
fn run_times(runs: &[Run], jobs: &[Job]) -> String {
    let mut out =
        "| Runs | Count | Median | 90% within | Slowest |\n|---|---|---|---|---|\n".to_string();
    for (event, label) in [
        ("pull_request", "Pull requests"),
        ("push", "Pushes to main"),
        ("schedule", "Nightly"),
    ] {
        let minutes: Vec<f64> = runs
            .iter()
            .filter(|run| run.event == event && run.conclusion != "cancelled")
            .filter_map(|run| {
                let first: Vec<&Job> = jobs
                    .iter()
                    .filter(|job| job.run == run.id && job.attempt == 1)
                    .collect();
                // A run whose first attempt was cancelled took no full time to measure; one with
                // no jobs has no last job either.
                if first.iter().any(|job| job.conclusion == "cancelled") {
                    return None;
                }
                let end = first.iter().map(|job| job.completed).max()?;
                Some(end.saturating_sub(run.created) as f64 / 60.0)
            })
            .collect();
        if !minutes.is_empty() {
            out += &row(label, minutes, "");
        }
    }
    out
}

/// Each job's times, slowest first by the time 90% of its runs finish within.
fn job_times(jobs: &[Job]) -> String {
    let mut by_name: BTreeMap<String, (Vec<f64>, usize)> = BTreeMap::new();
    for job in jobs.iter().filter(|job| job.finished()) {
        let entry = by_name.entry(normalize(&job.name)).or_default();
        entry.0.push(job.minutes());
        entry.1 += usize::from(job.conclusion == "failure");
    }
    let mut names: Vec<(String, (Vec<f64>, usize))> = by_name.into_iter().collect();
    names.sort_by(|a, b| {
        let p90 = |minutes: &[f64]| {
            let mut sorted = minutes.to_vec();
            sorted.sort_by(f64::total_cmp);
            percentile(&sorted, 0.9)
        };
        p90(&b.1.0).total_cmp(&p90(&a.1.0))
    });
    let mut out = "\n### Jobs, slowest first\n\n| Job | Runs | Median | 90% within | Slowest |\n|---|---|---|---|---|\n".to_string();
    for (name, (minutes, failed)) in names {
        let extra = if failed > 0 {
            format!(" ({failed} failed)")
        } else {
            String::new()
        };
        out += &row(&name, minutes, &extra);
    }
    out
}

/// The tests that failed on main or on more than one branch.
fn recurring_table(repo: &str, runs: &[Run], failed: &[(Job, Vec<String>)]) -> String {
    let mut out = "\n### Tests that failed in more than one place\n\n".to_string();
    let recurring = recurring_failures(runs, failed);
    if recurring.is_empty() {
        out += "None: no test failed on main or on more than one branch.\n";
        return out;
    }
    out += "Failed on main, which each change reached passing them, or on more than one \
            branch: most likely flaky.\n\n\
            | Test | Times | Branches | On main | Last failed in |\n|---|---|---|---|---|\n";
    for test in recurring {
        out += &format!(
            "| `{}` | {} | {} | {} | [run {run}](https://github.com/{repo}/actions/runs/{run}) |\n",
            test.name,
            test.times,
            test.branches,
            if test.on_main { "yes" } else { "no" },
            run = test.last_run,
        );
    }
    out
}

/// The tests, and the jobs naming none, that failed and then passed on the same commit.
fn flaky_tables(repo: &str, flaky: &[(Job, Vec<String>)]) -> String {
    let mut out = "\n### Flaky tests\n\n".to_string();
    if flaky.is_empty() {
        out += "None: no job failed and then passed on the same commit.\n";
        return out;
    }
    let mut tests: BTreeMap<&str, (usize, u64)> = BTreeMap::new();
    let mut unnamed: BTreeMap<String, Vec<&Job>> = BTreeMap::new();
    for (job, names) in flaky {
        if names.is_empty() {
            unnamed.entry(normalize(&job.name)).or_default().push(job);
        }
        for name in names {
            let entry = tests.entry(name).or_insert((0, job.run));
            entry.0 += 1;
            entry.1 = entry.1.max(job.run);
        }
    }
    out += "Failed, then passed on the same commit.\n\n";
    if !tests.is_empty() {
        let mut tests: Vec<_> = tests.into_iter().collect();
        tests.sort_by(|a, b| b.1.0.cmp(&a.1.0).then(a.0.cmp(b.0)));
        out += "| Test | Times | Last failed in |\n|---|---|---|\n";
        for (name, (times, run)) in tests {
            out += &format!(
                "| `{name}` | {times} | [run {run}](https://github.com/{repo}/actions/runs/{run}) |\n"
            );
        }
    }
    if !unnamed.is_empty() {
        // Linked job by job: their logs are what tell why they failed.
        out += "\nJobs that failed, then passed, with no failed test in their log:\n\n";
        for (name, jobs) in unnamed {
            let links: Vec<String> = jobs
                .iter()
                .map(|job| {
                    format!(
                        "[job {}](https://github.com/{repo}/actions/runs/{}/job/{})",
                        job.id, job.run, job.id
                    )
                })
                .collect();
            out += &format!("- {name} ×{}: {}\n", jobs.len(), links.join(", "));
        }
    }
    out
}

/// `YYYY-MM-DD` of a Unix time in seconds (UTC).
fn date(seconds: u64) -> String {
    let (year, month, day) = crate::util::civil_date(seconds as i64);
    format!("{year:04}-{month:02}-{day:02}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    #[test]
    fn a_read_github_failed_with_a_server_error_is_asked_again() {
        let asked = Mutex::new(0);
        let pauses = Mutex::new(Vec::new());
        let gh = |args: &[&str]| {
            assert_eq!(args, ["api", "x"]);
            *asked.lock().unwrap() += 1;
            if *asked.lock().unwrap() < 3 {
                Err("gh api x failed: gh: Server Error (HTTP 502)".to_string())
            } else {
                Ok("answer".to_string())
            }
        };
        let pause = |attempt| pauses.lock().unwrap().push(attempt);
        assert_eq!(
            read_again_on_server_error(&gh, &pause, &["api", "x"]).unwrap(),
            "answer"
        );
        assert_eq!(*asked.lock().unwrap(), 3);
        assert_eq!(*pauses.lock().unwrap(), [1, 2]);
    }

    #[test]
    fn a_read_is_asked_three_times_at_most() {
        let asked = Mutex::new(0);
        let gh = |_: &[&str]| {
            *asked.lock().unwrap() += 1;
            Err("gh: Server Error (HTTP 503)".to_string())
        };
        let error = read_again_on_server_error(&gh, &|_| {}, &["api"]).unwrap_err();
        assert_eq!(error, "gh: Server Error (HTTP 503)");
        assert_eq!(*asked.lock().unwrap(), 3);
    }

    #[test]
    fn any_other_failure_is_final() {
        let asked = Mutex::new(0);
        let gh = |_: &[&str]| {
            *asked.lock().unwrap() += 1;
            Err("gh: Not Found (HTTP 404)".to_string())
        };
        assert!(read_again_on_server_error(&gh, &|_| {}, &["api"]).is_err());
        assert_eq!(*asked.lock().unwrap(), 1);
    }

    #[test]
    fn each_read_again_waits_ten_seconds_longer() {
        assert_eq!(pause_before(1).as_secs(), 10);
        assert_eq!(pause_before(2).as_secs(), 20);
    }

    #[test]
    fn only_an_http_5xx_is_a_server_error() {
        assert!(server_error("gh: Server Error (HTTP 502)"));
        assert!(server_error("x (HTTP 500)"));
        assert!(!server_error("gh: Not Found (HTTP 404)"));
        assert!(!server_error("gh: (HTTP 5)"));
        assert!(!server_error("gh: (HTTP 5000)"));
        assert!(!server_error("could not connect"));
    }

    fn job(id: u64, run: u64, attempt: u32, name: &str, conclusion: &str, minutes: u64) -> Job {
        Job {
            id,
            run,
            attempt,
            name: name.into(),
            conclusion: conclusion.into(),
            started: 1_000,
            completed: 1_000 + minutes * 60,
        }
    }

    fn run(id: u64, event: &str, sha: &str) -> Run {
        Run {
            id,
            event: event.into(),
            branch: if event == "pull_request" {
                format!("branch-{sha}")
            } else {
                "main".into()
            },
            sha: sha.into(),
            conclusion: "success".into(),
            created: 1_000,
        }
    }

    #[test]
    fn days_default_to_a_week_and_refuse_anything_else() {
        assert_eq!(days(&[]), Ok(7));
        assert_eq!(days(&["--days".into(), "30".into()]), Ok(30));
        assert!(days(&["--days".into(), "0".into()]).is_err());
        assert!(days(&["--days".into(), "week".into()]).is_err());
        assert!(days(&["--weeks".into(), "2".into()]).is_err());
    }

    #[test]
    fn dates_are_utc_days() {
        assert_eq!(date(0), "1970-01-01");
        assert_eq!(date(951_782_400), "2000-02-29");
        assert_eq!(date(1_793_750_400 + 86_399), "2026-11-04");
        // The century and 400-year leap rules.
        assert_eq!(date(4_107_456_000), "2100-02-28");
        assert_eq!(date(4_107_542_400), "2100-03-01");
        assert_eq!(date(13_574_563_200), "2400-02-29");
        assert_eq!(date(13_574_649_600), "2400-03-01");
    }

    #[test]
    fn matrix_jobs_count_as_their_job_and_platform() {
        assert_eq!(normalize("fuzz (3)"), "fuzz");
        assert_eq!(
            normalize("headless (windows-latest, -p kchess-cli -p xtask)"),
            "headless (windows-latest)"
        );
        assert_eq!(normalize("gpui (macos-latest)"), "gpui (macos-latest)");
        assert_eq!(normalize("snap / build"), "snap / build");
    }

    #[test]
    fn percentiles_take_the_nearest_rank() {
        let minutes = [1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0, 9.0, 10.0];
        assert_eq!(percentile(&minutes, 0.5), 5.0);
        assert_eq!(percentile(&minutes, 0.9), 9.0);
        assert_eq!(percentile(&minutes, 1.0), 10.0);
        assert_eq!(percentile(&[4.0], 0.9), 4.0);
        assert_eq!(percentile(&[], 0.5), 0.0);
    }

    #[test]
    fn runs_and_jobs_are_read_from_the_tsv_lines() {
        assert_eq!(
            parse_runs("7\tpull_request\tfix-it\tabc\tsuccess\t100\nbroken line\n"),
            [Run {
                id: 7,
                event: "pull_request".into(),
                branch: "fix-it".into(),
                sha: "abc".into(),
                conclusion: "success".into(),
                created: 100,
            }]
        );
        assert_eq!(
            parse_jobs(7, "9\t2\tcheck\tfailure\t100\t160\n9\tx\tcheck\n"),
            [Job {
                id: 9,
                run: 7,
                attempt: 2,
                name: "check".into(),
                conclusion: "failure".into(),
                started: 100,
                completed: 160,
            }]
        );
    }

    #[test]
    fn a_job_is_flaky_when_it_failed_and_passed_on_one_commit() {
        let runs = [
            run(1, "pull_request", "a"),
            run(2, "pull_request", "a"),
            run(3, "pull_request", "b"),
        ];
        let jobs = [
            // Failed, then passed when the run was re-run: flaky.
            job(10, 1, 1, "gpui (windows-latest)", "failure", 9),
            job(11, 1, 2, "gpui (windows-latest)", "success", 9),
            // Failed in one run of the commit and passed in another: flaky.
            job(12, 1, 1, "check", "failure", 5),
            job(13, 2, 1, "check", "success", 5),
            // Another shard passing proves nothing about this one.
            job(14, 1, 1, "fuzz (0)", "failure", 3),
            job(15, 1, 1, "fuzz (1)", "success", 3),
            // Failed on another commit only: a real failure.
            job(16, 3, 1, "gpui (windows-latest)", "failure", 9),
            // `ci-passed` only follows the other jobs.
            job(19, 1, 1, "ci-passed", "failure", 0),
            job(20, 1, 2, "ci-passed", "success", 0),
            // Cancelled is no result.
            job(17, 3, 1, "check", "cancelled", 1),
            job(18, 3, 2, "check", "success", 5),
        ];
        let ids: Vec<u64> = flaky_failures(&runs, &jobs)
            .iter()
            .map(|job| job.id)
            .collect();
        assert_eq!(ids, [12, 10]);
    }

    #[test]
    fn a_test_that_failed_on_main_or_on_two_branches_recurs() {
        let runs = [
            run(1, "pull_request", "a"),
            run(2, "pull_request", "a"),
            run(3, "pull_request", "b"),
            run(4, "push", "c"),
            Run {
                branch: "main".into(),
                ..run(5, "pull_request", "d")
            },
        ];
        let failed = |id, run, names: &[&str]| {
            (
                job(id, run, 1, "check", "failure", 5),
                names
                    .iter()
                    .map(|name| name.to_string())
                    .collect::<Vec<_>>(),
            )
        };
        let failed = [
            // Twice on one branch: a real failure until fixed.
            failed(10, 1, &["one_branch", "two_branches"]),
            failed(11, 2, &["one_branch"]),
            // Then on another branch too.
            failed(12, 3, &["two_branches"]),
            // On a push to main.
            failed(13, 4, &["on_main"]),
            // A pull request from a branch named main is no push to it.
            failed(14, 5, &["main_named_branch"]),
            // A job of a run outside the report counts nowhere.
            failed(15, 9, &["unknown_run"]),
        ];
        assert_eq!(
            recurring_failures(&runs, &failed),
            [
                Recurring {
                    name: "two_branches".into(),
                    times: 2,
                    branches: 2,
                    on_main: false,
                    last_run: 3,
                },
                Recurring {
                    name: "on_main".into(),
                    times: 1,
                    branches: 1,
                    on_main: true,
                    last_run: 4,
                },
            ]
        );
        let text = report(7, "d", "o/r", &runs, &[], &failed, &[]);
        let table = text.find(
            "| `two_branches` | 2 | 2 | no | [run 3](https://github.com/o/r/actions/runs/3) |",
        );
        let main = text
            .find("| `on_main` | 1 | 1 | yes | [run 4](https://github.com/o/r/actions/runs/4) |");
        assert!(table.is_some() && main.is_some() && table < main, "{text}");
        assert!(
            text.contains("None: no job failed and then passed"),
            "{text}"
        );
        let quiet = report(7, "d", "o/r", &runs, &[], &failed[..2], &[]);
        assert!(
            quiet.contains("None: no test failed on main or on more than one branch."),
            "{quiet}"
        );
    }

    #[test]
    fn failed_tests_are_named_once_from_nextest_and_cargo_test_logs() {
        let log = "\
2026-11-10T00:00:40Z \u{1b}[31;1m        FAIL\u{1b}[0m [   4.500s] ( 687/1109) kchess-core::explorer_shutdown close_cancels
2026-11-10T00:01:01Z         FAIL [   4.500s] ( 687/1109) kchess-core::explorer_shutdown close_cancels
2026-11-10T00:01:01Z     test close_cancels ... FAILED
2026-11-10T00:01:02Z      TIMEOUT [  60.001s] kchess-cli::cli hangs
";
        assert_eq!(
            failed_tests(log),
            [
                "kchess-core::explorer_shutdown close_cancels",
                "kchess-cli::cli hangs"
            ]
        );
        let log = "\
2026-11-10T00:01:03Z test e2e::practice::a_game_opened_for_guessing ... FAILED
2026-11-10T00:01:04Z test e2e::practice::passes ... ok
2026-11-10T00:01:05Z test e2e::practice::a_game_opened_for_guessing ... FAILED
2026-11-10T00:01:06Z test result: FAILED. 1 passed; 1 failed
";
        assert_eq!(
            failed_tests(log),
            ["e2e::practice::a_game_opened_for_guessing"]
        );
        assert!(failed_tests("FAIL [ 1s]").is_empty());
    }

    #[test]
    fn the_report_ranks_jobs_and_names_flaky_tests() {
        let runs = [
            Run {
                created: 0,
                ..run(1, "pull_request", "a")
            },
            Run {
                created: 0,
                ..run(2, "push", "b")
            },
            Run {
                created: 0,
                conclusion: "cancelled".into(),
                ..run(3, "pull_request", "c")
            },
            Run {
                created: 0,
                conclusion: "failure".into(),
                ..run(4, "push", "d")
            },
        ];
        let jobs = [
            job(10, 1, 1, "gpui (windows-latest)", "failure", 9),
            job(11, 1, 2, "gpui (windows-latest)", "success", 8),
            job(12, 1, 1, "check", "success", 5),
            job(13, 2, 1, "check", "success", 6),
            job(14, 1, 1, "snap", "skipped", 0),
            job(15, 4, 1, "deny", "cancelled", 60),
        ];
        let flaky = [(jobs[0].clone(), vec!["e2e::practice::slow".to_string()])];
        let text = report(7, "2026-11-03", "o/r", &runs, &jobs, &flaky, &flaky);
        assert!(
            text.starts_with("## CI times: the last 7 days (since 2026-11-03)\n"),
            "{text}"
        );
        // From the run's creation (0 s) to its first attempt's last job (1000 s + 9 min).
        assert!(
            text.contains("| Pull requests | 1 | 25.7 min | 25.7 min | 25.7 min |"),
            "{text}"
        );
        assert!(text.contains("| Pushes to main | 1 | 22.7 min |"), "{text}");
        assert!(!text.contains("Nightly"), "{text}");
        let gpui =
            text.find("| gpui (windows-latest) | 2 (1 failed) | 8.0 min | 9.0 min | 9.0 min |");
        let check = text.find("| check | 2 | 5.0 min | 6.0 min | 6.0 min |");
        assert!(gpui.is_some() && check.is_some() && gpui < check, "{text}");
        assert!(!text.contains("| snap |"), "{text}");
        assert!(
            text.contains(
                "| `e2e::practice::slow` | 1 | [run 1](https://github.com/o/r/actions/runs/1) |"
            ),
            "{text}"
        );
        assert!(!text.contains("no failed test in their log"), "{text}");
    }

    #[test]
    fn a_flaky_job_without_a_named_test_is_listed_by_job() {
        let jobs = [
            job(10, 1, 1, "fuzz (2)", "failure", 9),
            job(11, 1, 1, "fuzz (3)", "failure", 9),
        ];
        let flaky = [(jobs[0].clone(), Vec::new()), (jobs[1].clone(), Vec::new())];
        let text = report(
            7,
            "d",
            "o/r",
            &[run(1, "pull_request", "a")],
            &jobs,
            &flaky,
            &flaky,
        );
        assert!(
            text.ends_with(
                "Jobs that failed, then passed, with no failed test in their log:\n\n\
                 - fuzz ×2: [job 10](https://github.com/o/r/actions/runs/1/job/10), \
                 [job 11](https://github.com/o/r/actions/runs/1/job/11)\n"
            ),
            "{text}"
        );
    }

    #[test]
    fn a_quiet_week_says_so() {
        let text = report(7, "d", "o/r", &[], &[], &[], &[]);
        assert!(
            text.ends_with(
                "### Flaky tests\n\nNone: no job failed and then passed on the same commit.\n"
            ),
            "{text}"
        );
    }

    #[test]
    fn the_report_asks_github_for_each_run_and_each_flaky_jobs_log() {
        let asked = Mutex::new(Vec::new());
        let gh = |args: &[&str]| -> Result<String> {
            let path = args
                .iter()
                .find(|arg| arg.starts_with("repos/"))
                .unwrap()
                .to_string();
            asked.lock().unwrap().push(path.clone());
            Ok(if path.contains("/workflows/ci.yml/runs") {
                "1\tpull_request\tfix\ta\tsuccess\t0\n2\tpull_request\tother\tb\tfailure\t0\n"
                    .into()
            } else if path.ends_with("/runs/1/jobs?per_page=100&filter=all") {
                "10\t1\tcheck\tfailure\t0\t60\n11\t2\tcheck\tsuccess\t0\t60\n".into()
            } else if path.ends_with("/runs/2/jobs?per_page=100&filter=all") {
                // Failed on another branch's commit, never run again: only the log tells.
                "20\t1\tgpui (macos-latest)\tfailure\t0\t60\n21\t1\tci-passed\tfailure\t0\t0\n"
                    .into()
            } else {
                "test flaky::one ... FAILED\n".into()
            })
        };
        // 2026-11-10, a week back from it.
        let text = report_for(7, 1_794_268_800, &gh).unwrap();
        let repo = repository();
        // Read several at a time, so in any order.
        let mut asked = asked.into_inner().unwrap();
        asked.sort();
        assert_eq!(
            asked,
            [
                format!("repos/{repo}/actions/jobs/10/logs"),
                format!("repos/{repo}/actions/jobs/20/logs"),
                format!("repos/{repo}/actions/runs/1/jobs?per_page=100&filter=all"),
                format!("repos/{repo}/actions/runs/2/jobs?per_page=100&filter=all"),
                format!(
                    "repos/{repo}/actions/workflows/ci.yml/runs?per_page=100&created=>=2026-11-03"
                ),
            ]
        );
        // Flaky on run 1's commit once; failed on two branches in all.
        assert!(text.contains("| `flaky::one` | 1 |"), "{text}");
        assert!(
            text.contains("| `flaky::one` | 2 | 2 | no | [run 2](https://github.com/"),
            "{text}"
        );
    }

    /// GitHub's answer for the report's reads when run 2's jobs answer `run_2`.
    fn runs_where_run_2_answers(run_2: &'static str) -> impl Fn(&[&str]) -> Result<String> {
        move |args: &[&str]| {
            let path = args.iter().find(|arg| arg.starts_with("repos/")).unwrap();
            if path.contains("/workflows/ci.yml/runs") {
                Ok("1\tpush\tmain\ta\tsuccess\t0\n2\tpush\tmain\tb\tsuccess\t0\n".into())
            } else if path.contains("/runs/2/jobs") {
                Err(run_2.into())
            } else {
                Ok("10\t1\tcheck\tsuccess\t0\t60\n".into())
            }
        }
    }

    #[test]
    fn a_run_github_answers_with_a_server_error_is_left_out_and_named() {
        let text = report_for(
            7,
            0,
            &runs_where_run_2_answers("gh: Server Error (HTTP 502)"),
        )
        .unwrap();
        let repo = repository();
        assert!(text.contains("| check | 1 |"), "{text}");
        assert!(
            text.ends_with(&format!(
                "\nLeft out, as GitHub answered their jobs with a server error: \
                 [run 2](https://github.com/{repo}/actions/runs/2).\n"
            )),
            "{text}"
        );
        assert_eq!(
            report_for(7, 0, &runs_where_run_2_answers("x")),
            Err("x".into())
        );
    }

    #[test]
    fn a_week_of_runs_github_answers_none_of_fails() {
        let gh = |args: &[&str]| -> Result<String> {
            let path = args.iter().find(|arg| arg.starts_with("repos/")).unwrap();
            if path.contains("/workflows/ci.yml/runs") {
                Ok("1\tpush\tmain\ta\tsuccess\t0\n".into())
            } else {
                Err("gh: Server Error (HTTP 502)".into())
            }
        };
        assert_eq!(
            report_for(7, 0, &gh),
            Err("gh: Server Error (HTTP 502)".into())
        );
    }

    #[test]
    fn reads_are_asked_several_at_once_and_answered_in_their_order() {
        let (now, most) = (Mutex::new(0), Mutex::new(0));
        let gh = |args: &[&str]| -> Result<String> {
            let mut at_once = now.lock().unwrap();
            *at_once += 1;
            let mut highest = most.lock().unwrap();
            *highest = (*highest).max(*at_once);
            drop((at_once, highest));
            std::thread::sleep(std::time::Duration::from_millis(20));
            *now.lock().unwrap() -= 1;
            Ok(args[0].to_string())
        };
        let requests: Vec<Vec<String>> = (0..40).map(|i| vec![i.to_string()]).collect();
        let answered: Vec<String> = answers(&gh, &requests)
            .into_iter()
            .map(Result::unwrap)
            .collect();
        assert_eq!(answered, (0..40).map(|i| i.to_string()).collect::<Vec<_>>());
        assert!(answers(&gh, &[]).is_empty());
        let most = *most.lock().unwrap();
        assert!(most > 1 && most <= READS_AT_ONCE, "{most}");
    }

    #[test]
    fn github_failing_stops_the_report() {
        let gh = |_: &[&str]| -> Result<String> { Err("gh: not logged in".into()) };
        assert_eq!(report_for(7, 0, &gh), Err("gh: not logged in".into()));
    }
}

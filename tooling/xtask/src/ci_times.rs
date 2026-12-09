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

}

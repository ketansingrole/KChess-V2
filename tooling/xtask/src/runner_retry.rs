//! `cargo xtask runner-retry <run-id> <attempt>`: tries a failed CI run again when its only failures
//! are jobs GitHub never started because it found no runner for them ("The job was not acquired by
//! Runner of type hosted even after multiple attempts"). The Runner retry workflow runs it after
//! each failed CI run.
//!
//! Such a job never ran a line of KChess, so trying it again hides nothing. On 2026-12-01 GitHub ran
//! short of macOS runners from 14:00 to 22:30 UTC: 31 macOS jobs were never started, 22 of them in
//! the merge queue, each of which dequeued its pull requests until they were queued again by hand.
//! A run with any other failure (a test, a build, a timeout, a job cancelled after it started) is
//! left as it is. A job counts as never started only when it has no runner and no step, and GitHub's
//! annotation says so: a job's own output cannot fake the first two.
//!
//! - A pull request's or main's run: its failed jobs run again (`gh run rerun --failed`) for as long
//!   as GitHub keeps finding no runner, until six hours after the attempt a push or a person started
//!   (`RUNNERS_FOR`; this command's own attempts do not count, a person's run again a day later
//!   does). Each
//!   attempt's end calls this command again: GitHub ends a job it finds no runner for after about
//!   15 minutes, so that is how often it looks. A run again by the workflow's own token ends in a
//!   workflow run too (2026-12-07: runs 47795268754 and 47826240024 lacked runners on their second
//!   attempt as well, and each waited for a person until this was more than once). A pull
//!   request's run is left once its pull request has a newer commit: running the old one again
//!   would cancel the new one's run.
//! - A merge queue run (`mergify/merge-queue/*`, a draft Mergify opened): Mergify has already
//!   dequeued the pull requests it tested and closed the draft, so running it again would decide
//!   nothing. Each of them that Mergify dequeued for failed checks during this run is queued again
//!   (`@mergifyio queue`), at most `REQUEUES` times in six hours for a pull request, and never one
//!   labelled `hold`. The
//!   run can end before Mergify has dequeued them (#603 on 2026-12-02: its check still said
//!   "Running merge queue checks" when this command read it, and "Dequeued — checks failed" 20
//!   seconds later), so it looks again while Mergify's check is still in progress, for five minutes
//!   at most.
//! - A run from a fork is left: its `ci.yml` is the fork's own.

use std::time::{Duration, Instant};

use crate::util::{Result, output, repository, say, unix_seconds};

/// Asks GitHub through `gh` with these arguments; the tests answer it themselves.
type Gh<'a> = &'a dyn Fn(&[&str]) -> Result<String>;

/// Waits before Mergify's check is read again; false, without waiting, once the deadline has
/// passed. The tests answer it themselves.
type Wait<'a> = &'a dyn Fn() -> bool;

/// How long the batch's pull requests wait together for Mergify to decide. Mergify dequeued #603
/// 20 seconds after its run ended; the workflow's job stops at 15 minutes.
const PATIENCE: Duration = Duration::from_secs(5 * 60);

/// How long to wait before reading Mergify's check again.
const LOOK_AGAIN: Duration = Duration::from_secs(15);

/// What GitHub writes on a job it found no runner for.
const NOT_ACQUIRED: &str = "was not acquired by Runner";

/// The job that sums up the run (`ci.yml`): it fails whenever another job did not pass.
const SUMMARY_JOB: &str = "ci-passed";

/// The branches Mergify tests its merge queue's batches on.
const QUEUE_BRANCH: &str = "mergify/merge-queue/";

/// Who opens the merge queue's drafts.
const MERGIFY: &str = "mergify[bot]";

/// Mergify's check on a pull request it dequeued because the queue's checks failed.
const DEQUEUED_FOR_CHECKS: &str = "Dequeued — checks failed";

/// How long after a run began it is still tried again for runners: an outage longer than this
/// needs a person (2026-12-01's lasted eight and a half hours).
const RUNNERS_FOR: i64 = 6 * 60 * 60;

/// How many times a pull request is queued again for runners within `RUNNERS_FOR` at most: about
/// one a quarter of an hour, as long as GitHub looks for a runner before it gives up on a job.
const REQUEUES: usize = 24;

/// The comment that queues a pull request again (`.mergify.yml` lets this workflow's bot send it).
const QUEUE_COMMAND: &str = "@mergifyio queue";

/// The bot a workflow's `GITHUB_TOKEN` comments as.
const WORKFLOW_BOT: &str = "github-actions[bot]";

/// The run, tab-separated: what `Run` holds, in its order.
const RUN: &str = r#"[.event, .head_branch, .status, .conclusion, .run_attempt, .head_repository.full_name, .head_sha, .created_at, .updated_at, (.pull_requests[0].number // "")] | @tsv"#;

/// The attempt's jobs, one per line: id, name, conclusion, runner, steps.
const JOBS: &str = r#".jobs[] | [.id, .name, (.conclusion // ""), (.runner_name // ""), (.steps | length)] | @tsv"#;

pub fn run(args: &[String]) -> Result {
    let [id, attempt] = args else {
        return Err("runner-retry takes a CI run's id and attempt.".into());
    };
    let number = |text: &str| !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit());
    if !number(id) || !number(attempt) {
        return Err(format!(
            "runner-retry takes a CI run's id and attempt, not {id} {attempt}."
        ));
    }
    let gh = |args: &[&str]| output("gh", args);
    let deadline = Instant::now() + PATIENCE;
    let wait = || {
        if Instant::now() + LOOK_AGAIN > deadline {
            return false;
        }
        std::thread::sleep(LOOK_AGAIN);
        true
    };
    say(&retry(&repository(), id, attempt, &gh, &wait)?);
    Ok(())
}

#[derive(Debug, PartialEq)]
struct Run {
    event: String,
    branch: String,
    status: String,
    conclusion: String,
    attempt: String,
    repository: String,
    sha: String,
    created: String,
    /// When its last attempt ended.
    ended: String,
    pull_request: String,
}

#[derive(Debug, PartialEq)]
struct Job {
    id: String,
    name: String,
    conclusion: String,
    runner: String,
    steps: usize,
}

/// What to do with a failed run.
#[derive(Debug, PartialEq)]
enum Decision {
    /// Leave it: the reason.
    Leave(String),
    /// Run its failed jobs again.
    RunAgain,
    /// Queue again the pull requests its merge queue batch tested.
    Requeue,
}

/// Tries run `id`, which ended its `attempt`th attempt, again when only its runners failed it, and
/// says what it did.
fn retry(repo: &str, id: &str, attempt: &str, gh: Gh, wait: Wait) -> Result<String> {
    let answer = gh(&[
        "api",
        &format!("repos/{repo}/actions/runs/{id}"),
        "--jq",
        RUN,
    ])?;
    let run =
        parse_run(&answer).ok_or_else(|| format!("GitHub described run {id} as {answer:?}."))?;
    let jobs = parse_jobs(&gh(&[
        "api",
        "--paginate",
        &format!(
            "repos/{repo}/actions/runs/{id}/attempts/{}/jobs?per_page=100",
            run.attempt
        ),
        "--jq",
        JOBS,
    ])?);
    let annotated = |job: &Job| -> Result<bool> {
        let messages = gh(&[
            "api",
            &format!("repos/{repo}/check-runs/{}/annotations", job.id),
            "--jq",
            ".[].message",
        ])?;
        Ok(messages.contains(NOT_ACQUIRED))
    };
    let named = format!("Run {id} ({} on {})", run.event, run.branch);
    // The start of the last attempt not this workflow's: the push's, or a person's run again.
    let began = || -> Result<String> {
        let mut number: u64 = run
            .attempt
            .parse()
            .map_err(|_| format!("GitHub numbered run {id}'s attempt {:?}.", run.attempt))?;
        loop {
            let answer = gh(&[
                "api",
                &format!("repos/{repo}/actions/runs/{id}/attempts/{number}"),
                "--jq",
                r#"[.triggering_actor.login // "", .run_started_at // ""] | @tsv"#,
            ])?;
            let [actor, started] = answer
                .trim_end_matches('\n')
                .split('\t')
                .collect::<Vec<_>>()[..]
            else {
                return Err(format!("GitHub described attempt {number} as {answer:?}."));
            };
            if actor != WORKFLOW_BOT || number <= 1 {
                return Ok(started.to_string());
            }
            number -= 1;
        }
    };
    match decide(repo, attempt, &run, &jobs, &annotated, &began)? {
        Decision::Leave(reason) => Ok(format!("{named} stays as it is: {reason}")),
        Decision::RunAgain => {
            if run.event == "pull_request" {
                // GitHub lists no pull request for a run once its pull request is closed.
                if run.pull_request.is_empty() {
                    return Ok(format!(
                        "{named} stays as it is: it has no open pull request."
                    ));
                }
                let head = gh(&[
                    "api",
                    &format!("repos/{repo}/pulls/{}", run.pull_request),
                    "--jq",
                    ".head.sha",
                ])?;
                if head.trim() != run.sha {
                    return Ok(format!(
                        "{named} stays as it is: its pull request has a newer commit."
                    ));
                }
            }
            gh(&["run", "rerun", id, "--failed", "--repo", repo])?;
            Ok(format!(
                "{named} failed only for want of a runner: its failed jobs run again."
            ))
        }
        Decision::Requeue => requeue(repo, &named, &run, gh, wait),
    }
}

fn parse_run(tsv: &str) -> Option<Run> {
    match tsv.trim_end_matches('\n').split('\t').collect::<Vec<_>>()[..] {
        [
            event,
            branch,
            status,
            conclusion,
            attempt,
            repository,
            sha,
            created,
            ended,
            pull_request,
        ] => Some(Run {
            event: event.into(),
            branch: branch.into(),
            status: status.into(),
            conclusion: conclusion.into(),
            attempt: attempt.into(),
            repository: repository.into(),
            sha: sha.into(),
            created: created.into(),
            ended: ended.into(),
            pull_request: pull_request.into(),
        }),
        _ => None,
    }
}

fn parse_jobs(tsv: &str) -> Vec<Job> {
    tsv.lines()
        .filter_map(|line| match line.split('\t').collect::<Vec<_>>()[..] {
            [id, name, conclusion, runner, steps] => Some(Job {
                id: id.into(),
                name: name.into(),
                conclusion: conclusion.into(),
                runner: runner.into(),
                steps: steps.parse().ok()?,
            }),
            _ => None,
        })
        .collect()
}

/// Whether `run` of `repo`, whose `attempt`th attempt ended, is tried again, from its jobs, whether
/// GitHub's annotation on a job says it found no runner for it, and when its tries for runners
/// `began`.
fn decide(
    repo: &str,
    attempt: &str,
    run: &Run,
    jobs: &[Job],
    annotated: &dyn Fn(&Job) -> Result<bool>,
    began: &dyn Fn() -> Result<String>,
) -> Result<Decision> {
    let leave = |reason: &str| Ok(Decision::Leave(reason.into()));
    if run.repository != repo {
        return leave(&format!(
            "it ran {}'s code, not this repository's.",
            run.repository
        ));
    }
    if run.status != "completed" || run.attempt != attempt {
        return leave(&format!(
            "it has run again since (attempt {}, {}).",
            run.attempt, run.status
        ));
    }
    if run.conclusion != "failure" {
        return leave(&format!("it ended {}, not failed.", run.conclusion));
    }
    let failed: Vec<&Job> = jobs
        .iter()
        .filter(|job| job.name != SUMMARY_JOB)
        .filter(|job| !matches!(job.conclusion.as_str(), "success" | "skipped" | "neutral"))
        .collect();
    if failed.is_empty() {
        return leave("no job but the summary failed.");
    }
    for job in &failed {
        if job.conclusion != "cancelled" {
            return leave(&format!("{} ended {}.", job.name, job.conclusion));
        }
        if !job.runner.is_empty() || job.steps > 0 || !annotated(job)? {
            return leave(&format!("{} was cancelled after it started.", job.name));
        }
    }
    if run.branch.starts_with(QUEUE_BRANCH) && run.event == "pull_request" {
        return Ok(Decision::Requeue);
    }
    let began = began()?;
    let waited = unix_seconds(&run.ended)
        .zip(unix_seconds(&began))
        .map(|(ended, began)| ended - began);
    match waited {
        None => leave(&format!(
            "GitHub gave its times as {began:?} and {:?}.",
            run.ended
        )),
        Some(waited) if waited >= RUNNERS_FOR => leave(&format!(
            "it has waited {} hours for runners; run it again by hand.",
            waited / 3600
        )),
        Some(_) => Ok(Decision::RunAgain),
    }
}

/// The pull requests a merge queue draft's body names in its metadata for `mergify ci`:
/// `pull_requests:` then `- number: <n>` for each.
fn batch_pull_requests(body: &str) -> Vec<u64> {
    let mut numbers = Vec::new();
    let mut inside = false;
    for line in body.lines() {
        let trimmed = line.trim();
        if trimmed == "pull_requests:" {
            inside = true;
        } else if inside {
            if let Some(number) = trimmed.strip_prefix("- number:") {
                numbers.extend(number.trim().parse::<u64>().ok());
            } else if !line.starts_with(' ') {
                inside = false;
            }
        }
    }
    numbers
}

/// Queues again each pull request of the batch that `run` tested.
fn requeue(repo: &str, named: &str, run: &Run, gh: Gh, wait: Wait) -> Result<String> {
    let owner = repo.split('/').next().unwrap_or_default();
    // `-f` on a GET puts the fields in the query, encoded: a branch name may hold `&`.
    let body = gh(&[
        "api",
        "-X",
        "GET",
        &format!("repos/{repo}/pulls"),
        "-f",
        "state=all",
        "-f",
        &format!("head={owner}:{}", run.branch),
        "--jq",
        &format!(r#".[0] | select(.user.login == "{MERGIFY}") | .body // """#),
    ])?;
    let numbers = batch_pull_requests(&body);
    if numbers.is_empty() {
        return Ok(format!(
            "{named} failed only for want of a runner, but no draft of Mergify's names its pull requests."
        ));
    }
    let mut said = vec![format!("{named} failed only for want of a runner.")];
    for number in numbers {
        said.push(requeue_one(repo, number, run, gh, wait)?);
    }
    Ok(said.join("\n"))
}

/// Queues pull request `number` again when it is open and unheld, Mergify dequeued it for failed
/// checks after the queue `run` began, and it was queued again for runners fewer than `REQUEUES`
/// times in the `RUNNERS_FOR` before the run ended; says what it did. While Mergify's check is in progress it has not decided yet: it is read
/// again until it completes or `wait` gives up.
fn requeue_one(repo: &str, number: u64, run: &Run, gh: Gh, wait: Wait) -> Result<String> {
    let since = run.created.as_str();
    let pull = gh(&[
        "api",
        &format!("repos/{repo}/pulls/{number}"),
        "--jq",
        r#"[.state, .head.sha, ([.labels[].name] | index("hold") != null)] | @tsv"#,
    ])?;
    let [state, sha, held] = pull.trim_end().split('\t').collect::<Vec<_>>()[..] else {
        return Err(format!("GitHub described #{number} as {pull:?}."));
    };
    if state != "open" {
        return Ok(format!("#{number} is {state}."));
    }
    if held == "true" {
        return Ok(format!("#{number} is held (`hold`)."));
    }
    let (title, completed) = loop {
        let check = gh(&[
            "api",
            &format!("repos/{repo}/commits/{sha}/check-runs?check_name=Mergify%20Merge%20Queue"),
            "--jq",
            r#".check_runs[0] | [.status // "", .output.title // "", .completed_at // ""] | @tsv"#,
        ])?;
        let [status, title, completed] =
            check.trim_end_matches('\n').split('\t').collect::<Vec<_>>()[..]
        else {
            return Err(format!(
                "GitHub described #{number}'s Mergify check as {check:?}."
            ));
        };
        // `queued` or `in_progress`; no check at all has no status.
        if matches!(status, "" | "completed") {
            break (title.to_string(), completed.to_string());
        }
        if !wait() {
            return Ok(format!(
                "#{number}: Mergify had not decided in time ({title:?}); queue it by hand if it is dequeued."
            ));
        }
    };
    // Both are GitHub's UTC times (`2026-12-01T22:07:34Z`), which sort as text.
    if !title.starts_with(DEQUEUED_FOR_CHECKS) || completed.as_str() < since {
        return Ok(format!(
            "#{number} was not dequeued by this run (Mergify: {title:?} at {completed:?})."
        ));
    }
    let Some(ended) = unix_seconds(&run.ended) else {
        return Err(format!("GitHub gave run's end as {:?}.", run.ended));
    };
    let sent = gh(&[
        "api",
        "--paginate",
        &format!("repos/{repo}/issues/{number}/comments?per_page=100"),
        "--jq",
        &format!(
            r#".[] | select(.user.login == "{WORKFLOW_BOT}" and (.body | startswith("{QUEUE_COMMAND}"))) | .created_at"#
        ),
    ])?
    .lines()
    .filter(|sent| unix_seconds(sent).is_some_and(|sent| sent > ended - RUNNERS_FOR))
    .count();
    if sent >= REQUEUES {
        return Ok(format!(
            "#{number} was queued again for runners {sent} times in six hours; queue it by hand."
        ));
    }
    gh(&[
        "api",
        &format!("repos/{repo}/issues/{number}/comments"),
        "-f",
        &format!("body={QUEUE_COMMAND}"),
        "--silent",
    ])?;
    Ok(format!("#{number} is queued again."))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::{Cell, RefCell};

    const REPO: &str = "owner/repo";

    /// Queue run 46756315074 (2026-12-01 22:07): macOS headless never got a runner.
    const QUEUE_RUN_WITHOUT_RUNNER: &str = "\
143032702476\ttypos\tsuccess\tGitHub Actions 1\t5
143032929413\theadless (macos-latest)\tcancelled\t\t0
143032929545\tcheck\tsuccess\tGitHub Actions 7\t12
143032929724\tgpui (macos-latest)\tsuccess\tGitHub Actions 9\t14
143032931760\tpackage\tskipped\t\t0
143042393035\tci-passed\tfailure\tGitHub Actions 3\t3
";

    /// Queue run 46708981163 (2026-12-01 17:56): no macOS runner, and `check` failed the coverage
    /// floor.
    const QUEUE_RUN_WITH_A_FAILED_CHECK: &str = "\
142863017893\theadless (macos-latest)\tcancelled\t\t0
142863018135\tcheck\tfailure\tGitHub Actions 4\t12
142863018609\tgpui (macos-latest)\tcancelled\t\t0
142882159930\tci-passed\tfailure\tGitHub Actions 2\t3
";

    /// Main's run 46853296252 (2026-12-02 09:40): an app test failed on Linux.
    const MAIN_RUN_WITH_A_FAILED_TEST: &str = "\
143363478485\theadless (macos-latest)\tsuccess\tGitHub Actions 6\t10
143363478670\tgpui (ubuntu-latest)\tfailure\tGitHub Actions 8\t11
143370682853\tci-passed\tfailure\tGitHub Actions 2\t3
";

    /// A job that ran, printed the not-acquired text itself, and then hit its time limit.
    const STARTED_JOB_QUOTING_THE_ANNOTATION: &str = "\
1\theadless (macos-latest)\tcancelled\tGitHub Actions 5\t9
2\tci-passed\tfailure\tGitHub Actions 2\t3
";

    fn a_run(event: &str, branch: &str, attempt: &str) -> Run {
        Run {
            event: event.into(),
            branch: branch.into(),
            status: "completed".into(),
            conclusion: "failure".into(),
            attempt: attempt.into(),
            repository: REPO.into(),
            sha: "abc123".into(),
            created: "2026-12-01T22:07:00Z".into(),
            ended: "2026-12-01T22:23:00Z".into(),
            pull_request: "7".into(),
        }
    }

    #[test]
    fn decisions() {
        let queue = "mergify/merge-queue/12cd2e4e55";
        let fork = Run {
            repository: "someone/fork".into(),
            ..a_run("pull_request", queue, "1")
        };
        let cancelled = Run {
            conclusion: "cancelled".into(),
            ..a_run("push", "main", "1")
        };
        let running_again = Run {
            status: "in_progress".into(),
            attempt: "2".into(),
            ..a_run("push", "main", "2")
        };
        // (what, run, the attempt that ended, jobs, annotation says no runner, expected)
        type Case = (
            &'static str,
            Run,
            &'static str,
            &'static str,
            bool,
            Option<Decision>,
        );
        let cases: [Case; 13] = [
            (
                "a queue run that lacked only a runner queues its pull requests again",
                a_run("pull_request", queue, "1"),
                "1",
                QUEUE_RUN_WITHOUT_RUNNER,
                true,
                Some(Decision::Requeue),
            ),
            (
                "a pull request's run that lacked only a runner runs again",
                a_run("pull_request", "feature", "1"),
                "1",
                QUEUE_RUN_WITHOUT_RUNNER,
                true,
                Some(Decision::RunAgain),
            ),
            (
                "main's run that lacked only a runner runs again",
                a_run("push", "main", "1"),
                "1",
                QUEUE_RUN_WITHOUT_RUNNER,
                true,
                Some(Decision::RunAgain),
            ),
            (
                "a run still without a runner on its fourth attempt runs again (2026-12-08, #945)",
                Run {
                    ended: "2026-12-01T23:10:00Z".into(),
                    ..a_run("pull_request", "feature", "4")
                },
                "4",
                QUEUE_RUN_WITHOUT_RUNNER,
                true,
                Some(Decision::RunAgain),
            ),
            (
                "a run is run again until six hours after it began",
                Run {
                    ended: "2026-12-02T04:06:59Z".into(),
                    ..a_run("push", "main", "24")
                },
                "24",
                QUEUE_RUN_WITHOUT_RUNNER,
                true,
                Some(Decision::RunAgain),
            ),
            (
                "a run still without runners six hours after it began is left for a person",
                Run {
                    ended: "2026-12-02T04:07:00Z".into(),
                    ..a_run("push", "main", "25")
                },
                "25",
                QUEUE_RUN_WITHOUT_RUNNER,
                true,
                None,
            ),
            (
                "a run already run again by hand is left",
                running_again,
                "1",
                QUEUE_RUN_WITHOUT_RUNNER,
                true,
                None,
            ),
            (
                "a fork's run, and its branch name, steer nothing",
                fork,
                "1",
                QUEUE_RUN_WITHOUT_RUNNER,
                true,
                None,
            ),
            (
                "a job without the annotation was cancelled for another reason",
                a_run("push", "main", "1"),
                "1",
                QUEUE_RUN_WITHOUT_RUNNER,
                false,
                None,
            ),
            (
                "a job that started is never taken for one that found no runner",
                a_run("push", "main", "1"),
                "1",
                STARTED_JOB_QUOTING_THE_ANNOTATION,
                true,
                None,
            ),
            (
                "a failed job beside the runnerless ones leaves the run failed",
                a_run("pull_request", queue, "1"),
                "1",
                QUEUE_RUN_WITH_A_FAILED_CHECK,
                true,
                None,
            ),
            (
                "a failed test is never tried again",
                a_run("push", "main", "1"),
                "1",
                MAIN_RUN_WITH_A_FAILED_TEST,
                true,
                None,
            ),
            (
                "a cancelled run is left",
                cancelled,
                "1",
                QUEUE_RUN_WITHOUT_RUNNER,
                true,
                None,
            ),
        ];
        for (what, run, attempt, jobs, no_runner, expected) in cases {
            let began = run.created.clone();
            let decision = decide(
                REPO,
                attempt,
                &run,
                &parse_jobs(jobs),
                &|_| Ok(no_runner),
                &|| Ok(began.clone()),
            )
            .unwrap();
            match expected {
                Some(expected) => assert_eq!(decision, expected, "{what}"),
                None => assert!(
                    matches!(decision, Decision::Leave(_)),
                    "{what}: {decision:?}"
                ),
            }
        }
    }

    #[test]
    fn only_the_runnerless_jobs_are_looked_up() {
        let asked = RefCell::new(Vec::new());
        let look = |job: &Job| {
            asked.borrow_mut().push(job.name.clone());
            Ok(true)
        };
        let run = a_run("push", "main", "1");
        decide(
            REPO,
            "1",
            &run,
            &parse_jobs(QUEUE_RUN_WITHOUT_RUNNER),
            &look,
            &|| Ok(run.created.clone()),
        )
        .unwrap();
        assert_eq!(*asked.borrow(), ["headless (macos-latest)"]);
    }

    #[test]
    fn a_draft_names_its_batch() {
        let body = "> [!NOTE]\n> merge queue draft\n\n<details>\n\n```yaml\n---\nall_scopes: false\n\
                    previous_failed_batches: []\npull_requests:\n  - number: 533\n    scopes: []\n  \
                    - number: 535\n    scopes: []\n  - number: 543\n    scopes: []\nqueue_base_sha: e088d26\n\
                    scopes: []\n...\n```\n";
        assert_eq!(batch_pull_requests(body), [533, 535, 543]);
        assert!(batch_pull_requests("no metadata").is_empty());
    }

    /// A fake GitHub: run 9 as `run` (tab-separated) with `jobs`, every annotation saying no runner;
    /// pull request 7 open at `head` and held when `held`, its Mergify check `check` (status, title
    /// and time, tab-separated; one per look, the last one again after), queue comments sent at
    /// `sent`; a draft of Mergify's naming #7. Writes are recorded; the deadline lets `patience`
    /// waits pass.
    struct Fake<'a> {
        run: String,
        jobs: &'a str,
        head: &'a str,
        held: bool,
        check: &'a [&'a str],
        looked: Cell<usize>,
        patience: usize,
        sent: &'a [&'a str],
        /// Who started each attempt, and when, tab-separated.
        attempts: &'a [&'a str],
        draft_by: &'a str,
        writes: RefCell<Vec<String>>,
    }

    impl Fake<'_> {
        fn gh(&self, args: &[&str]) -> Result<String> {
            let joined = args.join(" ");
            let path = args.iter().find(|arg| arg.starts_with("repos/")).copied();
            if args.first() == Some(&"run") || (args.contains(&"-f") && !args.contains(&"GET")) {
                self.writes.borrow_mut().push(joined);
                return Ok(String::new());
            }
            let path = path.ok_or_else(|| format!("unexpected call {joined}"))?;
            Ok(if path.ends_with("/actions/runs/9") {
                format!("{}\n", self.run)
            } else if path.contains("/actions/runs/9/attempts/") && path.contains("/jobs") {
                self.jobs.to_string()
            } else if let Some(number) =
                path.strip_prefix("repos/owner/repo/actions/runs/9/attempts/")
            {
                let number: usize = number
                    .parse()
                    .map_err(|_| format!("unexpected call {joined}"))?;
                format!("{}\n", self.attempts[number - 1])
            } else if path.ends_with("/annotations") {
                "The job was not acquired by Runner of type hosted even after multiple attempts\n"
                    .into()
            } else if path.ends_with("/pulls") {
                assert!(joined.contains("-X GET"), "{joined}");
                // As GitHub would: the query's own filter on the author decides.
                let only_mergify = joined.contains(r#"select(.user.login == "mergify[bot]")"#);
                if only_mergify && self.draft_by != MERGIFY {
                    String::new()
                } else {
                    "pull_requests:\n  - number: 7\n    scopes: []\n".into()
                }
            } else if path.ends_with("/pulls/7")
                && joined.contains(".head.sha")
                && !joined.contains("@tsv")
            {
                format!("{}\n", self.head)
            } else if path.ends_with("/pulls/7") {
                format!("open\t{}\t{}\n", self.head, self.held)
            } else if path.contains("/check-runs?check_name=") {
                let look = self.looked.replace(self.looked.get() + 1);
                format!("{}\n", self.check[look.min(self.check.len() - 1)])
            } else if path.contains("/issues/7/comments") {
                self.sent.iter().map(|sent| format!("{sent}\n")).collect()
            } else {
                return Err(format!("unexpected call {joined}"));
            })
        }
    }

    fn fake<'a>(run: Run, jobs: &'a str) -> Fake<'a> {
        Fake {
            run: [
                run.event,
                run.branch,
                run.status,
                run.conclusion,
                run.attempt,
                run.repository,
                run.sha,
                run.created,
                run.ended,
                run.pull_request,
            ]
            .join("\t"),
            jobs,
            head: "abc123",
            held: false,
            check: &[DEQUEUED],
            looked: Cell::new(0),
            patience: 3,
            sent: &[],
            attempts: &["someone\t2026-12-01T22:07:00Z"],
            draft_by: MERGIFY,
            writes: RefCell::new(Vec::new()),
        }
    }

    fn retried(fake: &Fake) -> Vec<String> {
        let waited = Cell::new(0);
        let wait = || {
            waited.set(waited.get() + 1);
            waited.get() <= fake.patience
        };
        retry(REPO, "9", "1", &|args| fake.gh(args), &wait).unwrap();
        fake.writes.take()
    }

    /// Mergify's check on #603 when run 46960890064 read it (2026-12-02 20:13:41), and 20 seconds
    /// later.
    const RUNNING: &str = "in_progress\tRunning merge queue checks\t";
    const DEQUEUED: &str = "completed\tDequeued — checks failed\t2026-12-01T22:22:40Z";

    /// A person's run again of a run 26 hours old, then the workflow's own: (attempt, who started
    /// each attempt and when, when the last ended, run again?).
    #[test]
    fn six_hours_count_from_the_last_attempt_a_person_started() {
        const PUSHED: &str = "someone\t2026-12-01T22:07:00Z";
        const BY_HAND: &str = "someone\t2026-12-03T00:00:00Z";
        const BY_THIS: &str = "github-actions[bot]\t2026-12-03T00:16:00Z";
        let cases: [(&str, &[&str], &str, bool); 4] = [
            (
                "a person ran it again a day on",
                &[PUSHED, BY_HAND],
                "2026-12-03T00:15:00Z",
                true,
            ),
            (
                "this workflow's tries count from the person's",
                &[PUSHED, BY_HAND, BY_THIS, BY_THIS],
                "2026-12-03T05:59:59Z",
                true,
            ),
            (
                "six hours after the person's",
                &[PUSHED, BY_HAND, BY_THIS, BY_THIS],
                "2026-12-03T06:00:00Z",
                false,
            ),
            (
                "only this workflow's tries since the push",
                &[PUSHED, BY_THIS, BY_THIS],
                "2026-12-03T00:15:00Z",
                false,
            ),
        ];
        for (what, attempts, ended, again) in cases {
            let attempt = attempts.len().to_string();
            let run = Run {
                ended: ended.into(),
                ..a_run("push", "main", &attempt)
            };
            let fake = Fake {
                attempts,
                ..fake(run, QUEUE_RUN_WITHOUT_RUNNER)
            };
            retry(REPO, "9", &attempt, &|args| fake.gh(args), &|| false).unwrap();
            let expected: &[&str] = if again { &[RERUN] } else { &[] };
            assert_eq!(fake.writes.take(), expected, "{what}");
        }
    }

    /// A queue comment within the six hours before the queue run ended (22:23), and one before them.
    const SENT: &str = "2026-12-01T17:00:00Z";
    const SENT_LONG_AGO: &str = "2026-12-01T16:23:00Z";

    const RERUN: &str = "run rerun 9 --failed --repo owner/repo";
    const QUEUED: &str = "api repos/owner/repo/issues/7/comments -f body=@mergifyio queue --silent";

    #[test]
    fn runs_again() {
        // (what, run, jobs, the pull request's head, writes)
        let cases: [(&str, Run, &str, &str, &[&str]); 5] = [
            (
                "main's runnerless run runs again",
                a_run("push", "main", "1"),
                QUEUE_RUN_WITHOUT_RUNNER,
                "abc123",
                &[RERUN],
            ),
            (
                "a pull request's runnerless run runs again",
                a_run("pull_request", "feature", "1"),
                QUEUE_RUN_WITHOUT_RUNNER,
                "abc123",
                &[RERUN],
            ),
            (
                "a pull request with a newer commit is left: its old run would cancel the new one's",
                a_run("pull_request", "feature", "1"),
                QUEUE_RUN_WITHOUT_RUNNER,
                "def456",
                &[],
            ),
            (
                "a pull request's run whose pull request has closed is left",
                Run {
                    pull_request: String::new(),
                    ..a_run("pull_request", "feature", "1")
                },
                QUEUE_RUN_WITHOUT_RUNNER,
                "abc123",
                &[],
            ),
            (
                "a failed test runs nothing again",
                a_run("push", "main", "1"),
                MAIN_RUN_WITH_A_FAILED_TEST,
                "abc123",
                &[],
            ),
        ];
        for (what, run, jobs, head, writes) in cases {
            let fake = Fake {
                head,
                ..fake(run, jobs)
            };
            assert_eq!(retried(&fake), writes, "{what}");
        }
    }

    #[test]
    fn requeues() {
        let queue = || a_run("pull_request", "mergify/merge-queue/12cd2e4e55", "1");
        // (what, held, Mergify's check at each look, comments sent already, the draft's author,
        // queued again?)
        type Case = (
            &'static str,
            bool,
            &'static [&'static str],
            &'static [&'static str],
            &'static str,
            bool,
        );
        let cases: [Case; 13] = [
            (
                "dequeued by this run",
                false,
                &[DEQUEUED],
                &[],
                MERGIFY,
                true,
            ),
            (
                "dequeued by this run after it ended (#603)",
                false,
                &[RUNNING, DEQUEUED],
                &[],
                MERGIFY,
                true,
            ),
            (
                "dequeued by this run, with the deadline's last look",
                false,
                &[RUNNING, RUNNING, RUNNING, DEQUEUED],
                &[],
                MERGIFY,
                true,
            ),
            (
                "Mergify still deciding at the deadline",
                false,
                &[RUNNING, RUNNING, RUNNING, RUNNING, DEQUEUED],
                &[],
                MERGIFY,
                false,
            ),
            (
                "queued again 23 times in six hours",
                false,
                &[DEQUEUED],
                &[SENT; 23],
                MERGIFY,
                true,
            ),
            (
                "queued again 24 times in six hours",
                false,
                &[DEQUEUED],
                &[SENT; 24],
                MERGIFY,
                false,
            ),
            (
                "queued again often, but more than six hours ago",
                false,
                &[DEQUEUED],
                &[SENT_LONG_AGO; 30],
                MERGIFY,
                true,
            ),
            ("held", true, &[DEQUEUED], &[], MERGIFY, false),
            (
                "dequeued before this run began",
                false,
                &["completed\tDequeued — checks failed\t2026-12-01T21:00:00Z"],
                &[],
                MERGIFY,
                false,
            ),
            (
                "dequeued for a conflict",
                false,
                &["completed\tDequeued — conflict with base branch\t2026-12-01T22:22:40Z"],
                &[],
                MERGIFY,
                false,
            ),
            (
                "still in the queue",
                false,
                &["completed\tEmbarked in merge queue\t2026-12-01T22:22:40Z"],
                &[],
                MERGIFY,
                false,
            ),
            (
                "no check of Mergify's",
                false,
                &["\t\t"],
                &[],
                MERGIFY,
                false,
            ),
            (
                "a draft Mergify did not open",
                false,
                &[DEQUEUED],
                &[],
                "someone",
                false,
            ),
        ];
        for (what, held, check, sent, draft_by, queued) in cases {
            let fake = Fake {
                held,
                check,
                sent,
                draft_by,
                ..fake(queue(), QUEUE_RUN_WITHOUT_RUNNER)
            };
            let expected: &[&str] = if queued { &[QUEUED] } else { &[] };
            assert_eq!(retried(&fake), expected, "{what}");
        }
    }

    #[test]
    fn a_closed_pull_request_is_left() {
        let posted = RefCell::new(Vec::new());
        let gh = |args: &[&str]| {
            if args.contains(&"-f") {
                posted.borrow_mut().push(args.join(" "));
            }
            Ok("closed\tabc123\tfalse\n".to_string())
        };
        let run = a_run("pull_request", "mergify/merge-queue/12cd2e4e55", "1");
        requeue_one(REPO, 7, &run, &gh, &|| true).unwrap();
        assert!(posted.borrow().is_empty());
    }

    #[test]
    fn a_run_is_named_by_its_id_and_attempt() {
        assert!(run(&[]).is_err());
        assert!(run(&["9".into()]).is_err());
        assert!(run(&["1; rm".into(), "1".into()]).is_err());
        assert!(run(&["9".into(), "".into()]).is_err());
    }
}

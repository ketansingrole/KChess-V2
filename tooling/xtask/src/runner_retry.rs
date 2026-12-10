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
//!   seconds later), so it looks again while Mergify's check is still in progress. Mergify ignores
//!   a `queue` comment "because it is already running from a previous command" for a while after it
//!   dequeues a pull request a `queue` command had queued (#669 and #975: 6 to 13 seconds after,
//!   ignored; 83 seconds after, queued), so the comment waits `SETTLE` after the dequeue, and is
//!   sent again `SETTLE` after Mergify answers that it ignored it.
//! - A run from a fork is left: its `ci.yml` is the fork's own.

use std::time::{Duration, Instant};

use crate::util::{Result, output, repository, say, unix_now, unix_seconds};

/// Asks GitHub through `gh` with these arguments; the tests answer it themselves.
type Gh<'a> = &'a dyn Fn(&[&str]) -> Result<String>;

/// The time in Unix seconds, and a wait of this long that returns false, without waiting, when it
/// would end past the deadline. The tests answer both themselves.
struct Clock<'a> {
    now: &'a dyn Fn() -> i64,
    wait: &'a dyn Fn(Duration) -> bool,
}

/// How long the batch's pull requests wait together for Mergify to dequeue them and take them
/// back. Mergify dequeued #603 20 seconds after its run ended; the workflow's job stops at 25 minutes.
const PATIENCE: Duration = Duration::from_secs(15 * 60);

/// How long after Mergify dequeues a pull request, or ignores a `queue` comment, the next one waits.
const SETTLE: Duration = Duration::from_secs(90);

/// How many `queue` comments a pull request gets in one run at most.
const TRIES: usize = 3;

/// What Mergify answers to a `queue` comment it ignored for an earlier command.
const STILL_RUNNING: &str = "ignored because it is already running";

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
    let now = unix_now;
    let wait = |length: Duration| {
        if Instant::now() + length > deadline {
            return false;
        }
        std::thread::sleep(length);
        true
    };
    let clock = Clock {
        now: &now,
        wait: &wait,
    };
    say(&retry(&repository(), id, attempt, &gh, &clock)?);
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
fn retry(repo: &str, id: &str, attempt: &str, gh: Gh, clock: &Clock) -> Result<String> {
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
        Decision::Requeue => requeue(repo, &named, &run, gh, clock),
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
fn requeue(repo: &str, named: &str, run: &Run, gh: Gh, clock: &Clock) -> Result<String> {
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
        said.push(requeue_one(repo, number, run, gh, clock)?);
    }
    Ok(said.join("\n"))
}

/// Queues pull request `number` again when it is open and unheld, Mergify dequeued it for failed
/// checks after the queue `run` began, and it was queued again for runners fewer than `REQUEUES`
/// times in the `RUNNERS_FOR` before the run ended; says what it did. While Mergify's check is in
/// progress it has not decided yet: it is read again until it completes or the clock gives up.
fn requeue_one(repo: &str, number: u64, run: &Run, gh: Gh, clock: &Clock) -> Result<String> {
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
        if !(clock.wait)(LOOK_AGAIN) {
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
    let Some(dequeued) = unix_seconds(&completed) else {
        return Err(format!("GitHub gave #{number}'s dequeue as {completed:?}."));
    };
    let mut ready = dequeued + SETTLE.as_secs() as i64;
    for _ in 0..TRIES {
        let left = ready - (clock.now)();
        if left > 0 && !(clock.wait)(Duration::from_secs(left as u64)) {
            return Ok(format!(
                "#{number}: no time was left to queue it again; queue it by hand."
            ));
        }
        let posted = gh(&[
            "api",
            &format!("repos/{repo}/issues/{number}/comments"),
            "-f",
            &format!("body={QUEUE_COMMAND}"),
            "--jq",
            ".created_at",
        ])?;
        match mergify_answer(repo, number, sha, posted.trim(), gh, clock)? {
            Answer::Queued => return Ok(format!("#{number} is queued again.")),
            Answer::StillRunning(at) => ready = at + SETTLE.as_secs() as i64,
            Answer::Silent => {
                return Ok(format!(
                    "#{number}: Mergify had not answered `{QUEUE_COMMAND}` in time; check that it is queued."
                ));
            }
        }
    }
    Ok(format!(
        "#{number}: Mergify ignored `{QUEUE_COMMAND}` {TRIES} times for an earlier command; queue it by hand."
    ))
}

#[derive(Debug, PartialEq)]
enum Answer {
    Queued,
    /// It ignored the comment for an earlier command still running, at this time.
    StillRunning(i64),
    Silent,
}

/// What Mergify did with the `queue` comment sent at `posted` on pull request `number`, whose head
/// is `sha`: a Mergify check begun since says it queued it.
fn mergify_answer(
    repo: &str,
    number: u64,
    sha: &str,
    posted: &str,
    gh: Gh,
    clock: &Clock,
) -> Result<Answer> {
    loop {
        let begun = gh(&[
            "api",
            &format!("repos/{repo}/commits/{sha}/check-runs?check_name=Mergify%20Merge%20Queue"),
            "--jq",
            &format!(r#"[.check_runs[] | select(.started_at >= "{posted}")] | length"#),
        ])?;
        if begun.trim().parse::<usize>().is_ok_and(|begun| begun > 0) {
            return Ok(Answer::Queued);
        }
        let ignored = gh(&[
            "api",
            "--paginate",
            &format!("repos/{repo}/issues/{number}/comments?since={posted}&per_page=100"),
            "--jq",
            &format!(
                r#".[] | select(.user.login == "{MERGIFY}" and .created_at >= "{posted}" and (.body | contains("{STILL_RUNNING}"))) | .created_at"#
            ),
        ])?;
        if let Some(at) = ignored.lines().find_map(unix_seconds) {
            return Ok(Answer::StillRunning(at));
        }
        if !(clock.wait)(LOOK_AGAIN) {
            return Ok(Answer::Silent);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::cell::{Cell, RefCell};

    use super::*;

    const DEQUEUED_AT: &str = "2026-12-09T18:13:35Z";

    fn stamp(seconds: i64) -> String {
        let day = seconds - unix_seconds("2026-12-09T00:00:00Z").unwrap();
        format!(
            "2026-12-09T{:02}:{:02}:{:02}Z",
            day / 3600,
            day % 3600 / 60,
            day % 60
        )
    }

    #[test]
    fn a_queue_comment_mergify_ignores_for_its_earlier_command_is_sent_again_once_it_settles() {
        let dequeued = unix_seconds(DEQUEUED_AT).unwrap();
        let now = Cell::new(dequeued + 14);
        let posted: RefCell<Vec<i64>> = RefCell::new(Vec::new());
        let gh = |args: &[&str]| -> Result<String> {
            let path = args.iter().find(|arg| arg.starts_with("repos/")).unwrap();
            let jq = args.last().unwrap();
            let posted_so_far = posted.borrow().clone();
            Ok(if path.ends_with("/pulls/975") {
                "open\tfed5d91\tfalse\n".into()
            } else if path.contains("/check-runs") && jq.contains("@tsv") {
                format!("completed\t{DEQUEUED_FOR_CHECKS}\t{DEQUEUED_AT}\n")
            } else if path.contains("/check-runs") {
                (if posted_so_far.len() >= 2 { "1" } else { "0" }).into()
            } else if args.contains(&"-f") {
                posted.borrow_mut().push(now.get());
                format!("{}\n", stamp(now.get()))
            } else if path.contains("comments?since=") && posted_so_far.len() == 1 {
                format!("{}\n", stamp(posted_so_far[0] + 11))
            } else {
                String::new()
            })
        };
        let clock_now = || now.get();
        let wait = |length: Duration| {
            now.set(now.get() + length.as_secs() as i64);
            true
        };
        let clock = Clock {
            now: &clock_now,
            wait: &wait,
        };
        let run = Run {
            event: "pull_request".into(),
            branch: "mergify/merge-queue/12cd2e4e55".into(),
            status: "completed".into(),
            conclusion: "failure".into(),
            attempt: "1".into(),
            repository: "owner/repo".into(),
            sha: "abc".into(),
            created: "2026-12-09T17:37:40Z".into(),
            ended: "2026-12-09T18:13:20Z".into(),
            pull_request: "982".into(),
        };
        let said = requeue_one("owner/repo", 975, &run, &gh, &clock).unwrap();
        let accepted_on_669_after = 83;
        let posted = posted.borrow();
        assert_eq!(said, "#975 is queued again.");
        assert_eq!(posted.len(), 2);
        assert!(posted[0] >= dequeued + accepted_on_669_after);
        assert!(posted[1] >= posted[0] + 11 + accepted_on_669_after);
    }
}

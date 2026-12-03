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
//! - A pull request's or main's run: its failed jobs run again (`gh run rerun --failed`), once. The
//!   run again is GitHub's own token's doing, and GitHub starts no workflow for what that token
//!   does, so its end calls this command no more. A pull request's run is left once its pull
//!   request has a newer commit: running the old one again would cancel the new one's run.
//! - A merge queue run (`mergify/merge-queue/*`, a draft Mergify opened): Mergify has already
//!   dequeued the pull requests it tested and closed the draft, so running it again would decide
//!   nothing. Each of them that Mergify dequeued for failed checks during this run is queued again
//!   (`@mergifyio queue`), twice at most for a pull request, and never one labelled `hold`. The
//!   run can end before Mergify has dequeued them (#603 on 2026-12-02: its check still said
//!   "Running merge queue checks" when this command read it, and "Dequeued — checks failed" 20
//!   seconds later), so it looks again while Mergify's check is still in progress, for five minutes
//!   at most.
//! - A run from a fork is left: its `ci.yml` is the fork's own.

use std::time::{Duration, Instant};

use crate::util::{Result, output, repository, say};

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

/// How many times a pull request is queued again for runners at most.
const REQUEUES: usize = 2;

/// The comment that queues a pull request again (`.mergify.yml` lets this workflow's bot send it).
const QUEUE_COMMAND: &str = "@mergifyio queue";

/// The bot a workflow's `GITHUB_TOKEN` comments as.
const WORKFLOW_BOT: &str = "github-actions[bot]";

/// The run, tab-separated: what `Run` holds, in its order.
const RUN: &str = r#"[.event, .head_branch, .status, .conclusion, .run_attempt, .head_repository.full_name, .head_sha, .created_at, (.pull_requests[0].number // "")] | @tsv"#;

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
    match decide(repo, attempt, &run, &jobs, &annotated)? {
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

/// Whether `run` of `repo`, whose `attempt`th attempt ended, is tried again, from its jobs and
/// whether GitHub's annotation on a job says it found no runner for it.
fn decide(
    repo: &str,
    attempt: &str,
    run: &Run,
    jobs: &[Job],
    annotated: &dyn Fn(&Job) -> Result<bool>,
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
    if run.attempt != "1" {
        return leave("it was run again once already.");
    }
    Ok(Decision::RunAgain)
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
        said.push(requeue_one(repo, number, &run.created, gh, wait)?);
    }
    Ok(said.join("\n"))
}

/// Queues pull request `number` again when it is open and unheld, Mergify dequeued it for failed
/// checks after `since` (the queue run's start), and it was queued again for runners fewer than
/// twice; says what it did. While Mergify's check is in progress it has not decided yet: it is read
/// again until it completes or `wait` gives up.
fn requeue_one(repo: &str, number: u64, since: &str, gh: Gh, wait: Wait) -> Result<String> {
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
    let sent = gh(&[
        "api",
        "--paginate",
        &format!("repos/{repo}/issues/{number}/comments?per_page=100"),
        "--jq",
        &format!(
            r#".[] | select(.user.login == "{WORKFLOW_BOT}" and (.body | startswith("{QUEUE_COMMAND}"))) | .id"#
        ),
    ])?
    .lines()
    .count();
    if sent >= REQUEUES {
        return Ok(format!(
            "#{number} was queued again for runners {sent} times already; queue it by hand."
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
        let cases: [Case; 11] = [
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
                "a run is run again once at most",
                a_run("push", "main", "2"),
                "2",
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
            let decision =
                decide(REPO, attempt, &run, &parse_jobs(jobs), &|_| Ok(no_runner)).unwrap();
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
    /// and time, tab-separated; one per look, the last one again after), `sent` queue comments
    /// already; a draft of Mergify's naming #7. Writes are recorded; the deadline lets `patience`
    /// waits pass.
    struct Fake<'a> {
        run: String,
        jobs: &'a str,
        head: &'a str,
        held: bool,
        check: &'a [&'a str],
        looked: Cell<usize>,
        patience: usize,
        sent: usize,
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
            } else if path.contains("/actions/runs/9/attempts/") {
                self.jobs.to_string()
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
                "1\n".repeat(self.sent)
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
                run.pull_request,
            ]
            .join("\t"),
            jobs,
            head: "abc123",
            held: false,
            check: &[DEQUEUED],
            looked: Cell::new(0),
            patience: 3,
            sent: 0,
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
            usize,
            &'static str,
            bool,
        );
        let cases: [Case; 12] = [
            ("dequeued by this run", false, &[DEQUEUED], 0, MERGIFY, true),
            (
                "dequeued by this run after it ended (#603)",
                false,
                &[RUNNING, DEQUEUED],
                0,
                MERGIFY,
                true,
            ),
            (
                "dequeued by this run, with the deadline's last look",
                false,
                &[RUNNING, RUNNING, RUNNING, DEQUEUED],
                0,
                MERGIFY,
                true,
            ),
            (
                "Mergify still deciding at the deadline",
                false,
                &[RUNNING, RUNNING, RUNNING, RUNNING, DEQUEUED],
                0,
                MERGIFY,
                false,
            ),
            (
                "queued again once before",
                false,
                &[DEQUEUED],
                1,
                MERGIFY,
                true,
            ),
            (
                "queued again twice already",
                false,
                &[DEQUEUED],
                2,
                MERGIFY,
                false,
            ),
            ("held", true, &[DEQUEUED], 0, MERGIFY, false),
            (
                "dequeued before this run began",
                false,
                &["completed\tDequeued — checks failed\t2026-12-01T21:00:00Z"],
                0,
                MERGIFY,
                false,
            ),
            (
                "dequeued for a conflict",
                false,
                &["completed\tDequeued — conflict with base branch\t2026-12-01T22:22:40Z"],
                0,
                MERGIFY,
                false,
            ),
            (
                "still in the queue",
                false,
                &["completed\tEmbarked in merge queue\t2026-12-01T22:22:40Z"],
                0,
                MERGIFY,
                false,
            ),
            ("no check of Mergify's", false, &["\t\t"], 0, MERGIFY, false),
            (
                "a draft Mergify did not open",
                false,
                &[DEQUEUED],
                0,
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
        requeue_one(REPO, 7, "2026-12-01T22:07:00Z", &gh, &|| true).unwrap();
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

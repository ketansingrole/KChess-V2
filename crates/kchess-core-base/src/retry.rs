use std::future::Future;
use std::time::Duration;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Backoff {
    pub first: Duration,
    pub most: Duration,
}

impl Default for Backoff {
    fn default() -> Backoff {
        Backoff {
            first: Duration::from_millis(500),
            most: Duration::from_secs(15),
        }
    }
}

impl Backoff {
    pub fn after(&self, failures: u32) -> Duration {
        let doubled = 2u32.checked_pow(failures).unwrap_or(u32::MAX);
        self.first.saturating_mul(doubled).min(self.most)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Retry {
    pub backoff: Backoff,
    pub budget: Duration,
}

impl Retry {
    pub async fn run<T, E, Op, Fut>(
        &self,
        again: impl FnMut(&E) -> bool,
        attempt: Op,
    ) -> Result<T, E>
    where
        Op: FnMut() -> Fut,
        Fut: Future<Output = Result<T, E>>,
    {
        self.attempts(0, again, attempt).await
    }

    pub async fn run_after_a_failure<T, E, Op, Fut>(
        &self,
        again: impl FnMut(&E) -> bool,
        attempt: Op,
    ) -> Result<T, E>
    where
        Op: FnMut() -> Fut,
        Fut: Future<Output = Result<T, E>>,
    {
        self.attempts(1, again, attempt).await
    }

    async fn attempts<T, E, Op, Fut>(
        &self,
        failed: u32,
        mut again: impl FnMut(&E) -> bool,
        mut attempt: Op,
    ) -> Result<T, E>
    where
        Op: FnMut() -> Fut,
        Fut: Future<Output = Result<T, E>>,
    {
        let mut waited = Duration::ZERO;
        for failures in 0..failed {
            let wait = self.backoff.after(failures);
            tokio::time::sleep(wait).await;
            waited += wait;
        }
        let mut failures = failed;
        loop {
            match attempt().await {
                Ok(done) => return Ok(done),
                Err(cause) if waited >= self.budget || !again(&cause) => return Err(cause),
                Err(_) => {}
            }
            let wait = self.backoff.after(failures);
            tokio::time::sleep(wait).await;
            (failures, waited) = (failures + 1, waited + wait);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use super::*;

    const POLICY: Retry = Retry {
        backoff: Backoff {
            first: Duration::from_secs(1),
            most: Duration::from_secs(4),
        },
        budget: Duration::from_secs(10),
    };

    #[derive(Debug, PartialEq)]
    enum Failure {
        ForNow,
        ForGood,
    }

    async fn attempted(
        answers: Vec<Result<u32, Failure>>,
        after_a_failure: bool,
    ) -> (Result<u32, Failure>, Vec<u64>) {
        let start = tokio::time::Instant::now();
        let answers = RefCell::new(answers.into_iter());
        let at = RefCell::new(Vec::new());
        let attempt = || {
            at.borrow_mut().push(start.elapsed().as_secs());
            let answer = answers.borrow_mut().next().unwrap_or(Err(Failure::ForNow));
            async move { answer }
        };
        let again = |cause: &Failure| *cause == Failure::ForNow;
        let result = if after_a_failure {
            POLICY.run_after_a_failure(again, attempt).await
        } else {
            POLICY.run(again, attempt).await
        };
        (result, at.into_inner())
    }

    #[tokio::test(start_paused = true)]
    async fn a_failure_for_now_is_tried_again_after_a_growing_wait() {
        let (result, at) = attempted(
            vec![Err(Failure::ForNow), Err(Failure::ForNow), Ok(7)],
            false,
        )
        .await;
        assert_eq!(result, Ok(7));
        assert_eq!(at, [0, 1, 3]);
    }

    #[tokio::test(start_paused = true)]
    async fn a_failure_for_good_is_answered_at_once() {
        let (result, at) = attempted(
            vec![Err(Failure::ForNow), Err(Failure::ForGood), Ok(7)],
            false,
        )
        .await;
        assert_eq!(result, Err(Failure::ForGood));
        assert_eq!(at, [0, 1]);
    }

    #[tokio::test(start_paused = true)]
    async fn the_last_failure_is_answered_once_the_budget_is_spent() {
        let (result, at) = attempted(Vec::new(), false).await;
        assert_eq!(result, Err(Failure::ForNow));
        assert_eq!(at, [0, 1, 3, 7, 11]);
    }

    #[tokio::test(start_paused = true)]
    async fn after_a_failure_the_first_attempt_waits_as_a_second_would() {
        let (result, at) = attempted(vec![Err(Failure::ForNow), Ok(7)], true).await;
        assert_eq!(result, Ok(7));
        assert_eq!(at, [1, 3]);
    }
}

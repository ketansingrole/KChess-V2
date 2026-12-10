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
        self.attempts(0, std::future::pending, again, attempt).await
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
        self.attempts(1, std::future::pending, again, attempt).await
    }

    pub async fn run_after_a_failure_or_sooner<T, E, Op, Fut, Sooner, Woken>(
        &self,
        sooner: Sooner,
        again: impl FnMut(&E) -> bool,
        attempt: Op,
    ) -> Result<T, E>
    where
        Op: FnMut() -> Fut,
        Fut: Future<Output = Result<T, E>>,
        Sooner: FnMut() -> Woken,
        Woken: Future<Output = ()>,
    {
        self.attempts(1, sooner, again, attempt).await
    }

    async fn attempts<T, E, Op, Fut, Sooner, Woken>(
        &self,
        failed: u32,
        mut sooner: Sooner,
        mut again: impl FnMut(&E) -> bool,
        mut attempt: Op,
    ) -> Result<T, E>
    where
        Op: FnMut() -> Fut,
        Fut: Future<Output = Result<T, E>>,
        Sooner: FnMut() -> Woken,
        Woken: Future<Output = ()>,
    {
        let mut waited = Duration::ZERO;
        let mut failures = 0;
        while failures < failed {
            waited = waited.saturating_add(self.wait(failures, &mut sooner).await);
            failures += 1;
        }
        loop {
            match attempt().await {
                Ok(done) => return Ok(done),
                Err(cause) if waited >= self.budget || !again(&cause) => return Err(cause),
                Err(_) => {}
            }
            waited = waited.saturating_add(self.wait(failures, &mut sooner).await);
            failures += 1;
        }
    }

    async fn wait<Woken: Future<Output = ()>>(
        &self,
        failures: u32,
        sooner: &mut impl FnMut() -> Woken,
    ) -> Duration {
        let wait = self.backoff.after(failures);
        tokio::select! {
            () = tokio::time::sleep(wait) => {}
            () = sooner() => {}
        }
        wait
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

    #[derive(Clone, Copy, PartialEq)]
    enum Start {
        Now,
        AfterAFailure,
        AfterAFailureOrWhenWoken,
    }

    async fn attempted(
        answers: Vec<Result<u32, Failure>>,
        how: Start,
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
        let result = match how {
            Start::Now => POLICY.run(again, attempt).await,
            Start::AfterAFailure => POLICY.run_after_a_failure(again, attempt).await,
            Start::AfterAFailureOrWhenWoken => {
                let woken = start + Duration::from_secs(2);
                let sooner = || async move {
                    if tokio::time::Instant::now() < woken {
                        tokio::time::sleep_until(woken).await;
                    } else {
                        std::future::pending::<()>().await;
                    }
                };
                POLICY
                    .run_after_a_failure_or_sooner(sooner, again, attempt)
                    .await
            }
        };
        (result, at.into_inner())
    }

    #[tokio::test(start_paused = true)]
    async fn a_failure_for_now_is_tried_again_after_a_growing_wait() {
        let (result, at) = attempted(
            vec![Err(Failure::ForNow), Err(Failure::ForNow), Ok(7)],
            Start::Now,
        )
        .await;
        assert_eq!(result, Ok(7));
        assert_eq!(at, [0, 1, 3]);
    }

    #[tokio::test(start_paused = true)]
    async fn a_failure_for_good_is_answered_at_once() {
        let (result, at) = attempted(
            vec![Err(Failure::ForNow), Err(Failure::ForGood), Ok(7)],
            Start::Now,
        )
        .await;
        assert_eq!(result, Err(Failure::ForGood));
        assert_eq!(at, [0, 1]);
    }

    #[tokio::test(start_paused = true)]
    async fn the_last_failure_is_answered_once_the_budget_is_spent() {
        let (result, at) = attempted(Vec::new(), Start::Now).await;
        assert_eq!(result, Err(Failure::ForNow));
        assert_eq!(at, [0, 1, 3, 7, 11]);
    }

    #[tokio::test(start_paused = true)]
    async fn after_a_failure_the_first_attempt_waits_as_a_second_would() {
        let (result, at) = attempted(vec![Err(Failure::ForNow), Ok(7)], Start::AfterAFailure).await;
        assert_eq!(result, Ok(7));
        assert_eq!(at, [1, 3]);
    }

    #[tokio::test(start_paused = true)]
    async fn a_wake_cuts_a_wait_short_and_the_waits_after_it_still_grow() {
        let (result, at) = attempted(
            vec![Err(Failure::ForNow), Err(Failure::ForNow), Ok(7)],
            Start::AfterAFailureOrWhenWoken,
        )
        .await;
        assert_eq!(result, Ok(7));
        assert_eq!(at, [1, 2, 6]);
    }
}

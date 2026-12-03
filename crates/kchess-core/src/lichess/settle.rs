//! A write whose outcome is unknown, settled by reading what Lichess holds rather than by sending
//! it again: its answer was lost or late, or Lichess failed while answering, so it may have been
//! done. A write sent again then may be done twice (a bulk pairing's games, a team message) or
//! refused for being done already (a join request answered), and either way the person is told
//! the opposite of what happened.

use std::future::Future;
use std::time::Duration;

use kchess_contracts::error::{CoreError, ErrorKind, Result as CoreResult};

use super::stream::Backoff;

/// How long Lichess is read again, while the reading fails, to settle a write.
const SETTLE_FOR: Duration = Duration::from_secs(30);
const SETTLE_RETRY: Backoff = Backoff {
    first: Duration::from_secs(1),
    most: Duration::from_secs(8),
};

/// Whether Lichess may have acted on a request that failed: its answer was lost or late, or
/// Lichess failed while answering it.
pub(crate) fn outcome_unknown(cause: &CoreError) -> bool {
    !cause.aborted
        && matches!(
            cause.kind,
            Some(ErrorKind::Offline | ErrorKind::TimedOut | ErrorKind::Unavailable)
        )
}

/// Settles a write that failed with `cause`, whose outcome is unknown: `look` reads Lichess and
/// finds the write's result there (`Some`) or not (`None`). Its result when found; `cause` when
/// Lichess shows the write undone, so it may be sent again; and `unsure`, an error saying to look
/// before trying again, when Lichess cannot be read for a while.
pub(crate) async fn settle<T, F, Fut>(cause: CoreError, unsure: &str, mut look: F) -> CoreResult<T>
where
    F: FnMut() -> Fut,
    Fut: Future<Output = CoreResult<Option<T>>>,
{
    let (mut failures, mut waited) = (0, Duration::ZERO);
    loop {
        match look().await {
            Ok(Some(done)) => return Ok(done),
            Ok(None) => return Err(cause),
            Err(read)
                if !(outcome_unknown(&read) || read.kind == Some(ErrorKind::RateLimited))
                    || waited >= SETTLE_FOR =>
            {
                return Err(CoreError::new(unsure).with_kind(ErrorKind::Unavailable));
            }
            Err(_) => {}
        }
        let wait = SETTLE_RETRY.after(failures);
        tokio::time::sleep(wait).await;
        (failures, waited) = (failures + 1, waited + wait);
    }
}

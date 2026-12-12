use std::future::Future;
use std::time::Duration;

use kchess_contracts::error::{CoreError, ErrorKind, Result as CoreResult};
use kchess_core_base::retry::{Backoff, Retry};

const SETTLE: Retry = Retry {
    backoff: Backoff {
        first: Duration::from_secs(1),
        most: Duration::from_secs(8),
    },
    budget: Duration::from_secs(30),
};

pub(crate) async fn settle<T, F, Fut>(
    cause: CoreError,
    unsure: kchess_contracts::said::Said,
    look: F,
) -> CoreResult<T>
where
    F: FnMut() -> Fut,
    Fut: Future<Output = CoreResult<Option<T>>>,
{
    match read_again(look).await {
        Ok(Some(done)) => Ok(done),
        Ok(None) => Err(cause),
        Err(_) => Err(CoreError::new(unsure).with_kind(ErrorKind::Unavailable)),
    }
}

pub(crate) async fn read_again<T, F, Fut>(read: F) -> CoreResult<T>
where
    F: FnMut() -> Fut,
    Fut: Future<Output = CoreResult<T>>,
{
    SETTLE.run(CoreError::is_transient, read).await
}

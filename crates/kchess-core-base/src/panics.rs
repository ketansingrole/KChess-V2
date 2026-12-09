//! Panics reach the host's log. A panic is caught around each core call (`tasks::caught`) or by
//! tokio when a task panics, so the process survives; without this hook its message would go
//! only to stderr, which a packaged app does not keep.

use std::panic::PanicHookInfo;
use std::sync::{Arc, Once, RwLock, Weak};

use crate::host::{Host, Level};

/// The host of the core opened last; weak, so a closed core's host is not kept alive.
static HOST: RwLock<Option<Weak<dyn Host>>> = RwLock::new(None);
static INSTALL: Once = Once::new();

/// Send panics to `host`'s log from now on, keeping the previous hook (stderr) as well.
pub fn report_to(host: &Arc<dyn Host>) {
    if let Ok(mut current) = HOST.write() {
        *current = Some(Arc::downgrade(host));
    }
    INSTALL.call_once(|| {
        let previous = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            report(info);
            previous(info);
        }));
    });
}

fn report(info: &PanicHookInfo<'_>) {
    // `try_read`: a panic while the host is being replaced must not deadlock the hook.
    let Some(host) = HOST
        .try_read()
        .ok()
        .and_then(|current| current.as_ref().and_then(Weak::upgrade))
    else {
        return;
    };
    host.log(Level::Error, "panic", &kchess_host::panic_message(info));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_host::TestHost;

}

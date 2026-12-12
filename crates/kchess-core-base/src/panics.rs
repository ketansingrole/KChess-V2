use std::panic::PanicHookInfo;
use std::sync::{Arc, Once, RwLock, Weak};

use crate::host::{Host, Level};

static HOST: RwLock<Option<Weak<dyn Host>>> = RwLock::new(None);
static INSTALL: Once = Once::new();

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
    let Some(host) = HOST
        .try_read()
        .ok()
        .and_then(|current| current.as_ref().and_then(Weak::upgrade))
    else {
        return;
    };
    host.log(Level::Error, "panic", &kchess_host::panic_message(info));
}

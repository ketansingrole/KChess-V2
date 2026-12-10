use std::sync::Once;
use std::time::Duration;

pub const SILENT_CONNECTION_PINGED_AFTER: Duration = Duration::from_secs(10);
pub const UNANSWERED_PING_DROPS_CONNECTION_AFTER: Duration = Duration::from_secs(10);

pub fn client() -> reqwest::ClientBuilder {
    static PROVIDER: Once = Once::new();
    PROVIDER.call_once(|| {
        rustls::crypto::ring::default_provider()
            .install_default()
            .ok();
    });
    reqwest::Client::builder()
        .http2_keep_alive_interval(SILENT_CONNECTION_PINGED_AFTER)
        .http2_keep_alive_timeout(UNANSWERED_PING_DROPS_CONNECTION_AFTER)
        .http2_keep_alive_while_idle(false)
}

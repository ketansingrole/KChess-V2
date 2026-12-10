use std::sync::Once;

pub fn client() -> reqwest::ClientBuilder {
    static PROVIDER: Once = Once::new();
    PROVIDER.call_once(|| {
        rustls::crypto::ring::default_provider()
            .install_default()
            .ok();
    });
    #[expect(
        clippy::disallowed_methods,
        reason = "the one client builder, started once the TLS provider is installed"
    )]
    reqwest::Client::builder()
}


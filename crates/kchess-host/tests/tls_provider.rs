#[test]
fn reqwest_finds_the_tls_provider_only_once_kchess_host_has_installed_it() {
    let before = std::panic::catch_unwind(reqwest::Client::default);
    assert!(before.is_err());
    kchess_host::http::client().build().unwrap();
    drop(reqwest::Client::default());
}

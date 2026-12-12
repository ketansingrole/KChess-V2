use kchess_core::{Config, Core};
use kchess_core_base::test_host::TestHost;

#[tokio::test]
async fn a_fresh_profile_starts_without_asking_the_secret_store() {
    let dir = tempfile::tempdir().expect("profile");
    let host = TestHost::new();
    let core = Core::open(Config::new(dir.path().to_path_buf()), host.clone()).expect("opens");
    let data = core.call("loadData", vec![]).await.expect("loadData");
    assert!(data.is_object());
    let asked: Vec<_> = host.named("host:request");
    assert!(
        asked.iter().all(|ask| !ask["kind"]
            .as_str()
            .unwrap_or_default()
            .starts_with("secrets.")),
        "startup asked the secret store: {asked:?}"
    );
    core.close().await;
}

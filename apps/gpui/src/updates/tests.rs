//! The `Updates` entity as Settings drives it, in the tests' app, and the release key the app
//! carries. What an update is, fetched, checked and installed, is tested in `kchess-updater`.

use super::{Package, Release, asset_name};
use std::io::{Read as _, Write as _};

#[test]
fn the_release_key_file_holds_one_key_or_none() {
    let committed = include_str!("../../update-key.pub");
    let has_key_line = committed
        .lines()
        .any(|line| !line.trim().is_empty() && !line.trim().starts_with('#'));
    assert_eq!(super::update_key().is_some(), has_key_line);
}

/// A server whose `n`th request is answered with `answers[n]` (the last one from then on):
/// its base URL, and how many requests it heard.
fn answers(
    answers: Vec<(&'static str, Vec<u8>)>,
) -> (String, std::sync::Arc<std::sync::atomic::AtomicUsize>) {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let asked = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let heard = std::sync::Arc::clone(&asked);
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            let mut request = Vec::new();
            let mut byte = [0u8; 1];
            while !request.ends_with(b"\r\n\r\n") && stream.read(&mut byte).unwrap_or(0) == 1 {
                request.push(byte[0]);
            }
            let count = heard.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            let (status, body) = &answers[count.min(answers.len() - 1)];
            let _ = write!(
                stream,
                "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            let _ = stream.write_all(body);
            let _ = stream.set_read_timeout(Some(kchess_testkit::HANG_UP_WAIT));
            let _ = std::io::copy(&mut stream, &mut std::io::sink());
        }
    });
    (base, asked)
}

/// A release offering `version` for this platform's package, as the feed answers it.
fn release_json(version: &str) -> serde_json::Value {
    let package = Package::for_platform().unwrap();
    let name = asset_name(version, package).unwrap();
    serde_json::json!({
        "tag_name": format!("v{version}"),
        "assets": [{ "name": name, "browser_download_url": "http://127.0.0.1:9/pkg", "size": 1 }],
    })
}

/// A release offering `version` for this platform's package.
fn release_of(version: &str) -> Release {
    serde_json::from_value(release_json(version)).unwrap()
}

/// What `download` says in a build with no download folder, as the tests' app is: proof that a
/// download started.
const NO_FOLDER: &str = "KChess has no private folder to download the update to";

/// The tests' app checking `feed` as an older KChess, with nowhere to download to.
fn checking(app: &mut crate::e2e::Harness, feed: String) -> gpui_kit::Entity<super::Updates> {
    let updates = app.with_window(|_, cx| cx.global::<super::UpdatesHandle>().0.clone());
    app.cx.update(|cx| {
        updates.update(cx, |updates, cx| {
            updates.feed = Some(feed);
            updates.workspace = None;
            updates.current = "2026.11.0".into();
            cx.notify();
        });
    });
    updates
}


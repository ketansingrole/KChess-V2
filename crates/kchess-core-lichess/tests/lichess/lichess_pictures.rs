use std::sync::Arc;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use fixtures::{Recording, Reply, Request, serve};
use kchess_contracts::types::PictureFormat;
use kchess_core_base::host::Host;
use kchess_core_base::net::Http;
use kchess_core_lichess::lichess::pictures::{
    MAX_PICTURE_BYTES, MAX_PICTURE_REDIRECTS, Pictures, client_builder, format_of, on_lichess,
};
use reqwest::Url;
use tokio::sync::mpsc;

use crate::fixtures;

const PNG: &[u8] = &[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a, 1, 2, 3];

fn pictures(base: &str, host: &Arc<Recording>) -> Pictures {
    let http = Http::from(client_builder().no_proxy().build().expect("a client"));
    Pictures::new(
        Arc::clone(host) as Arc<dyn Host>,
        Arc::clone(host) as Arc<dyn kchess_core_store::usage::Meter>,
        http,
        tokio_util::sync::CancellationToken::new(),
        Some(base),
    )
}

fn redirect(to: &str) -> Reply {
    Reply::WithHeaders(302, vec![("Location", to.to_string())], String::new())
}

fn picture() -> Reply {
    Reply::Bytes(
        200,
        vec![("Content-Type", "image/png".into())],
        PNG.to_vec(),
    )
}

fn paths(requests: &[Request]) -> Vec<String> {
    requests
        .iter()
        .map(|request| request.target.clone())
        .collect()
}

#[test]
fn only_https_lichess_hosts_hold_pictures() {
    let on = |url: &str| Url::parse(url).is_ok_and(|url| on_lichess(&url));
    assert!(on(
        "https://image.lichess1.org/display?h=400&op=thumbnail&path=relay.jpg"
    ));
    assert!(on(
        "https://image.lichess.org/display?fmt=webp&path=relay.webp"
    ));
    assert!(on("https://lichess.org/assets/cover.png"));
    assert!(!on("http://image.lichess1.org/cover.jpg"));
    assert!(!on("https://image.lichess1.org.example.com/cover.jpg"));
    assert!(!on("https://lichess.org:8443/cover.jpg"));
    assert!(!on("https://someone@lichess.org/cover.jpg"));
    assert!(!on("file:///etc/passwd"));
}

#[test]
fn a_picture_is_known_by_its_first_bytes() {
    assert_eq!(format_of(PNG), Some(PictureFormat::Png));
    assert_eq!(
        format_of(&[0xff, 0xd8, 0xff, 0xe0]),
        Some(PictureFormat::Jpeg)
    );
    assert_eq!(format_of(b"GIF89a"), Some(PictureFormat::Gif));
    assert_eq!(
        format_of(b"RIFF\0\0\0\0WEBPVP8 "),
        Some(PictureFormat::Webp)
    );
    assert_eq!(format_of(b"<!doctype html>"), None);
}

#[tokio::test]
async fn a_redirect_between_lichess_hosts_is_followed_at_the_stand_in() {
    let fixture = serve(|seen: &Request| match seen.path() {
        "/old.png" => redirect("https://image.lichess.org/new.png?w=800"),
        "/new.png" => picture(),
        _ => Reply::Json(404, "{}".into()),
    })
    .await;
    let host = Arc::new(Recording::default());
    let read = pictures(&fixture.base, &host)
        .fetch("https://image.lichess1.org/old.png")
        .await
        .expect("the picture");
    assert_eq!(read.format, PictureFormat::Png);
    assert_eq!(STANDARD.decode(read.base64).expect("base64"), PNG);
    assert_eq!(paths(&fixture.requests()), ["/old.png", "/new.png?w=800"]);
    let counted: u64 = host
        .usage_events()
        .iter()
        .filter(|event| event["category"] == "watch")
        .map(|event| event["requests"].as_u64().unwrap_or(0))
        .sum();
    assert_eq!(counted, 2);
}

#[tokio::test]
async fn a_redirect_off_lichess_is_not_followed() {
    let fixture = serve(|_: &Request| redirect("https://example.com/cover.png")).await;
    let host = Arc::new(Recording::default());
    let refused = pictures(&fixture.base, &host)
        .fetch("https://image.lichess.org/cover.png")
        .await;
    assert!(refused.is_err());
    assert_eq!(paths(&fixture.requests()), ["/cover.png"]);
}

#[tokio::test]
async fn redirects_end_after_a_few() {
    let fixture = serve(|_: &Request| redirect("https://image.lichess.org/again.png")).await;
    let host = Arc::new(Recording::default());
    let refused = pictures(&fixture.base, &host)
        .fetch("https://image.lichess.org/again.png")
        .await;
    assert!(refused.is_err());
    assert_eq!(fixture.requests().len(), MAX_PICTURE_REDIRECTS + 1);
}

#[tokio::test]
async fn an_address_off_lichess_is_never_asked() {
    let fixture = serve(|_: &Request| picture()).await;
    let host = Arc::new(Recording::default());
    let refused = pictures(&fixture.base, &host)
        .fetch("https://example.com/cover.png")
        .await;
    assert!(refused.is_err());
    assert!(fixture.requests().is_empty());
}

#[tokio::test]
async fn a_picture_too_large_is_refused_whether_or_not_its_size_is_said() {
    let fixture = serve(|seen: &Request| {
        if seen.path() == "/said.png" {
            let mut body = PNG.to_vec();
            body.resize(MAX_PICTURE_BYTES + 1, 0);
            return Reply::Bytes(200, Vec::new(), body);
        }
        let (tx, rx) = mpsc::unbounded_channel::<String>();
        tx.send("x".repeat(MAX_PICTURE_BYTES / 2)).ok();
        tx.send("x".repeat(MAX_PICTURE_BYTES / 2 + 1)).ok();
        Reply::StreamText(200, "image/png", rx)
    })
    .await;
    let host = Arc::new(Recording::default());
    let pictures = pictures(&fixture.base, &host);
    assert!(
        pictures
            .fetch("https://image.lichess.org/said.png")
            .await
            .is_err()
    );
    assert!(
        pictures
            .fetch("https://image.lichess.org/streamed.png")
            .await
            .is_err()
    );
}

#[tokio::test]
async fn a_page_in_place_of_a_picture_is_refused() {
    let fixture =
        serve(|_: &Request| Reply::Text(200, "text/html", "<!doctype html>".into())).await;
    let host = Arc::new(Recording::default());
    let refused = pictures(&fixture.base, &host)
        .fetch("https://image.lichess.org/cover.png")
        .await;
    assert!(refused.is_err());
}

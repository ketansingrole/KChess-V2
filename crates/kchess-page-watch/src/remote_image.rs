//! Pictures Lichess serves for the app to show, such as a broadcast's cover. Only Lichess's own
//! hosts are asked (`lichess.org`, `image.lichess.org` and the older `image.lichess1.org`, which
//! sends to it), and a redirect is followed only between them; each picture is bounded in size,
//! read once and kept for the session. A picture that cannot be had leaves its placeholder, and
//! why is logged. Every picture is read on one background runtime through one client, so the
//! covers of a page share a connection (over HTTP/2, one for all of them) instead of a handshake
//! each. With a local stand-in for Lichess (`TestLichessOrigin`) the same addresses are read there.

use kchess_ui::text;
use std::collections::HashMap;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use gpui_kit::*;
use kchess_ui_app::core::TestLichessOrigin;
use kchess_ui_app::log::ResultExt as _;
use reqwest::Url;

/// The hosts pictures may come from.
const HOSTS: [&str; 3] = ["lichess.org", "image.lichess.org", "image.lichess1.org"];
/// A cover is a few hundred kilobytes; anything far larger is not one.
const MAX_BYTES: usize = 4 * 1024 * 1024;
/// Redirects followed for one picture: the old host sends to the new one, once.
const MAX_REDIRECTS: usize = 3;

enum State {
    Loading,
    Ready(Arc<Image>),
    Failed,
}

/// The pictures asked for, by address. Views observe it to show a picture once it arrives.
#[derive(Default)]
pub(crate) struct RemoteImages {
    images: HashMap<String, State>,
}

struct RemoteImagesHandle(Entity<RemoteImages>);

impl Global for RemoteImagesHandle {}

pub(crate) fn handle(cx: &mut App) -> Entity<RemoteImages> {
    if !cx.has_global::<RemoteImagesHandle>() {
        let images = cx.new(|_| RemoteImages::default());
        cx.set_global(RemoteImagesHandle(images));
    }
    cx.global::<RemoteImagesHandle>().0.clone()
}

/// Whether `url` is an https address on one of Lichess's hosts.
fn allowed(url: &Url) -> bool {
    url.scheme() == "https"
        && url.port().is_none()
        && url.host_str().is_some_and(|host| HOSTS.contains(&host))
}

/// Where `url` is read: itself, or its path and query at the stand-in `origin`. A run pointed
/// at Lichess itself (`KCHESS_E2E_LICHESS=https://lichess.org`) reads its pictures where they are.
fn routed(url: &Url, origin: Option<&str>) -> Result<Url, String> {
    let Some(origin) = origin else {
        return Ok(url.clone());
    };
    let mut at = Url::parse(origin).map_err(|error| text::watch::the_stand_in(origin, &error))?;
    if allowed(&at) {
        return Ok(url.clone());
    }
    at.set_path(url.path());
    at.set_query(url.query());
    Ok(at)
}

/// The picture's format from its first bytes; only the formats a cover comes in.
fn format_of(bytes: &[u8]) -> Option<ImageFormat> {
    match bytes {
        [0x89, b'P', b'N', b'G', ..] => Some(ImageFormat::Png),
        [0xff, 0xd8, 0xff, ..] => Some(ImageFormat::Jpeg),
        [b'G', b'I', b'F', b'8', ..] => Some(ImageFormat::Gif),
        [
            b'R',
            b'I',
            b'F',
            b'F',
            _,
            _,
            _,
            _,
            b'W',
            b'E',
            b'B',
            b'P',
            ..,
        ] => Some(ImageFormat::Webp),
        _ => None,
    }
}

fn client_builder() -> reqwest::ClientBuilder {
    kchess_host::http::client()
        .user_agent(kchess_contracts::USER_AGENT)
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(20))
        // `fetch` follows a redirect itself, only to Lichess's hosts.
        .redirect(reqwest::redirect::Policy::none())
}

/// The runtime pictures are read on: one thread for the session, started by the first picture.
/// A client's pooled connections belong to the runtime that opened them, so the client is only
/// used here.
fn runtime() -> Option<&'static tokio::runtime::Handle> {
    static RUNTIME: OnceLock<Option<tokio::runtime::Handle>> = OnceLock::new();
    RUNTIME
        .get_or_init(|| {
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .ok()?;
            let handle = runtime.handle().clone();
            std::thread::Builder::new()
                .name("kchess-images".into())
                .spawn(move || runtime.block_on(std::future::pending::<()>()))
                .ok()?;
            Some(handle)
        })
        .as_ref()
}

fn client() -> Option<&'static reqwest::Client> {
    static CLIENT: OnceLock<Option<reqwest::Client>> = OnceLock::new();
    CLIENT
        .get_or_init(|| client_builder().build().ok())
        .as_ref()
}

/// The picture at `url` (on Lichess's hosts) and its format, read at the stand-in `origin` when
/// there is one; or why it cannot be had.
async fn fetch(
    client: &reqwest::Client,
    mut url: Url,
    origin: Option<String>,
) -> Result<(ImageFormat, Vec<u8>), String> {
    for _ in 0..=MAX_REDIRECTS {
        let mut response = client
            .get(routed(&url, origin.as_deref())?)
            .send()
            .await
            .map_err(|error| error.to_string())?;
        let status = response.status();
        let kind = response
            .headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|kind| kind.to_str().ok())
            .unwrap_or(text::watch::NO_TYPE.as_str())
            .to_string();
        if status.is_redirection() {
            let location = response
                .headers()
                .get(reqwest::header::LOCATION)
                .and_then(|location| location.to_str().ok())
                .ok_or_else(|| text::watch::with_nowhere_to_go(&status))?;
            let next = url
                .join(location)
                .map_err(|error| text::watch::to(&status, location, &error))?;
            if !allowed(&next) {
                return Err(text::watch::to_off_lichesss_hosts(&status, &next));
            }
            url = next;
            continue;
        }
        if !status.is_success() {
            return Err(format!("{status} ({kind})"));
        }
        if response
            .content_length()
            .is_some_and(|length| length as usize > MAX_BYTES)
        {
            return Err(text::watch::over_bytes(MAX_BYTES));
        }
        let mut bytes = Vec::new();
        while let Some(chunk) = response.chunk().await.map_err(|error| error.to_string())? {
            bytes.extend_from_slice(&chunk);
            if bytes.len() > MAX_BYTES {
                return Err(text::watch::over_bytes(MAX_BYTES));
            }
        }
        let format = format_of(&bytes).ok_or_else(|| text::watch::not_a_picture(&kind))?;
        return Ok((format, bytes));
    }
    Err(text::watch::more_than_redirects(MAX_REDIRECTS))
}

impl RemoteImages {
    /// The picture at `url` once it has arrived (`want` asks for it).
    pub(crate) fn get(&self, url: &str) -> Option<Arc<Image>> {
        match self.images.get(url) {
            Some(State::Ready(image)) => Some(image.clone()),
            _ => None,
        }
    }

    /// Start reading the picture at `url`, unless it was asked for before.
    pub(crate) fn want(&mut self, url: &str, cx: &mut Context<Self>) {
        if self.images.contains_key(url) {
            return;
        }
        let Some(address) = Url::parse(url).ok().filter(allowed) else {
            self.images.insert(url.to_string(), State::Failed);
            return;
        };
        self.images.insert(url.to_string(), State::Loading);
        let origin = cx
            .try_global::<TestLichessOrigin>()
            .map(|origin| origin.0.clone());
        let (done, answer) = futures::channel::oneshot::channel();
        match (runtime(), client()) {
            (Some(runtime), Some(client)) => {
                runtime.spawn(async move {
                    // The page may have closed; nobody is waiting for the picture then.
                    done.send(fetch(client, address, origin).await).ok();
                });
            }
            _ => {
                done.send(Err(text::watch::NO_RUNTIME_TO_READ_PICTURES_ON.into()))
                    .ok();
            }
        }
        let url = url.to_string();
        cx.spawn(async move |this, cx| {
            let read = answer
                .await
                .unwrap_or_else(|_| Err(text::watch::THE_READ_WAS_DROPPED.into()))
                .map_err(|why| text::watch::the_picture_could_not_be_had(&url, &why));
            this.update(cx, |images, cx| {
                let state = read.warn_on_err().map_or(State::Failed, |(format, bytes)| {
                    State::Ready(Arc::new(Image::from_bytes(format, bytes)))
                });
                images.images.insert(url, state);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}

impl RemoteImages {
    /// How many pictures have arrived, for the end-to-end tests.
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fn arrived_count(&self) -> usize {
        self.images
            .values()
            .filter(|state| matches!(state, State::Ready(_)))
            .count()
    }
}

#[cfg(test)]
mod tests {

    use reqwest::Url;

    fn allowed(url: &str) -> bool {
        Url::parse(url).is_ok_and(|url| super::allowed(&url))
    }

    #[test]
    fn only_lichess_image_hosts_over_https() {
        assert!(allowed(
            "https://image.lichess1.org/display?h=400&op=thumbnail&path=relay.jpg"
        ));
        assert!(allowed(
            "https://image.lichess.org/display?fmt=webp&h=400&op=thumbnail&path=relay.webp"
        ));
        assert!(allowed("https://lichess.org/assets/cover.png"));
        assert!(!allowed("http://image.lichess1.org/cover.jpg"));
        assert!(!allowed("https://image.lichess1.org.example.com/cover.jpg"));
        assert!(!allowed("https://lichess.org:8443/cover.jpg"));
        assert!(!allowed("file:///etc/passwd"));
    }
}

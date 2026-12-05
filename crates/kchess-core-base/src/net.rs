//! The core's network: every HTTP request the core makes goes through an [`Http`], which sends
//! it with reqwest, or through the [`Transport`] its host gives (`Host::transport`) when there is
//! one. A simulation gives one: requests then never leave the process, and a test decides when
//! and how each is answered, on the paused clock (`time.rs`), the same way every run.
//!
//! Requests are still built with reqwest (`Http::get`, `post`, …), so every header, body and
//! query is written the one way; only sending them changes. An answer is a reqwest `Response`
//! either way, made from an `http::Response` when a transport answers, so reading its status,
//! headers and body does not change.

use reqwest::ResponseBuilderExt as _;
use std::fmt;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;

/// An answer on its way.
pub type Answer = Pin<Box<dyn Future<Output = Result<reqwest::Response, NetError>> + Send>>;

/// What sends the core's requests in place of the network: a simulated Lichess, say.
pub trait Transport: Send + Sync + 'static {
    /// Answer `request`. A transport that cannot (no such server, the connection failed) says
    /// why with a [`NetError`].
    fn execute(&self, request: reqwest::Request) -> Answer;
}

/// Why a request got no answer.
#[derive(Debug)]
pub enum NetError {
    /// reqwest's own, from the network.
    Http(reqwest::Error),
    /// A transport's: no connection, or none in time.
    Transport { timeout: bool, message: String },
}

impl NetError {
    /// The request ran out of time.
    pub fn is_timeout(&self) -> bool {
        match self {
            NetError::Http(cause) => cause.is_timeout(),
            NetError::Transport { timeout, .. } => *timeout,
        }
    }

    /// The request failed before any answer came: no connection, or it was lost before the
    /// headers (reqwest's `is_request`).
    pub(crate) fn is_request(&self) -> bool {
        match self {
            NetError::Http(cause) => cause.is_request(),
            NetError::Transport { timeout, .. } => !timeout,
        }
    }

    /// No connection was made. Only the tests ask it; the core retries on `is_request`.
    #[cfg(test)]
    fn is_connect(&self) -> bool {
        match self {
            NetError::Http(cause) => cause.is_connect(),
            NetError::Transport { timeout, .. } => !timeout,
        }
    }

    /// The same failure without its URL, for a message a person reads.
    pub fn without_url(self) -> NetError {
        match self {
            NetError::Http(cause) => NetError::Http(cause.without_url()),
            other => other,
        }
    }

    /// The same failure without the URL's query, which can hold a login; a transport's names
    /// none.
    pub fn without_query(mut self) -> NetError {
        if let NetError::Http(cause) = &mut self
            && let Some(url) = cause.url_mut()
        {
            url.set_query(None);
        }
        self
    }
}

impl fmt::Display for NetError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            NetError::Http(cause) => cause.fmt(f),
            NetError::Transport { message, .. } => f.write_str(message),
        }
    }
}

impl std::error::Error for NetError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            NetError::Http(cause) => Some(cause),
            NetError::Transport { .. } => None,
        }
    }
}

impl From<reqwest::Error> for NetError {
    fn from(cause: reqwest::Error) -> NetError {
        NetError::Http(cause)
    }
}

/// A client of the core's: reqwest's, sending through the host's transport when it has one.
#[derive(Clone)]
pub struct Http {
    client: reqwest::Client,
    transport: Option<Arc<dyn Transport>>,
    /// The deadline the client was built with, which a transport's answer is held to too.
    timeout: Option<Duration>,
    /// How long a body may go without a chunk (reqwest's `read_timeout`), held to a
    /// transport's body too.
    silence: Option<Duration>,
}

impl fmt::Debug for Http {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Http")
            .field("transport", &self.transport.is_some())
            .field("timeout", &self.timeout)
            .field("silence", &self.silence)
            .finish()
    }
}

impl From<reqwest::Client> for Http {
    fn from(client: reqwest::Client) -> Http {
        Http::direct(client)
    }
}

impl Http {
    /// A client that sends through `transport` when there is one, else over the network with
    /// `builder`'s settings. Give it its deadlines here (`timeout` for a whole request,
    /// `silence` between a body's chunks), not on `builder`, so a transport's answers are held
    /// to them too.
    pub fn build(
        mut builder: reqwest::ClientBuilder,
        timeout: Option<Duration>,
        silence: Option<Duration>,
        transport: Option<Arc<dyn Transport>>,
    ) -> reqwest::Result<Http> {
        if let Some(timeout) = timeout {
            builder = builder.timeout(timeout);
        }
        if let Some(silence) = silence {
            builder = builder.read_timeout(silence);
        }
        Ok(Http {
            client: builder.build()?,
            transport,
            timeout,
            silence,
        })
    }

    /// Over the network, with `client`: for tests and code that has no host.
    pub fn direct(client: reqwest::Client) -> Http {
        Http {
            client,
            transport: None,
            timeout: None,
            silence: None,
        }
    }

    /// Whether requests stay in the process.
    pub fn simulated(&self) -> bool {
        self.transport.is_some()
    }

    pub fn request(&self, method: reqwest::Method, url: impl reqwest::IntoUrl) -> Builder {
        Builder {
            http: self.clone(),
            inner: self.client.request(method, url),
        }
    }

    pub fn get(&self, url: impl reqwest::IntoUrl) -> Builder {
        self.request(reqwest::Method::GET, url)
    }

    pub fn post(&self, url: impl reqwest::IntoUrl) -> Builder {
        self.request(reqwest::Method::POST, url)
    }

    pub fn head(&self, url: impl reqwest::IntoUrl) -> Builder {
        self.request(reqwest::Method::HEAD, url)
    }

    pub fn delete(&self, url: impl reqwest::IntoUrl) -> Builder {
        self.request(reqwest::Method::DELETE, url)
    }

    /// Send `request`, with the client's deadline, or the request's own.
    pub fn execute(&self, request: reqwest::Request) -> Answer {
        match &self.transport {
            None => {
                let sent = self.client.execute(request);
                Box::pin(async move { sent.await.map_err(NetError::Http) })
            }
            Some(transport) => {
                let deadline = request.timeout().copied().or(self.timeout);
                let silence = self.silence;
                let answer = transport.execute(request);
                Box::pin(async move {
                    let answer = match deadline {
                        None => answer.await,
                        Some(deadline) => tokio::time::timeout(deadline, answer)
                            .await
                            .unwrap_or_else(|_| Err(timed_out())),
                    }?;
                    match silence {
                        None => Ok(answer),
                        Some(silence) => quiet_ends(answer, silence),
                    }
                })
            }
        }
    }
}

fn timed_out() -> NetError {
    NetError::Transport {
        timeout: true,
        message: "operation timed out".into(),
    }
}

/// `response` with its body cut short once it sends nothing for `silence`, as reqwest's
/// `read_timeout` cuts a socket's.
fn quiet_ends(
    response: reqwest::Response,
    silence: Duration,
) -> Result<reqwest::Response, NetError> {
    use futures_util::StreamExt as _;
    let url = response.url().clone();
    let status = response.status();
    let headers = response.headers().clone();
    let body = response.bytes_stream();
    let chunks = futures_util::stream::unfold(Some(body), move |body| async move {
        let mut body = body?;
        match tokio::time::timeout(silence, body.next()).await {
            Err(_) => Some((
                Err(std::io::Error::new(
                    std::io::ErrorKind::TimedOut,
                    "the server sent nothing",
                )),
                None,
            )),
            Ok(None) => None,
            Ok(Some(Err(cause))) => Some((Err(std::io::Error::other(cause)), None)),
            Ok(Some(Ok(chunk))) => Some((Ok(chunk), Some(body))),
        }
    });
    let mut rebuilt = http::Response::builder().status(status).url(url);
    if let Some(kept) = rebuilt.headers_mut() {
        *kept = headers;
    }
    built(rebuilt, chunks)
}

/// A request being written: reqwest's builder, sent through its [`Http`].
#[must_use]
pub struct Builder {
    http: Http,
    inner: reqwest::RequestBuilder,
}

impl Builder {
    fn with(self, change: impl FnOnce(reqwest::RequestBuilder) -> reqwest::RequestBuilder) -> Self {
        Builder {
            http: self.http,
            inner: change(self.inner),
        }
    }

    pub fn header<K, V>(self, key: K, value: V) -> Self
    where
        reqwest::header::HeaderName: TryFrom<K>,
        <reqwest::header::HeaderName as TryFrom<K>>::Error: Into<http::Error>,
        reqwest::header::HeaderValue: TryFrom<V>,
        <reqwest::header::HeaderValue as TryFrom<V>>::Error: Into<http::Error>,
    {
        self.with(|inner| inner.header(key, value))
    }

    pub fn headers(self, headers: reqwest::header::HeaderMap) -> Self {
        self.with(|inner| inner.headers(headers))
    }

    pub fn bearer_auth<T: fmt::Display>(self, token: T) -> Self {
        self.with(|inner| inner.bearer_auth(token))
    }

    pub fn body<T: Into<reqwest::Body>>(self, body: T) -> Self {
        self.with(|inner| inner.body(body))
    }

    pub fn form<T: serde::Serialize + ?Sized>(self, form: &T) -> Self {
        self.with(|inner| inner.form(form))
    }

    pub fn json<T: serde::Serialize + ?Sized>(self, json: &T) -> Self {
        self.with(|inner| inner.json(json))
    }

    pub fn timeout(self, timeout: Duration) -> Self {
        self.with(|inner| inner.timeout(timeout))
    }

    pub fn build(self) -> reqwest::Result<reqwest::Request> {
        self.inner.build()
    }

    pub async fn send(self) -> Result<reqwest::Response, NetError> {
        let request = self.inner.build()?;
        self.http.execute(request).await
    }
}

/// An answer a transport makes: `status`, `headers` and a body that arrives as `chunks` send it,
/// ending when they end (an `Err` cuts it short, as a dropped connection does). A status or header
/// HTTP has no place for is the transport's error.
pub fn answer(
    url: reqwest::Url,
    status: u16,
    headers: &[(&str, &str)],
    chunks: impl futures_util::Stream<Item = Result<bytes::Bytes, std::io::Error>> + Send + 'static,
) -> Result<reqwest::Response, NetError> {
    let mut response = http::Response::builder().status(status).url(url);
    for (name, value) in headers {
        response = response.header(*name, *value);
    }
    built(response, chunks)
}

fn built(
    response: http::response::Builder,
    chunks: impl futures_util::Stream<Item = Result<bytes::Bytes, std::io::Error>> + Send + 'static,
) -> Result<reqwest::Response, NetError> {
    let response = response
        .body(reqwest::Body::wrap_stream(chunks))
        .map_err(|cause| NetError::Transport {
            timeout: false,
            message: format!("a malformed answer: {cause}"),
        })?;
    Ok(reqwest::Response::from(response))
}

/// Reads `response`'s whole body, up to `limit` bytes: `None` once it sends more, without
/// reading the rest. Every body the core reads whole is read this way (`Lichess`'s client has its
/// own, and streams read line by line), so a server cannot make it hold more than it asked for.
pub async fn read_bounded(
    response: &mut reqwest::Response,
    limit: usize,
) -> Result<Option<Vec<u8>>, NetError> {
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await? {
        if body.len() + chunk.len() > limit {
            return Ok(None);
        }
        body.extend_from_slice(&chunk);
    }
    Ok(Some(body))
}

/// How long an answer's `Retry-After` asks to be waited, in seconds; `None` when it has none or
/// it is not a number of seconds. Each caller decides what to do with it: how long it waits at
/// most, and how long when there is no number. Every `Retry-After` the core reads is read here.
///
/// The number may have spaces around it and a fraction ("1.5"): the core's three readers of
/// the header (downloads, Lichess, Chess.com) read it three ways, and Lichess's, the one the
/// most requests go through, read a fraction. A negative, endless or not-a-number value is
/// none; one too large for a `Duration` is the longest there is, for the caller's cap. The date
/// form (RFC 9110 allows `Retry-After: <HTTP-date>`) is not read: none of the services the core
/// calls sends it.
pub fn retry_after(headers: &reqwest::header::HeaderMap) -> Option<Duration> {
    let seconds: f64 = headers
        .get(reqwest::header::RETRY_AFTER)?
        .to_str()
        .ok()?
        .trim()
        .parse()
        .ok()?;
    (seconds.is_finite() && seconds >= 0.0)
        .then(|| Duration::try_from_secs_f64(seconds).unwrap_or(Duration::MAX))
}

#[cfg(test)]
mod tests {
    use super::*;
    use futures_util::StreamExt as _;

    /// Every request of the core goes through an `Http` that has its host's transport: no source
    /// outside this file holds a reqwest client of its own or builds an `Http` without one. A
    /// client that did would reach the real network from a simulated core.
    #[test]
    fn the_core_sends_only_through_its_hosts_transport() {
        let found = crate::source_scan::lines_matching(&["net.rs"], |line| {
            line.replace("reqwest::ClientBuilder", "")
                .contains("reqwest::Client")
                || line.contains("Http::direct(")
                || line.contains("Http::from(")
        });
        assert!(found.is_empty(), "a client of its own: {found:#?}");
    }

    /// No source of the core reads a body whole without a limit (`text()`, `bytes()`, `json()`
    /// on a response): a server, or anything posing as one, could send it gigabytes. Use
    /// `read_bounded`.
    #[test]
    fn the_core_reads_a_body_only_within_a_limit() {
        let found = crate::source_scan::lines_matching(&["net.rs"], |line| {
            [
                ".text().await",
                ".bytes().await",
                ".json().await",
                ".json::<",
            ]
            .iter()
            .any(|read| line.contains(read))
        });
        assert!(found.is_empty(), "a body read without a limit: {found:#?}");
    }

    /// No source of the core reads `Retry-After` itself: three did, three ways (an integer with
    /// spaces trimmed, one without, a fraction), so one server's answer waited three lengths.
    /// Use `retry_after`.
    #[test]
    fn the_core_reads_retry_after_only_through_retry_after() {
        let found = crate::source_scan::lines_matching(&["net.rs"], |line| {
            let header = line
                .match_indices("RETRY_AFTER")
                .any(|(at, _)| !line[..at].ends_with('_'));
            header || line.to_ascii_lowercase().contains("\"retry-after\"")
        });
        assert!(found.is_empty(), "Retry-After read by hand: {found:#?}");
    }

    /// `Retry-After` in seconds, spaces and a fraction allowed; anything else is none.
    #[test]
    fn retry_after_reads_seconds() {
        let read = |value: &str| {
            let mut headers = reqwest::header::HeaderMap::new();
            headers.insert(reqwest::header::RETRY_AFTER, value.parse().unwrap());
            retry_after(&headers)
        };
        assert_eq!(retry_after(&reqwest::header::HeaderMap::new()), None);
        assert_eq!(read("0"), Some(Duration::ZERO));
        assert_eq!(read("20"), Some(Duration::from_secs(20)));
        assert_eq!(read(" 7 "), Some(Duration::from_secs(7)));
        assert_eq!(read("1.5"), Some(Duration::from_millis(1500)));
        assert_eq!(read("1e300"), Some(Duration::MAX));
        for none in [
            "soon",
            "-1",
            "inf",
            "NaN",
            "",
            "Wed, 21 Oct 2026 07:28:00 GMT",
        ] {
            assert_eq!(read(none), None, "{none:?}");
        }
    }

    /// A body is read whole up to its limit, and refused past it.
    #[tokio::test]
    async fn a_body_is_read_up_to_its_limit() {
        let answered = |text: &'static str| {
            let chunks = futures_util::stream::iter(
                text.as_bytes()
                    .chunks(3)
                    .map(|chunk| Ok(bytes::Bytes::copy_from_slice(chunk)))
                    .collect::<Vec<_>>(),
            );
            let url = reqwest::Url::parse("http://127.0.0.1/body").expect("a url");
            answer(url, 200, &[], chunks).expect("an answer")
        };
        let mut response = answered("twelve bytes");
        assert_eq!(
            read_bounded(&mut response, 12).await.expect("read"),
            Some(b"twelve bytes".to_vec())
        );
        let mut response = answered("thirteen byte");
        assert_eq!(read_bounded(&mut response, 12).await.expect("read"), None);
    }

    struct Echo;

    impl Transport for Echo {
        fn execute(&self, request: reqwest::Request) -> Answer {
            let text = format!("{} {}", request.method(), request.url().path());
            let url = request.url().clone();
            Box::pin(async move {
                answer(
                    url,
                    200,
                    &[("content-type", "text/plain")],
                    futures_util::stream::iter([Ok(bytes::Bytes::from(text))]),
                )
            })
        }
    }

    struct Silent;

    impl Transport for Silent {
        fn execute(&self, _: reqwest::Request) -> Answer {
            Box::pin(std::future::pending())
        }
    }

    fn through(transport: impl Transport, timeout: Option<Duration>) -> Http {
        Http::build(
            kchess_host::http::client(),
            timeout,
            None,
            Some(Arc::new(transport)),
        )
        .unwrap()
    }

    /// A request sent through a transport is answered by it, as a reqwest response whose
    /// status, headers, URL and body read as the network's would.
    #[tokio::test]
    async fn a_transport_answers_in_place_of_the_network() {
        let http = through(Echo, None);
        let response = http
            .get("http://lichess.test/api/account")
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), 200);
        assert_eq!(response.url().path(), "/api/account");
        assert_eq!(response.headers()["content-type"], "text/plain");
        assert_eq!(response.text().await.unwrap(), "GET /api/account");
    }

    /// A transport's answer is held to the client's deadline and to a request's own, on the
    /// paused clock: an hour's silence fails at once, as a timeout.
    #[tokio::test(start_paused = true)]
    async fn a_silent_transport_times_out_on_the_paused_clock() {
        let http = through(Silent, Some(Duration::from_secs(30)));
        let cause = http.get("http://lichess.test/").send().await.unwrap_err();
        assert!(cause.is_timeout() && !cause.is_connect(), "{cause}");
        let own = through(Silent, None)
            .get("http://lichess.test/")
            .timeout(Duration::from_secs(5))
            .send()
            .await
            .unwrap_err();
        assert!(own.is_timeout(), "{own}");
    }

    /// A body cut short reads as reqwest's own error for it, as a dropped connection does: a
    /// decode error (the body passes through the gzip decoder) whose cause is the body's.
    #[tokio::test]
    async fn a_body_cut_short_is_reqwests_body_error() {
        let url = reqwest::Url::parse("http://lichess.test/").unwrap();
        let chunks = futures_util::stream::iter([
            Ok(bytes::Bytes::from_static(b"{\"a\":")),
            Err(std::io::Error::from(std::io::ErrorKind::ConnectionReset)),
        ]);
        let mut body = answer(url, 200, &[], chunks).unwrap().bytes_stream();
        assert!(body.next().await.unwrap().is_ok());
        let cause = body.next().await.unwrap().unwrap_err();
        let source = std::error::Error::source(&cause)
            .and_then(|source| source.downcast_ref::<reqwest::Error>());
        assert!(
            cause.is_decode() && source.is_some_and(reqwest::Error::is_body),
            "{cause:?}"
        );
    }
}

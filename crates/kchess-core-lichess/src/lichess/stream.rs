//! Bounded NDJSON line decoding: lines split across
//! chunks are reassembled, heartbeats (blank lines) are skipped, a line longer than the limit is
//! an error, a stream that stalls past its idle deadline is an error, and cancellation stops the
//! reader and drops the body.
// Stream bodies are outside input: read them without indexing that can panic.
#![cfg_attr(not(test), deny(clippy::indexing_slicing))]

use std::fmt::Display;
use std::time::Duration;

use futures_util::{Stream, StreamExt};
use tokio_util::sync::CancellationToken;

use kchess_contracts::error::CoreError;

/// The default limit for one line, in bytes.
pub(crate) const MAX_LINE_BYTES: usize = 2_000_000;
/// The default idle deadline between chunks.
pub const IDLE: Duration = Duration::from_secs(45);
pub const EVENTS_KEEP_ALIVE: Duration = Duration::from_secs(7);
pub const SEEK_KEEP_ALIVE: Duration = Duration::from_secs(10);

pub fn stalled_after(keep_alive_every: Duration) -> Duration {
    keep_alive_every * 3 + Duration::from_secs(1)
}

pub use kchess_core_base::retry::Backoff;

#[derive(Clone, Debug)]
pub(crate) struct LineOptions {
    /// Longest line accepted, measured in bytes from its first byte.
    pub max_line_bytes: usize,
    /// How long the stream may stay silent before it counts as stalled.
    pub idle: Duration,
    /// Pass keep-alive blank lines on as empty lines, for a reader that counts them as signs
    /// that the connection is alive.
    pub heartbeats: bool,
}

impl Default for LineOptions {
    fn default() -> LineOptions {
        LineOptions {
            max_line_bytes: MAX_LINE_BYTES,
            idle: IDLE,
            heartbeats: false,
        }
    }
}

const OVERSIZED: kchess_contracts::said::Said =
    kchess_contracts::said::LICHESS_SENT_AN_OVERSIZED_STREAM_RECORD;
/// What a stall says once it is a failure (`Followed::ended`).
const STALLED: kchess_contracts::said::Said =
    kchess_contracts::said::LICHESS_STREAM_STALLED_RECONNECTING;

/// How a stream that did not fail stopped: its body ended, or it was silent past its idle
/// deadline. A feed with no keep-alive (TV, a watched game) is silent while a player thinks, and
/// its reader asks again on a stall; every other reader takes a stall as a failure
/// (`LichessClient`'s `lines`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Followed {
    Ended,
    Stalled,
}

impl Followed {
    /// The stream's end as a reader that does not ask again takes it: a stall is a failure.
    pub(crate) fn ended(self) -> kchess_contracts::error::Result<()> {
        match self {
            Followed::Ended => Ok(()),
            Followed::Stalled => {
                Err(CoreError::new(STALLED).with_kind(kchess_contracts::error::ErrorKind::TimedOut))
            }
        }
    }
}

/// The error of a connection that broke while Lichess was sending.
fn dropped() -> CoreError {
    CoreError::new(kchess_contracts::said::THE_CONNECTION_TO_LICHESS_DROPPED)
        .with_kind(kchess_contracts::error::ErrorKind::Offline)
}

/// Read `body` to its end, calling `on_line` for every non-empty trimmed line as it arrives, and
/// with an empty line for each blank one when `options.heartbeats` says so. A body silent past
/// `options.idle` stops the read as `Followed::Stalled`.
///
/// `on_line` may fail: the read stops at that line, so a malformed record surfaces when it
/// arrives rather than at the end of the stream.
/// `cancel` (when given) stops the read with an abort error; the body is dropped on every exit,
/// so a cancelled or failed read releases the connection.
pub(crate) async fn read_lines<S, B, E, F, Err>(
    body: S,
    cancel: Option<&CancellationToken>,
    options: &LineOptions,
    mut on_line: F,
) -> std::result::Result<Followed, Err>
where
    S: Stream<Item = std::result::Result<B, E>> + Unpin,
    B: AsRef<[u8]>,
    E: Display,
    F: FnMut(&str) -> std::result::Result<(), Err>,
    Err: From<CoreError>,
{
    let mut body = body;
    let mut tail: Vec<u8> = Vec::new();
    let max = options.max_line_bytes;
    loop {
        if cancel.is_some_and(CancellationToken::is_cancelled) {
            return Err(super::aborted().into());
        }
        let next = match cancel {
            Some(token) => tokio::select! {
                biased;
                _ = token.cancelled() => {
                    return Err(super::aborted().into());
                }
                answer = tokio::time::timeout(options.idle, body.next()) => answer,
            },
            None => tokio::time::timeout(options.idle, body.next()).await,
        };
        let chunk = match next {
            Err(_) => return Ok(Followed::Stalled),
            Ok(None) => break,
            Ok(Some(Err(_))) => return Err(dropped().into()),
            Ok(Some(Ok(chunk))) => chunk,
        };
        tail.extend_from_slice(chunk.as_ref());
        let mut start = 0;
        while let Some(rest) = tail.get(start..)
            && let Some(offset) = rest.iter().position(|byte| *byte == b'\n')
        {
            if offset > max {
                return Err(CoreError::new(OVERSIZED).into());
            }
            emit(
                rest.get(..offset).unwrap_or_default(),
                options.heartbeats,
                &mut on_line,
            )?;
            start += offset + 1;
        }
        if start > 0 {
            tail.drain(..start);
        }
        if tail.len() > max {
            return Err(CoreError::new(OVERSIZED).into());
        }
    }
    if !tail.is_empty() {
        emit(&tail, options.heartbeats, &mut on_line)?;
    }
    Ok(Followed::Ended)
}

async fn next_within<S, B, E>(
    body: &mut S,
    idle: Option<Duration>,
) -> std::result::Result<Option<std::result::Result<B, E>>, CoreError>
where
    S: Stream<Item = std::result::Result<B, E>> + Unpin,
{
    match idle {
        Some(idle) => tokio::time::timeout(idle, body.next())
            .await
            .map_err(|_| super::policy::timed_out()),
        None => Ok(body.next().await),
    }
}

pub(crate) async fn read_chunks<S, B, E, F, Err>(
    body: S,
    cancel: &CancellationToken,
    idle: Option<Duration>,
    mut on_chunk: F,
) -> std::result::Result<(), Err>
where
    S: Stream<Item = std::result::Result<B, E>> + Unpin,
    B: AsRef<[u8]>,
    E: Display,
    F: FnMut(&str) -> std::result::Result<(), Err>,
    Err: From<CoreError>,
{
    let mut body = body;
    let mut pending: Vec<u8> = Vec::new();
    loop {
        let next = tokio::select! {
            biased;
            _ = cancel.cancelled() => return Err(super::aborted().into()),
            answer = next_within(&mut body, idle) => answer,
        };
        let Some(item) = next.map_err(Err::from)? else {
            break;
        };
        let chunk = item.map_err(|_| dropped())?;
        pending.extend_from_slice(chunk.as_ref());
        let complete = match std::str::from_utf8(&pending) {
            Ok(_) => pending.len(),
            Err(cause) if cause.error_len().is_none() => cause.valid_up_to(),
            Err(_) => pending.len(),
        };
        if complete > 0 {
            let text =
                String::from_utf8_lossy(pending.get(..complete).unwrap_or_default()).into_owned();
            pending.drain(..complete);
            on_chunk(&text)?;
        }
    }
    if !pending.is_empty() {
        let text = String::from_utf8_lossy(&pending).into_owned();
        on_chunk(&text)?;
    }
    Ok(())
}

/// One line: decoded as UTF-8 (invalid bytes become U+FFFD, as `TextDecoder` does), trimmed,
/// and passed on when it is not empty, or with `heartbeats`.
fn emit<F, Err>(line: &[u8], heartbeats: bool, on_line: &mut F) -> std::result::Result<(), Err>
where
    F: FnMut(&str) -> std::result::Result<(), Err>,
{
    let text = String::from_utf8_lossy(line);
    let trimmed = text.trim();
    if trimmed.is_empty() && !heartbeats {
        return Ok(());
    }
    on_line(trimmed)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stream_of(
        chunks: Vec<&'static [u8]>,
    ) -> impl Stream<Item = std::result::Result<Vec<u8>, String>> + Unpin {
        futures_util::stream::iter(
            chunks
                .into_iter()
                .map(|chunk| Ok(chunk.to_vec()))
                .collect::<Vec<_>>(),
        )
    }

    #[tokio::test]
    async fn reassembles_lines_split_across_chunks() {
        let mut seen = Vec::new();
        read_lines(
            stream_of(vec![b"{\"a\"", b":1}\n{\"b\":2}\npart", b"ial\n"]),
            None,
            &LineOptions::default(),
            |line| {
                seen.push(line.to_string());
                Ok::<(), CoreError>(())
            },
        )
        .await
        .unwrap();
        assert_eq!(seen, vec![r#"{"a":1}"#, r#"{"b":2}"#, "partial"]);
    }

    #[tokio::test]
    async fn rejects_an_oversized_line_measured_from_its_start() {
        let body = stream_of(vec![b"xxxxxxxxxxxxxxxxxxxx\n"]);
        let options = LineOptions {
            max_line_bytes: 10,
            ..LineOptions::default()
        };
        let error: CoreError = read_lines(body, None, &options, |_| Ok::<(), CoreError>(()))
            .await
            .unwrap_err();
        assert!(error.message.contains("oversized"));
    }
}

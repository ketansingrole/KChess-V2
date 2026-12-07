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

/// How long a stream waits before it reconnects: doubling from `first` with each failure in a
/// row, up to `most`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Backoff {
    pub first: Duration,
    pub most: Duration,
}

impl Default for Backoff {
    fn default() -> Backoff {
        Backoff {
            first: Duration::from_millis(500),
            most: Duration::from_secs(15),
        }
    }
}

impl Backoff {
    /// The wait after `failures` failures in a row.
    pub fn after(&self, failures: u32) -> Duration {
        let doubled = 2u32.checked_pow(failures).unwrap_or(u32::MAX);
        self.first.saturating_mul(doubled).min(self.most)
    }
}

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

const OVERSIZED: &str = "Lichess sent an oversized stream record.";
/// What a stall says once it is a failure (`Followed::ended`).
const STALLED: &str = "Lichess stream stalled. Reconnecting…";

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
            Followed::Stalled => Err(CoreError::new(STALLED)),
        }
    }
}

/// The error of a connection that broke while Lichess was sending.
fn dropped() -> CoreError {
    CoreError::new("The connection to Lichess dropped.")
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

/// Read `body` as it arrives in chunks, handing each decoded piece to `on_chunk`.
/// A multi-byte character split across chunks is held back until its rest arrives. There is no
/// idle deadline or line limit here: the caller bounds what it keeps, and a slow sender pausing
/// mid-body is tolerated. Cancellation returns an abort error and
/// drops the body.
pub(crate) async fn read_chunks<S, B, E, F, Err>(
    body: S,
    cancel: &CancellationToken,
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
            answer = body.next() => answer,
        };
        let Some(item) = next else { break };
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

    #[test]
    fn reconnecting_waits_double_up_to_the_most() {
        let backoff = Backoff::default();
        let waits: Vec<u64> = (0..7)
            .map(|failures| backoff.after(failures).as_millis() as u64)
            .collect();
        assert_eq!(waits, [500, 1_000, 2_000, 4_000, 8_000, 15_000, 15_000]);
        assert_eq!(backoff.after(u32::MAX), Duration::from_secs(15));
    }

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

    /// A silent stream stops as a stall, which a reader can tell from its end without reading a
    /// message; one that does not ask again fails with "Reconnecting…".
    #[tokio::test]
    async fn an_idle_stream_is_a_stall() {
        let body = futures_util::stream::pending::<std::result::Result<Vec<u8>, String>>();
        let options = LineOptions {
            idle: Duration::from_millis(20),
            ..LineOptions::default()
        };
        let followed = read_lines(Box::pin(body), None, &options, |_| Ok::<(), CoreError>(()))
            .await
            .unwrap();
        assert_eq!(followed, Followed::Stalled);
        assert_eq!(followed.ended().unwrap_err().message, STALLED);
        let ended = read_lines(stream_of(vec![b"a\n"]), None, &options, |_| {
            Ok::<(), CoreError>(())
        })
        .await
        .unwrap();
        assert_eq!(ended, Followed::Ended);
        assert_eq!(ended.ended(), Ok(()));
    }

    /// A malformed record fails the read when it arrives: the second chunk never comes, yet the
    /// first line's error still ends the read.
    #[tokio::test]
    async fn a_failed_line_ends_the_read_before_the_stream_does() {
        let first: std::result::Result<Vec<u8>, String> = Ok(b"bad\n".to_vec());
        let body = futures_util::stream::iter(vec![first]).chain(futures_util::stream::pending());
        let outcome = tokio::time::timeout(
            Duration::from_secs(5),
            read_lines(Box::pin(body), None, &LineOptions::default(), |line| {
                Err::<(), CoreError>(CoreError::new(format!("unreadable: {line}")))
            }),
        )
        .await
        .expect("the failed line must end the read without waiting for the stream");
        assert_eq!(outcome.unwrap_err().message, "unreadable: bad");
    }

    #[tokio::test]
    async fn cancellation_ends_a_waiting_read_with_an_abort() {
        let token = CancellationToken::new();
        let body = futures_util::stream::pending::<std::result::Result<Vec<u8>, String>>();
        let options = LineOptions::default();
        let mut read = Box::pin(read_lines(Box::pin(body), Some(&token), &options, |_| {
            Ok::<(), CoreError>(())
        }));
        // Polled once, the read waits on a body that never sends; then it is cancelled.
        tokio::select! {
            biased;
            _ = &mut read => panic!("the read ended without a body"),
            () = std::future::ready(()) => {}
        }
        token.cancel();
        let error: CoreError = read.await.unwrap_err();
        assert!(error.aborted);
    }
    #[tokio::test]
    async fn chunk_reads_tolerate_slow_chunks_and_preserve_split_utf8() {
        let token = CancellationToken::new();
        let mut text = String::new();
        read_chunks(
            stream_of(vec![b"a\xf0\x9f", b"\x98\x80\xc3", b"\xa9"]),
            &token,
            |chunk| {
                text.push_str(chunk);
                Ok::<(), CoreError>(())
            },
        )
        .await
        .unwrap();
        assert_eq!(text, "a😀é");
        // A sender pausing mid-body is tolerated: a chunk arriving
        // after a silence longer than any idle bound still joins the download.
        let slow = futures_util::stream::unfold(0u32, |step| async move {
            match step {
                0 => Some((Ok::<Vec<u8>, String>(b"slow ".to_vec()), 1)),
                1 => {
                    tokio::time::sleep(Duration::from_millis(50)).await;
                    Some((Ok(b"download".to_vec()), 2))
                }
                _ => None,
            }
        });
        let mut text = String::new();
        read_chunks(Box::pin(slow), &token, |chunk| {
            text.push_str(chunk);
            Ok::<(), CoreError>(())
        })
        .await
        .unwrap();
        assert_eq!(text, "slow download");
        token.cancel();
        let pending = futures_util::stream::pending::<std::result::Result<Vec<u8>, String>>();
        let error: CoreError = read_chunks(Box::pin(pending), &token, |_| Ok::<(), CoreError>(()))
            .await
            .unwrap_err();
        assert!(error.aborted);
    }
}

//! The frames clients and the service exchange (`docs/shared-core.md`, "Frames"): a 4-byte
//! big-endian length, then that many bytes of UTF-8 JSON. A client sends `hello` first; the
//! service answers `welcome` or `refuse`. After that, calls, results, cancellations, events and
//! focus reports flow until either side closes.

use kchess_contracts::{CoreError, ErrorKind};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

/// No frame is larger: library documents are bounded far below it.
#[doc(hidden)]
pub const MAX_FRAME: usize = 16 * 1024 * 1024;

pub use kchess_contracts::Capability;

/// An app connected to a core, as `refuse` describes it.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, schemars::JsonSchema)]
pub struct ClientSummary {
    pub kind: String,
    pub release: String,
}

/// Why a client was not let in.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum RefuseReason {
    /// Another KChess release runs this profile's core.
    Version,
    /// The token or the user did not match.
    Unauthorized,
}

/// One frame. Its JSON schema is part of the protocol fingerprint (`frames`), so a change to any
/// frame's shape keeps two builds apart without a version raised by hand.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum Frame {
    /// The client's first frame.
    #[serde(rename_all = "camelCase")]
    Hello {
        token: String,
        kind: String,
        release: String,
        protocol: String,
        capabilities: Vec<Capability>,
    },
    /// The service let the client in, as `connection`.
    #[serde(rename_all = "camelCase")]
    Welcome {
        connection: u64,
        release: String,
        protocol: String,
    },
    /// The service did not let the client in. `sole`: no other client was connected, so the
    /// service is closing and the client may start its own release's core.
    #[serde(rename_all = "camelCase")]
    Refuse {
        reason: RefuseReason,
        message: String,
        sole: bool,
        clients: Vec<ClientSummary>,
    },
    /// Run a core method (`Core::call_as`).
    Call {
        id: u64,
        method: String,
        args: Vec<Value>,
    },
    /// A call's answer: its value, or the core's failure; never both, never neither.
    Result {
        id: u64,
        #[serde(flatten)]
        answer: Answer,
    },
    /// Stop a call in flight; its result is an error.
    Cancel { id: u64 },
    /// A core event (a `CoreEvent` by its name).
    Event { name: String, payload: Value },
    /// The client's window gained or lost focus.
    Focus { focused: bool },
    /// The client has no window open: what it started stops, and the core serves on.
    Suspend,
}

/// What a `result` frame carries, read by which fields it has: `value`, or `error`.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(untagged)]
pub enum Answer {
    /// The method's answer, `null` included.
    Value { value: Value },
    /// The core's failure as it crosses: its message, its kind (so the client picks its action
    /// without reading the message), whether it was a cancellation (`CoreError::aborted`),
    /// which a page that asked for something since says nothing about, and the cause behind it
    /// (`CoreError::detail`), which the client's log keeps and a person is never shown.
    Failed {
        error: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        kind: Option<ErrorKind>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        aborted: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        detail: Option<String>,
    },
}

impl Answer {
    /// The answer as a caller takes it.
    #[doc(hidden)]
    pub fn into_result(self) -> Result<Value, CoreError> {
        match self {
            Answer::Value { value } => Ok(value),
            Answer::Failed {
                error,
                kind,
                aborted,
                detail,
            } => {
                // What crosses is the error's words; the error behind it stayed in the core's
                // process (`CoreError::source`).
                let mut failure = if aborted {
                    CoreError::aborted(error)
                } else {
                    CoreError::new(error)
                };
                failure.kind = kind;
                failure.detail = detail;
                Err(failure)
            }
        }
    }
}

impl From<Result<Value, CoreError>> for Answer {
    fn from(answer: Result<Value, CoreError>) -> Answer {
        match answer {
            Ok(value) => Answer::Value { value },
            Err(cause) => Answer::from(cause),
        }
    }
}

impl From<CoreError> for Answer {
    fn from(cause: CoreError) -> Answer {
        Answer::Failed {
            error: cause.message,
            kind: cause.kind,
            aborted: cause.aborted,
            detail: cause.detail,
        }
    }
}

/// The KChess release this build belongs to: the workspace version, or `KCHESS_PACKAGE_VERSION`
/// when a test installer is built above every release (`build.rs`).
pub fn release() -> String {
    env!("KCHESS_RELEASE").to_string()
}

/// The protocol fingerprint: the frames' schema, the methods (with their arguments' and answer's types),
/// events and error kinds this build speaks, and the wire schema, the JSON shape of each of those
/// types (`kchess_contracts::wire`). Two builds share a core only when theirs match. Without the
/// types, a build whose answer changed shape (`clearRepertoireMisses`) shared a core with one
/// that read the old shape: the call went through and its answer was unreadable. Without the
/// schema, a type that kept its name but renamed a field did the same.
pub fn protocol() -> String {
    fingerprint(
        &frames(),
        kchess_contracts::core_api::METHODS,
        kchess_contracts::wire::SCHEMA,
    )
}

/// The JSON schema of every frame, as the fingerprint reads it.
fn frames() -> String {
    serde_json::to_string(&schemars::schema_for!(Frame)).unwrap_or_default()
}

fn fingerprint(
    frames: &str,
    methods: &[kchess_contracts::core_api::Method],
    schema: &str,
) -> String {
    let mut hash = Sha256::new();
    let mut add = |part: &str| {
        hash.update(part.as_bytes());
        hash.update([0]);
    };
    add(frames);
    for method in methods {
        add(method.name);
        for param in method.params {
            add(param.name);
            add(if param.optional { "?" } else { "" });
            add(param.ty);
        }
        add(")");
        add(method.answer);
    }
    for name in kchess_contracts::CoreEvent::NAMES {
        add(name);
    }
    for kind in kchess_contracts::ErrorKind::ALL {
        add(kind.as_str());
    }
    // As it reads on every system: a Windows checkout may give the file CRLF line endings.
    for line in schema.lines() {
        add(line);
    }
    kchess_delta::hex(&hash.finalize()[..8])
}

/// Reads one frame; `None` when the other side closed between frames.
pub async fn read_frame<R: AsyncRead + Unpin>(reader: &mut R) -> std::io::Result<Option<Frame>> {
    read_frame_within(reader, MAX_FRAME).await
}

/// The largest `hello`: read before the token is checked, so a client that has not proven itself
/// can make the service allocate no more than this.
pub const MAX_HELLO: usize = 64 * 1024;

/// `read_frame`, refusing a frame over `limit` bytes before reading it.
pub async fn read_frame_within<R: AsyncRead + Unpin>(
    reader: &mut R,
    limit: usize,
) -> std::io::Result<Option<Frame>> {
    let mut length = [0u8; 4];
    match reader.read_exact(&mut length).await {
        Ok(_) => {}
        Err(error) if error.kind() == std::io::ErrorKind::UnexpectedEof => return Ok(None),
        Err(error) => return Err(error),
    }
    let length = u32::from_be_bytes(length) as usize;
    if length > limit {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            format!("a frame of {length} bytes is over the limit"),
        ));
    }
    let mut body = vec![0u8; length];
    reader.read_exact(&mut body).await?;
    serde_json::from_slice(&body)
        .map(Some)
        .map_err(|error| std::io::Error::new(std::io::ErrorKind::InvalidData, error))
}

pub async fn write_frame<W: AsyncWrite + Unpin>(
    writer: &mut W,
    frame: &Frame,
) -> std::io::Result<()> {
    // The length prefix and the body go out in one write.
    let mut bytes = vec![0u8; 4];
    serde_json::to_writer(&mut bytes, frame)
        .map_err(|error| std::io::Error::new(std::io::ErrorKind::InvalidData, error))?;
    let body = bytes.len() - 4;
    if body > MAX_FRAME {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            format!("a frame of {body} bytes is over the limit"),
        ));
    }
    let length = u32::try_from(body)
        .map_err(|error| std::io::Error::new(std::io::ErrorKind::InvalidData, error))?;
    bytes[..4].copy_from_slice(&length.to_be_bytes());
    writer.write_all(&bytes).await?;
    writer.flush().await
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[tokio::test]
    async fn frames_round_trip_and_oversized_ones_are_refused() {
        let (mut client, mut service) = tokio::io::duplex(1024);
        let call = Frame::Call {
            id: 7,
            method: "library".into(),
            args: vec![json!(1)],
        };
        write_frame(&mut client, &call).await.expect("written");
        assert_eq!(read_frame(&mut service).await.expect("read"), Some(call));

        let mut oversized = (MAX_FRAME as u32 + 1).to_be_bytes().to_vec();
        oversized.extend_from_slice(b"{}");
        tokio::io::AsyncWriteExt::write_all(&mut client, &oversized)
            .await
            .expect("written");
        assert!(read_frame(&mut service).await.is_err());
    }

    #[tokio::test]
    async fn a_closed_connection_reads_as_none() {
        let (client, mut service) = tokio::io::duplex(64);
        drop(client);
        assert_eq!(read_frame(&mut service).await.expect("read"), None);
    }

    #[test]
    fn frames_are_tagged_json() {
        let hello = Frame::Hello {
            token: "t".into(),
            kind: "gpui".into(),
            release: "2026.10.12".into(),
            protocol: protocol(),
            capabilities: vec![Capability::Browser, Capability::Focus],
        };
        let text = serde_json::to_value(&hello).expect("json");
        assert_eq!(text["type"], json!("hello"));
        assert_eq!(text["capabilities"], json!(["browser", "focus"]));
        let result = Frame::Result {
            id: 1,
            answer: CoreError::new("No.").into(),
        };
        assert_eq!(
            serde_json::to_value(&result).expect("json"),
            json!({ "type": "result", "id": 1, "error": "No." })
        );
        let answered = Frame::Result {
            id: 2,
            answer: Ok(json!({ "games": 3 })).into(),
        };
        let text = serde_json::to_value(&answered).expect("json");
        assert_eq!(
            text,
            json!({ "type": "result", "id": 2, "value": { "games": 3 } })
        );
        assert_eq!(
            serde_json::from_value::<Frame>(text).expect("frame"),
            answered
        );
    }

    /// An answer of `null` is a value, not a missing one: it reads back as `null`.
    #[test]
    fn a_null_answer_reads_back_as_null() {
        let text = json!({ "type": "result", "id": 5, "value": null });
        let Frame::Result { answer, .. } = serde_json::from_value(text).expect("frame") else {
            panic!("a result");
        };
        assert_eq!(answer.into_result(), Ok(Value::Null));
    }

    /// The error behind a failure stays in the core's process: the frame carries its words
    /// (`detail`), and the error read back from it, with no source, equals the one sent.
    #[test]
    fn a_failure_crosses_with_its_cause_written_out() {
        use std::error::Error;
        let sent = CoreError::caused_by(
            "KChess could not read or save its data.",
            std::io::Error::other("disk I/O error"),
        )
        .with_kind(ErrorKind::Unavailable);
        assert!(sent.source().is_some());
        let frame = Frame::Result {
            id: 9,
            answer: sent.clone().into(),
        };
        let text = serde_json::to_string(&frame).expect("frame");
        assert_eq!(
            serde_json::from_str::<Value>(&text).expect("json"),
            json!({
                "type": "result",
                "id": 9,
                "error": "KChess could not read or save its data.",
                "kind": "unavailable",
                "detail": "disk I/O error",
            })
        );
        let Frame::Result { answer, .. } = serde_json::from_str(&text).expect("frame") else {
            panic!("a result");
        };
        let received = answer.into_result().expect_err("a failure");
        assert!(received.source().is_none());
        assert_eq!(received, sent);
        assert_eq!(received.detail.as_deref(), Some("disk I/O error"));

        let cancelled = CoreError::aborted("Stopped.");
        let back = Answer::from(cancelled.clone()).into_result();
        assert_eq!(back, Err(cancelled));
    }

    /// A result with neither a value nor an error is no frame at all.
    #[test]
    fn a_result_with_neither_is_refused() {
        let neither = json!({ "type": "result", "id": 6 });
        assert!(serde_json::from_value::<Frame>(neither).is_err());
    }

    /// A page chooses its action from the failure's kind, so the kind crosses the service.
    #[test]
    fn a_failure_carries_its_kind() {
        let refused = Frame::Result {
            id: 2,
            answer: CoreError::new("This game cannot be played with the Board API.")
                .with_kind(ErrorKind::Refused)
                .into(),
        };
        let text = serde_json::to_string(&refused).expect("json");
        assert!(text.contains(r#""kind":"refused""#), "{text}");
        let Frame::Result { answer, .. } = serde_json::from_str(&text).expect("frame") else {
            panic!("a result");
        };
        let cause = answer.into_result().unwrap_err();
        assert_eq!(cause.kind, Some(ErrorKind::Refused));
        assert!(!cause.aborted);
        // A failure without a kind reads as one with none.
        let plain: Frame =
            serde_json::from_value(json!({ "type": "result", "id": 3, "error": "No." }))
                .expect("frame");
        let Frame::Result { answer, .. } = plain else {
            panic!("a result");
        };
        assert_eq!(answer.into_result(), Err(CoreError::new("No.")));
    }

    /// The cause behind a failure crosses the service for the client's log, apart from the
    /// message a person reads, and reads back from its JSON unchanged.
    #[test]
    fn a_failures_cause_crosses_apart_from_its_message() {
        let failed = Frame::Result {
            id: 5,
            answer: CoreError::wrap(
                "Could not save the games.",
                "No space left on device (os error 28)",
            )
            .with_kind(ErrorKind::Unavailable)
            .into(),
        };
        let text = serde_json::to_value(&failed).expect("json");
        assert_eq!(
            text,
            json!({
                "type": "result",
                "id": 5,
                "error": "Could not save the games.",
                "kind": "unavailable",
                "detail": "No space left on device (os error 28)",
            })
        );
        let read: Frame = serde_json::from_value(text).expect("frame");
        assert_eq!(read, failed);
        let Frame::Result { answer, .. } = read else {
            panic!("a result");
        };
        let cause = answer.into_result().unwrap_err();
        assert_eq!(
            cause,
            CoreError::wrap(
                "Could not save the games.",
                "No space left on device (os error 28)"
            )
            .with_kind(ErrorKind::Unavailable)
        );
        assert_eq!(cause.to_string(), "Could not save the games.");
        // A failure without a cause sends none.
        let plain = serde_json::to_value(Frame::Result {
            id: 6,
            answer: CoreError::new("No.").into(),
        })
        .expect("json");
        assert_eq!(plain, json!({ "type": "result", "id": 6, "error": "No." }));
    }

    /// A cancellation crosses the service as one, so a page can tell it from a failure (an
    /// analysis superseded before it started is no engine error).
    #[test]
    fn a_cancellation_crosses_as_one() {
        let cancelled = Frame::Result {
            id: 4,
            answer: CoreError::aborted("This operation was aborted").into(),
        };
        let text = serde_json::to_value(&cancelled).expect("json");
        assert_eq!(text["aborted"], json!(true));
        let Frame::Result { answer, .. } = serde_json::from_value(text).expect("frame") else {
            panic!("a result");
        };
        assert!(answer.into_result().unwrap_err().aborted);
    }

    /// A frame whose body is exactly `size` bytes.
    fn event_of(size: usize) -> Frame {
        let empty = Frame::Event {
            name: "e".into(),
            payload: json!(""),
        };
        let overhead = serde_json::to_vec(&empty).expect("json").len();
        Frame::Event {
            name: "e".into(),
            payload: json!("a".repeat(size - overhead)),
        }
    }

    /// Frames up to the limit go out, with a length the reader follows to the next frame.
    #[tokio::test]
    async fn frames_up_to_the_limit_are_written_and_read_back_in_turn() {
        let largest = event_of(MAX_FRAME);
        let small = Frame::Focus { focused: true };
        let mut bytes = Vec::new();
        write_frame(&mut bytes, &largest)
            .await
            .expect("the largest frame");
        write_frame(&mut bytes, &small)
            .await
            .expect("a small frame");
        let mut reader = bytes.as_slice();
        let first = read_frame(&mut reader).await.expect("read");
        assert!(first == Some(largest), "the largest frame reads back");
        assert_eq!(read_frame(&mut reader).await.expect("read"), Some(small));
        assert_eq!(read_frame(&mut reader).await.expect("read"), None);

        let over = write_frame(&mut tokio::io::sink(), &event_of(MAX_FRAME + 1)).await;
        assert!(over.is_err_and(|error| error.to_string().contains("over the limit")));
    }

    /// A read that fails is an error, not a closed connection.
    #[tokio::test]
    async fn a_broken_connection_is_an_error() {
        struct Broken;
        impl AsyncRead for Broken {
            fn poll_read(
                self: std::pin::Pin<&mut Self>,
                _: &mut std::task::Context<'_>,
                _: &mut tokio::io::ReadBuf<'_>,
            ) -> std::task::Poll<std::io::Result<()>> {
                std::task::Poll::Ready(Err(std::io::ErrorKind::ConnectionReset.into()))
            }
        }
        assert!(read_frame(&mut Broken).await.is_err());
    }

    /// A hello carries both: the release is named, the protocol a short fingerprint.
    /// A method whose answer or argument changed type makes another protocol: a build reading the
    /// old answer once shared a core with one sending the new.
    #[test]
    fn the_protocol_covers_answer_and_argument_types() {
        use kchess_contracts::core_api::{Method, Param};
        let method = |answer: &'static str, ty: &'static str| Method {
            name: "clearRepertoireMisses",
            doc: "",
            params: Box::leak(Box::new([Param {
                name: "key",
                optional: false,
                ty,
            }])),
            assist: None,
            writes: &[],
            reads: &[],
            answer,
        };
        let schema = kchess_contracts::wire::SCHEMA;
        let frames = frames();
        let before = fingerprint(
            &frames,
            &[method("RepertoireMisses", "RepertoireKey")],
            schema,
        );
        assert_ne!(
            before,
            fingerprint(&frames, &[method("ClearedMisses", "RepertoireKey")], schema)
        );
        assert_ne!(
            before,
            fingerprint(&frames, &[method("RepertoireMisses", "String")], schema)
        );
    }

    /// A type that keeps its name but changes shape (a field renamed) changes the wire schema,
    /// and so the protocol: two builds that differ only there do not share a core. The line
    /// endings a checkout gives the file change nothing.
    #[test]
    fn the_protocol_covers_the_wire_schema() {
        let methods = kchess_contracts::core_api::METHODS;
        let schema = kchess_contracts::wire::SCHEMA;
        let renamed = schema.replacen("\"needsReconnect\"", "\"mustReconnect\"", 1);
        assert_ne!(renamed, schema, "the schema names needsReconnect");
        let frames = frames();
        assert_ne!(
            fingerprint(&frames, methods, schema),
            fingerprint(&frames, methods, &renamed)
        );
        assert_eq!(
            fingerprint(&frames, methods, schema),
            fingerprint(&frames, methods, &schema.replace('\n', "\r\n"))
        );
        assert_eq!(protocol(), fingerprint(&frames, methods, schema));
    }

    /// The frames are part of the protocol: a frame whose shape changes (a field renamed) keeps
    /// two builds apart, as a method's would. Their schema names each frame and field.
    #[test]
    fn the_protocol_covers_the_frames() {
        let methods = kchess_contracts::core_api::METHODS;
        let schema = kchess_contracts::wire::SCHEMA;
        let frames = frames();
        for name in ["hello", "result", "aborted", "capabilities", "suspend"] {
            assert!(frames.contains(&format!("\"{name}\"")), "{name}: {frames}");
        }
        let renamed = frames.replacen("\"aborted\"", "\"cancelled\"", 1);
        assert_ne!(
            fingerprint(&frames, methods, schema),
            fingerprint(&renamed, methods, schema)
        );
    }

    #[test]
    fn the_release_is_named_and_the_protocol_is_a_short_fingerprint() {
        assert!(!release().is_empty());
        assert_eq!(protocol().len(), 16);
    }
}

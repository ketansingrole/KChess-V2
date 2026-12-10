//! The frames clients and the service exchange (`docs/shared-core.md`, "Frames"): a 4-byte
//! big-endian length, then that many bytes of UTF-8 JSON. A client sends `hello` first; the
//! service answers `welcome` or `refuse`. After that, calls, results, cancellations, events and
//! focus reports flow until either side closes.

use kchess_contracts::said::Said;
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
        #[serde(default, skip_serializing_if = "Option::is_none")]
        said: Option<kchess_contracts::said::Said>,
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
        said: Option<Said>,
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
                said,
                kind,
                aborted,
                detail,
            } => {
                let said = said.unwrap_or_else(|| Said::data(error.clone()));
                // What crosses is the error's words; the error behind it stayed in the core's
                // process (`CoreError::source`).
                let mut failure = if aborted {
                    CoreError::aborted(said)
                } else {
                    CoreError::new(said)
                };
                failure.message = error;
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
            said: Some(cause.said),
            kind: cause.kind,
            aborted: cause.aborted,
            detail: cause.detail,
        }
    }
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(tag = "start", rename_all = "camelCase")]
pub enum StartReport {
    Ready,
    AlreadyRunning,
    Failed {
        message: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        said: Option<kchess_contracts::said::Said>,
    },
}

impl StartReport {
    pub fn failed(said: kchess_contracts::said::Said) -> StartReport {
        StartReport::Failed {
            message: said.english(),
            said: Some(said),
        }
    }

    pub fn said(&self) -> Option<kchess_contracts::said::Said> {
        match self {
            StartReport::Failed {
                said: Some(said), ..
            } => Some(said.clone()),
            StartReport::Failed {
                message,
                said: None,
            } => Some(kchess_contracts::said::Said::data(message.clone())),
            StartReport::Ready | StartReport::AlreadyRunning => None,
        }
    }

    pub fn line(&self) -> String {
        let mut line = serde_json::to_string(self).unwrap_or_else(|_| {
            String::from(
                r#"{"start":"failed","message":"The KChess core could not say it started.","said":{"id":"core-the-kchess-core-could-not-say-it-started"}}"#,
            )
        });
        line.push('\n');
        line
    }

    pub fn read(line: &str) -> Option<StartReport> {
        serde_json::from_str(line.trim()).ok()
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

    #[test]
    fn a_start_report_is_one_line_read_back_as_it_was_written() {
        for report in [
            StartReport::Ready,
            StartReport::AlreadyRunning,
            StartReport::failed(kchess_contracts::said::file_problem(
                "Could not lock the profile.",
                kchess_contracts::said::Said::data("Not a directory"),
            )),
        ] {
            let line = report.line();
            assert_eq!(line.matches('\n').count(), 1, "{line}");
            assert!(line.ends_with('\n'));
            assert_eq!(StartReport::read(&line), Some(report));
        }
        assert_eq!(StartReport::read("Serving /tmp/profile"), None);
    }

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

    /// An answer of `null` is a value, not a missing one: it reads back as `null`.
    #[test]
    fn a_null_answer_reads_back_as_null() {
        let text = json!({ "type": "result", "id": 5, "value": null });
        let Frame::Result { answer, .. } = serde_json::from_value(text).expect("frame") else {
            panic!("a result");
        };
        assert_eq!(answer.into_result(), Ok(Value::Null));
    }

    /// A page chooses its action from the failure's kind, so the kind crosses the service.
    #[test]
    fn a_failure_carries_its_kind() {
        let refused = Frame::Result {
            id: 2,
            answer: CoreError::new(kchess_contracts::said::Said::data(
                "This game cannot be played with the Board API.",
            ))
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
        assert_eq!(
            answer.into_result(),
            Err(CoreError::new(kchess_contracts::said::Said::data("No.")))
        );
    }

    /// The cause behind a failure crosses the service for the client's log, apart from the
    /// message a person reads, and reads back from its JSON unchanged.
    #[test]
    fn a_failures_cause_crosses_apart_from_its_message() {
        let failed = Frame::Result {
            id: 5,
            answer: CoreError::wrap(
                kchess_contracts::said::Said::data("Could not save the games."),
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
                "said": { "id": "said-data", "args": { "text": "Could not save the games." } },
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
                kchess_contracts::said::Said::data("Could not save the games."),
                "No space left on device (os error 28)"
            )
            .with_kind(ErrorKind::Unavailable)
        );
        assert_eq!(cause.to_string(), "Could not save the games.");
        // A failure without a cause sends none.
        let plain = serde_json::to_value(Frame::Result {
            id: 6,
            answer: CoreError::new(kchess_contracts::said::Said::data("No.")).into(),
        })
        .expect("json");
        assert_eq!(
            plain,
            json!({
                "type": "result",
                "id": 6,
                "error": "No.",
                "said": { "id": "said-data", "args": { "text": "No." } },
            })
        );
    }

    /// A cancellation crosses the service as one, so a page can tell it from a failure (an
    /// analysis superseded before it started is no engine error).
    #[test]
    fn a_cancellation_crosses_as_one() {
        let cancelled = Frame::Result {
            id: 4,
            answer: CoreError::aborted(kchess_contracts::said::THIS_OPERATION_WAS_ABORTED).into(),
        };
        let text = serde_json::to_value(&cancelled).expect("json");
        assert_eq!(text["aborted"], json!(true));
        let Frame::Result { answer, .. } = serde_json::from_value(text).expect("frame") else {
            panic!("a result");
        };
        assert!(answer.into_result().unwrap_err().aborted);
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
}

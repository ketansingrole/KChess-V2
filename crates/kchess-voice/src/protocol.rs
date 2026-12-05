//! The pipe protocol between the core and the helper: the helper reads requests with
//! [`read_request`] and writes [`Answer`] lines; the core writes [`frame`]s and reads the lines
//! back with [`Answer::read`].
//!
//! Requests arrive on stdin as frames: one tag byte, a little-endian `u32` payload length, then
//! the payload. Every request is answered with exactly one line of compact JSON on stdout.
//!
//! | tag | payload                                        | answer                         |
//! |-----|------------------------------------------------|--------------------------------|
//! | `G` | `{"sampleRate":16000,"grammar":["e four",…]}`  | `{"ok":true}`                  |
//! | `A` | 16-bit little-endian mono PCM                  | `{"partial":…}` or `{"result":…}` |
//! | `F` | empty                                          | `{"result":…}`                 |
//!
//! At start the helper answers `{"ready":true}` once the model has loaded, or `{"error":…}` and
//! exits. A request that fails, including a complete frame that is too large or malformed, is
//! answered with `{"error":…}` and the helper keeps running; only a truncated frame ends it.

use std::io::{self, Read};

use serde::{Deserialize, Serialize};

/// The largest payload accepted: far above a 100 ms chunk, far below anything harmful.
pub const MAX_PAYLOAD: usize = 1 << 20;
/// The longest answer line the core reads.
pub const MAX_LINE: u64 = 1 << 20;
/// The most phrases one grammar may hold, and the longest phrase.
pub(crate) const MAX_PHRASES: usize = 4096;
pub(crate) const MAX_PHRASE_CHARS: usize = 200;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Tag {
    Grammar = b'G',
    Audio = b'A',
    Final = b'F',
}

/// `payload` framed as a `tag` request, or `None` when it is larger than the helper reads.
pub fn frame(tag: Tag, payload: &[u8]) -> Option<Vec<u8>> {
    if payload.len() > MAX_PAYLOAD {
        return None;
    }
    let length = u32::try_from(payload.len()).ok()?;
    let mut frame = Vec::with_capacity(5 + payload.len());
    frame.push(tag as u8);
    frame.extend_from_slice(&length.to_le_bytes());
    frame.extend_from_slice(payload);
    Some(frame)
}

#[derive(Debug, PartialEq)]
pub enum Request {
    Grammar(Grammar),
    Audio(Vec<i16>),
    Final,
    /// A complete frame that was refused; the stream is still aligned on the next frame.
    Invalid(&'static str),
}

#[derive(Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Grammar {
    pub sample_rate: f32,
    pub grammar: Vec<String>,
}

/// The next request, or `None` when stdin closed between frames. An error means the stream broke
/// mid-frame.
pub fn read_request(input: &mut impl Read) -> io::Result<Option<Request>> {
    let mut tag = [0u8; 1];
    if input.read(&mut tag)? == 0 {
        return Ok(None);
    }
    let mut length = [0u8; 4];
    input.read_exact(&mut length)?;
    let length = u32::from_le_bytes(length) as usize;
    if length > MAX_PAYLOAD {
        // Skip the payload unread so the next frame is still found.
        let skipped = io::copy(&mut input.take(length as u64), &mut io::sink())?;
        if skipped < length as u64 {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        return Ok(Some(Request::Invalid("request too large")));
    }
    let mut payload = vec![0u8; length];
    input.read_exact(&mut payload)?;
    Ok(Some(parse(tag[0], &payload)))
}

fn parse(tag: u8, payload: &[u8]) -> Request {
    let length = payload.len();
    const GRAMMAR: u8 = Tag::Grammar as u8;
    const AUDIO: u8 = Tag::Audio as u8;
    const FINAL: u8 = Tag::Final as u8;
    match tag {
        GRAMMAR => {
            let Ok(grammar) = serde_json::from_slice::<Grammar>(payload) else {
                return Request::Invalid("invalid grammar");
            };
            let valid_rate = grammar.sample_rate.is_finite()
                && (8_000.0..=192_000.0).contains(&grammar.sample_rate);
            let valid_phrases = grammar.grammar.len() <= MAX_PHRASES
                && grammar
                    .grammar
                    .iter()
                    .all(|phrase| phrase.chars().count() <= MAX_PHRASE_CHARS);
            if !valid_rate || !valid_phrases {
                return Request::Invalid("invalid grammar");
            }
            Request::Grammar(grammar)
        }
        AUDIO if length.is_multiple_of(2) => Request::Audio(
            payload
                .as_chunks::<2>()
                .0
                .iter()
                .map(|pair| i16::from_le_bytes([pair[0], pair[1]]))
                .collect(),
        ),
        AUDIO => Request::Invalid("odd audio length"),
        FINAL if length == 0 => Request::Final,
        _ => Request::Invalid("unknown request"),
    }
}

/// One recognized word with Vosk's confidence, from 0 to 1.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Word {
    pub word: String,
    pub conf: f64,
}

/// A finished utterance.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Recognized {
    pub text: String,
    pub words: Vec<Word>,
}

/// An answer line.
#[derive(Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Answer {
    Ready(bool),
    Ok(bool),
    Partial(String),
    Result(Recognized),
    Error(String),
}

impl Answer {
    pub fn line(&self) -> String {
        // Serializing these plain values cannot fail.
        let mut text = serde_json::to_string(self).unwrap_or_else(|_| "{}".into());
        text.push('\n');
        text
    }

    pub fn read(line: &[u8]) -> serde_json::Result<Answer> {
        serde_json::from_slice(line)
    }
}

/// Vosk's answers, as far as KChess reads them: anything missing reads as empty.
#[derive(Deserialize, Default)]
struct Vosk {
    #[serde(default)]
    partial: String,
    #[serde(default)]
    text: String,
    #[serde(default)]
    result: Vec<VoskWord>,
}

#[derive(Deserialize)]
struct VoskWord {
    #[serde(default)]
    word: Option<String>,
    #[serde(default)]
    conf: Option<f64>,
}

impl Vosk {
    /// Vosk's JSON; an answer that is not one reads as empty.
    fn read(vosk: &str) -> Vosk {
        serde_json::from_str(vosk).unwrap_or_default()
    }
}

/// Vosk's partial result (`{"partial" : "e two"}`) as an answer.
pub fn partial(vosk: &str) -> Answer {
    Answer::Partial(Vosk::read(vosk).partial)
}

/// Vosk's result (`{"result" : [{"conf":…,"word":…},…], "text" : …}`) as an answer.
pub fn result(vosk: &str) -> Answer {
    let vosk = Vosk::read(vosk);
    let words = vosk
        .result
        .into_iter()
        .filter_map(|word| {
            Some(Word {
                word: word.word?,
                conf: word.conf.unwrap_or(0.0),
            })
        })
        .collect();
    Answer::Result(Recognized {
        text: vosk.text,
        words,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(tag: u8, payload: &[u8]) -> Vec<u8> {
        let mut out = vec![tag];
        out.extend_from_slice(&(payload.len() as u32).to_le_bytes());
        out.extend_from_slice(payload);
        out
    }

    #[test]
    fn the_cores_frames_read_back_as_the_requests_it_meant() {
        let grammar = Grammar {
            sample_rate: 16_000.0,
            grammar: vec!["e four".into()],
        };
        let payload = serde_json::to_vec(&grammar).expect("grammar");
        let mut bytes = super::frame(Tag::Grammar, &payload).expect("frame");
        bytes.extend(super::frame(Tag::Audio, &[1, 0]).expect("frame"));
        bytes.extend(super::frame(Tag::Final, &[]).expect("frame"));
        let requests: Vec<Request> = read_all(&bytes)
            .into_iter()
            .map_while(|request| request.expect("valid"))
            .collect();
        assert_eq!(
            requests,
            vec![
                Request::Grammar(grammar),
                Request::Audio(vec![1]),
                Request::Final
            ]
        );
        assert!(super::frame(Tag::Audio, &vec![0; MAX_PAYLOAD]).is_some());
        assert!(super::frame(Tag::Audio, &vec![0; MAX_PAYLOAD + 1]).is_none());
    }

    /// The answer for the longest phrase a grammar may hold, one word per letter, fits in the
    /// line the core reads.
    #[test]
    fn the_longest_answer_fits_a_line() {
        let text = "a ".repeat(MAX_PHRASE_CHARS / 2);
        let words = text
            .split_whitespace()
            .map(|word| Word {
                word: word.into(),
                conf: 0.123_456_789,
            })
            .collect();
        let line = Answer::Result(Recognized { text, words }).line();
        assert!(line.len() as u64 <= MAX_LINE, "{}", line.len());
    }

    #[test]
    fn answers_read_back_as_written() {
        for answer in [
            Answer::Ready(true),
            Answer::Ok(true),
            Answer::Partial("e".into()),
            result(r#"{"result":[{"conf":0.5,"word":"e"}],"text":"e"}"#),
            Answer::Error("no model".into()),
        ] {
            assert_eq!(
                Answer::read(answer.line().as_bytes()).expect("read"),
                answer
            );
        }
        assert!(Answer::read(br#"{"ok":true,"error":"x"}"#).is_err());
        assert!(Answer::read(br#"{"other":1}"#).is_err());
    }

    fn read_all(bytes: &[u8]) -> Vec<io::Result<Option<Request>>> {
        let mut input = bytes;
        let mut out = Vec::new();
        loop {
            let next = read_request(&mut input);
            let stop = !matches!(next, Ok(Some(_)));
            out.push(next);
            if stop {
                return out;
            }
        }
    }

    #[test]
    fn reads_each_request_kind_then_end_of_input() {
        let mut bytes = frame(
            b'G',
            br#"{"sampleRate":16000,"grammar":["e four","[unk]"]}"#,
        );
        bytes.extend(frame(b'A', &[1, 0, 0xff, 0xff]));
        bytes.extend(frame(b'F', &[]));
        let requests: Vec<Request> = read_all(&bytes)
            .into_iter()
            .map_while(|request| request.expect("valid"))
            .collect();
        assert_eq!(
            requests,
            vec![
                Request::Grammar(Grammar {
                    sample_rate: 16_000.0,
                    grammar: vec!["e four".into(), "[unk]".into()],
                }),
                Request::Audio(vec![1, -1]),
                Request::Final,
            ]
        );
    }

    #[test]
    fn refuses_malformed_frames_and_reads_the_next_one() {
        let long = format!(
            r#"{{"sampleRate":16000,"grammar":["{}"]}}"#,
            "a".repeat(MAX_PHRASE_CHARS + 1)
        );
        assert_eq!(
            read_request(&mut frame(b'A', &[1, 2, 3]).as_slice()).expect("read"),
            Some(Request::Invalid("odd audio length"))
        );
        for bytes in [
            frame(b'A', &[1, 2, 3]),
            frame(b'F', &[0]),
            frame(b'X', &[]),
            frame(b'G', b"[]"),
            frame(b'G', br#"{"sampleRate":0,"grammar":[]}"#),
            frame(b'G', br#"{"sampleRate":16000,"grammar":[],"extra":1}"#),
            frame(b'G', long.as_bytes()),
            frame(b'A', &vec![0; MAX_PAYLOAD + 2]),
        ] {
            let mut bytes = bytes;
            bytes.extend(frame(b'F', &[]));
            let mut input = bytes.as_slice();
            assert!(
                matches!(read_request(&mut input), Ok(Some(Request::Invalid(_)))),
                "{:?}",
                &bytes[..5]
            );
            assert_eq!(
                read_request(&mut input).expect("next"),
                Some(Request::Final)
            );
        }
        // The largest payload is read; a frame cut short ends the stream.
        let largest = frame(b'A', &vec![0; MAX_PAYLOAD]);
        assert!(matches!(
            read_request(&mut largest.as_slice()),
            Ok(Some(Request::Audio(samples))) if samples.len() == MAX_PAYLOAD / 2
        ));
        for bytes in [
            vec![b'A', 0xff, 0xff, 0xff, 0xff],
            vec![b'A', 4, 0, 0, 0, 1],
        ] {
            assert!(read_request(&mut bytes.as_slice()).is_err(), "{bytes:?}");
        }
    }

    #[test]
    fn rewrites_vosk_json_as_compact_lines() {
        let vosk = "{\n  \"result\" : [{\n      \"conf\" : 0.98,\n      \"end\" : 1.2,\n      \"start\" : 0.9,\n      \"word\" : \"e\"\n    }, {\n      \"conf\" : 1.0,\n      \"word\" : \"four\"\n    }],\n  \"text\" : \"e four\"\n}";
        assert_eq!(
            result(vosk).line(),
            "{\"result\":{\"text\":\"e four\",\"words\":[{\"word\":\"e\",\"conf\":0.98},{\"word\":\"four\",\"conf\":1.0}]}}\n"
        );
        assert_eq!(
            partial("{\n  \"partial\" : \"e fo\"\n}").line(),
            "{\"partial\":\"e fo\"}\n"
        );
        assert_eq!(
            result("{\n  \"text\" : \"\"\n}").line(),
            "{\"result\":{\"text\":\"\",\"words\":[]}}\n"
        );
        assert_eq!(Answer::Ready(true).line(), "{\"ready\":true}\n");
        assert_eq!(
            Answer::Error("no \"model\"".into()).line(),
            "{\"error\":\"no \\\"model\\\"\"}\n"
        );
    }

    fn grammar(rate: &str, phrases: &[String]) -> Request {
        let body = format!(
            r#"{{"sampleRate":{rate},"grammar":{}}}"#,
            serde_json::to_string(phrases).expect("phrases")
        );
        parse(b'G', body.as_bytes())
    }

    #[test]
    fn a_grammar_is_bounded_by_its_rate_and_phrases() {
        let none: [String; 0] = [];
        assert!(matches!(grammar("8000", &none), Request::Grammar(_)));
        assert!(matches!(grammar("192000", &none), Request::Grammar(_)));
        assert_eq!(grammar("7999", &none), Request::Invalid("invalid grammar"));
        assert_eq!(
            grammar("192001", &none),
            Request::Invalid("invalid grammar")
        );
        assert_eq!(
            grammar("-16000", &none),
            Request::Invalid("invalid grammar")
        );

        let many = vec!["a".to_string(); MAX_PHRASES];
        assert!(matches!(grammar("16000", &many), Request::Grammar(_)));
        let too_many = vec!["a".to_string(); MAX_PHRASES + 1];
        assert_eq!(
            grammar("16000", &too_many),
            Request::Invalid("invalid grammar")
        );

        // A phrase is measured in characters, not bytes.
        let longest = vec!["é".repeat(MAX_PHRASE_CHARS)];
        assert!(matches!(grammar("16000", &longest), Request::Grammar(_)));
    }

    #[test]
    fn empty_audio_is_an_empty_chunk() {
        assert_eq!(parse(b'A', &[]), Request::Audio(Vec::new()));
    }

    #[test]
    fn unreadable_vosk_output_becomes_an_empty_answer() {
        assert_eq!(partial("not json"), Answer::Partial(String::new()));
        assert_eq!(
            result("not json"),
            Answer::Result(Recognized {
                text: String::new(),
                words: Vec::new(),
            })
        );
        // A word without its text is dropped; one without a confidence counts as 0.
        assert_eq!(
            result(r#"{"result":[{"conf":0.5},{"word":"e"}],"text":"e"}"#),
            Answer::Result(Recognized {
                text: "e".into(),
                words: vec![Word {
                    word: "e".into(),
                    conf: 0.0,
                }],
            })
        );
    }

    #[test]
    fn an_empty_input_is_the_end_of_the_stream() {
        assert!(matches!(read_request(&mut [].as_slice()), Ok(None)));
        // A tag with no length after it is a frame cut short.
        assert!(read_request(&mut b"F".as_slice()).is_err());
    }
}

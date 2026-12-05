//! The editor by voice: “white knight F three”, “remove E four”, “clear board”, “black to move”.

use gpui_kit::*;
use kchess_domain::voice::{self, EditorAction};
use kchess_ui_audio::voice::{Attempt, VoiceEvent, VoiceOutcome, VoiceSource};
use shakmaty::Color;

use crate::EditorPage;

impl EditorPage {
    pub(crate) fn voice_heard(
        &mut self,
        event: &VoiceEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.voice.owns(event) || !self.voice.enabled {
            return;
        }
        let heard = match event {
            VoiceEvent::Missed { heard, .. } => {
                let attempt = Attempt {
                    source: VoiceSource::Editor,
                    heard,
                    outcome: VoiceOutcome::Unclear,
                    parsed: None,
                    expected: None,
                    fen: None,
                };
                kchess_ui_audio::voice::log(&attempt, None, cx);
                return;
            }
            VoiceEvent::Heard { heard, .. } => heard,
        };
        let action = voice::spoken_edit(&heard.text, self.last_color);
        let fen = self.problem().is_none().then(|| self.fen());
        let parsed = action
            .as_ref()
            .and_then(|action| serde_json::to_string(action).ok());
        let attempt = Attempt {
            source: VoiceSource::Editor,
            heard,
            outcome: if action.is_some() {
                VoiceOutcome::Command
            } else if heard.unclear {
                VoiceOutcome::Unclear
            } else {
                VoiceOutcome::Invalid
            },
            parsed: parsed.as_deref(),
            expected: None,
            fen: fen.as_deref(),
        };
        kchess_ui_audio::voice::log(&attempt, None, cx);
        let side = |color: &str| if color == "white" { "White" } else { "Black" };
        let feedback = match action {
            Some(EditorAction::Place {
                square,
                color,
                role,
            }) => {
                self.last_color = if color == "white" { "white" } else { "black" };
                self.put_piece(&square, Some((color.as_str(), role)), cx);
                format!("{} {role} on {}", side(&color), square.to_uppercase())
            }
            Some(EditorAction::Remove { square }) => {
                self.put_piece(&square, None, cx);
                format!("Cleared {}", square.to_uppercase())
            }
            Some(EditorAction::Clear) => {
                self.clear_board(cx);
                "Board cleared".into()
            }
            Some(EditorAction::Start) => {
                self.start_position(cx);
                "Starting position".into()
            }
            Some(EditorAction::Turn { color }) => {
                self.set_turn(
                    if color == "white" {
                        Color::White
                    } else {
                        Color::Black
                    },
                    cx,
                );
                format!("{} to move", side(&color))
            }
            Some(EditorAction::Flip) => {
                self.flip(cx);
                "Board flipped".into()
            }
            Some(EditorAction::Analyze) => match self.problem() {
                Some(problem) => format!("Can’t analyse yet: {problem}"),
                None => {
                    self.analyse(window, cx);
                    String::new()
                }
            },
            _ if heard.unclear => "Didn’t catch that. Try “white knight F three”.".into(),
            _ => format!(
                "Heard “{}”. Try “white knight F three”, “remove E four” or “clear board”.",
                heard.text
            ),
        };
        self.voice.feedback = (!feedback.is_empty()).then(|| feedback.into());
        cx.notify();
    }
}

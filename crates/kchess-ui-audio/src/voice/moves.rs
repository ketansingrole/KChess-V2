//! Spoken moves on a board: a clear move is played (unless Settings ask to
//! confirm moves), an unsure or ambiguous one waits for “confirm”, its number, or the move said
//! again. A page's own commands (“take back”, “back”) are tried first. Each phrase goes to the
//! voice history with what came of it, and once a move is made where it was said, the move that was
//! meant: that pairing of “heard” and “meant” shows where recognition goes wrong.

use gpui_kit::component::Sizable as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::*;
use kchess_domain::variant::Setup;

use super::control::Control;
use super::{Entry, Heard, VoiceEvent};
use kchess_contracts::types::{VoiceOutcome, VoiceSource, VoiceUpdate};
use kchess_domain::voice::{PuzzleCommand, SpokenMove};
use kchess_ui::icon;

/// What a page made of a phrase it took as a command.
pub struct Reply {
    pub said: String,
    pub feedback: String,
    /// False when it was a command but not one that applies now.
    pub understood: bool,
}

/// A move the phrase could mean.
#[derive(Clone, Debug, PartialEq)]
pub struct Choice {
    pub uci: String,
    pub san: String,
}

/// When the board takes a move: `taking` is the player's turn at the live position, `idle` says
/// why not otherwise, and `immediate` plays a lone match at once (trying a move there costs
/// nothing).
pub struct Turn<'a> {
    pub taking: bool,
    pub idle: Option<&'a str>,
    pub immediate: bool,
}

/// What the page should do with a phrase.
#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    Nothing,
    Play(String),
}

/// A training board command a page has a button for, and what voice answers to it.
pub struct Offer {
    pub command: PuzzleCommand,
    /// Its button would do something now.
    pub now: bool,
    /// What voice answers when it is done, and when its button would do nothing.
    pub done: &'static str,
    pub not_now: &'static str,
}

impl Offer {
    pub fn new(
        command: PuzzleCommand,
        now: bool,
        done: &'static str,
        not_now: &'static str,
    ) -> Offer {
        Offer {
            command,
            now,
            done,
            not_now,
        }
    }
}

/// What a training page should do with a phrase.
#[derive(Clone, Debug, PartialEq)]
pub enum Said {
    Nothing,
    Play(String),
    /// Run what the command's button runs.
    Command(PuzzleCommand),
}

/// Moves and the phrases of the commands a page offers: what its board listens for.
pub fn offered_grammar(offers: &[Offer]) -> Vec<String> {
    let commands: Vec<PuzzleCommand> = offers.iter().map(|offer| offer.command).collect();
    kchess_domain::voice::commands_grammar(&commands)
}

/// Where the choices' element ids start in the bar (`voice_bar` numbers its own from 0).
const CHOICE_IDS: usize = 10;

/// A board's voice input: on or off, the choice waiting, and what was last said.
pub struct VoiceMoves {
    pub source: VoiceSource,
    /// On or off, and the answer to the last phrase.
    pub control: Control,
    pub choices: Vec<Choice>,
    /// The position the choices belong to.
    context: String,
    /// The moves (SAN) that led to the position, when the page tells them.
    line: Option<Vec<String>>,
    /// The phrase that offered the choices waiting.
    pending: Option<Entry>,
    /// The last phrase that came to nothing, which the next one retries.
    last_miss: Option<Entry>,
    /// Phrases said in this position, and the line when the first was.
    position_entries: Vec<Entry>,
    position_line: Vec<String>,
}

/// Every legal move the words could be in a setup: a move with its choices, confirm, cancel, or
/// nothing; nothing too when the setup is not a legal position.
pub fn spoken_move(text: &str, setup: &Setup) -> SpokenMove {
    match setup.position() {
        Some(pos) => kchess_domain::voice::spoken_move(text, &pos),
        None => {
            crate::log::write(
                kchess_contracts::Level::Warn,
                "voice",
                &format!("a phrase was heard at an illegal position: {}", setup.fen),
            );
            SpokenMove::Invalid
        }
    }
}

/// The move played after `before`, when `line` is `before` and one move more.
fn meant<'a>(before: &[String], line: &'a [String]) -> Option<&'a str> {
    (line.len() == before.len() + 1 && line.starts_with(before))
        .then(|| line[before.len()].as_str())
}

impl VoiceMoves {
    pub fn new(source: VoiceSource, cx: &mut App) -> VoiceMoves {
        VoiceMoves {
            source,
            control: Control::new(true, cx),
            choices: Vec::new(),
            context: String::new(),
            line: None,
            pending: None,
            last_miss: None,
            position_entries: Vec::new(),
            position_line: Vec::new(),
        }
    }

    /// Voice on or off for this board.
    pub(crate) fn toggle(&mut self, on: bool, grammar: Vec<String>, active: bool, cx: &mut App) {
        self.settle(VoiceOutcome::Abandoned, None, cx);
        self.choices.clear();
        self.control.toggle(on, grammar, active, cx);
    }

    /// The board changed (a move, the turn, the position shown): a choice waiting is dropped,
    /// the phrases said before learn which move followed (`line`, the moves that lead to the
    /// position now), and the recognizer starts a fresh phrase.
    pub fn sync(
        &mut self,
        context: &str,
        line: Option<Vec<String>>,
        grammar: Vec<String>,
        active: bool,
        cx: &mut App,
    ) {
        if context != self.context {
            self.context = context.to_string();
            if !self.choices.is_empty() {
                self.settle(VoiceOutcome::Abandoned, None, cx);
                self.choices.clear();
                self.control.feedback = None;
            }
            self.learn(line.as_deref(), cx);
        }
        self.line = line;
        self.control.sync(grammar, active, cx);
    }

    /// Voice is on here: switched on, and still this board's (leaving the page turns it off).
    pub(crate) fn is_on(&self, cx: &App) -> bool {
        self.control.is_on(cx)
    }

    /// Record a phrase in the voice history, when Settings keep one. `track`: the
    /// phrase was about this position's move, so it learns which move was then played.
    fn record(
        &mut self,
        heard: &Heard,
        outcome: VoiceOutcome,
        parsed: Option<&str>,
        fen: &str,
        track: bool,
        cx: &mut App,
    ) -> Option<Entry> {
        let entry = super::log(
            &super::Attempt {
                source: self.source,
                heard,
                outcome,
                parsed,
                expected: None,
                fen: Some(fen),
            },
            self.last_miss.clone(),
            cx,
        )?;
        if track {
            if self.position_entries.is_empty() {
                self.position_line = self.line.clone().unwrap_or_default();
            }
            self.position_entries.push(entry.clone());
        }
        if matches!(outcome, VoiceOutcome::Invalid | VoiceOutcome::Unclear) {
            self.last_miss = Some(entry.clone());
        }
        Some(entry)
    }

    /// Close the choice waiting with how it ended.
    fn settle(&mut self, outcome: VoiceOutcome, expected: Option<&str>, cx: &App) {
        let Some(attempt) = self.pending.take() else {
            return;
        };
        if !matches!(
            outcome,
            VoiceOutcome::Played | VoiceOutcome::Confirmed | VoiceOutcome::Picked
        ) {
            self.last_miss = Some(attempt.clone());
        }
        let update = VoiceUpdate {
            outcome: Some(outcome),
            expected: expected.map(str::to_string),
        };
        super::amend(attempt, update, cx);
    }

    /// The position moved on: its phrases learn which move was played there, when the line
    /// grew by one move from where they were said.
    fn learn(&mut self, line: Option<&[String]>, cx: &App) {
        let entries = std::mem::take(&mut self.position_entries);
        let before = std::mem::take(&mut self.position_line);
        self.last_miss = None;
        let Some(san) = line.and_then(|line| meant(&before, line)) else {
            return;
        };
        for entry in entries {
            let update = VoiceUpdate {
                outcome: None,
                expected: Some(san.to_string()),
            };
            super::amend(entry, update, cx);
        }
    }

    /// The phrase `event` brings this board to act on: none when the event is another page's, or
    /// when the phrase was too unsure (or only noise), which is recorded at `fen`; `taking` as for
    /// `hear`.
    fn heard(
        &mut self,
        event: &VoiceEvent,
        fen: &str,
        taking: bool,
        cx: &mut App,
    ) -> Option<Heard> {
        if !self.control.owns(event) {
            return None;
        }
        match event {
            VoiceEvent::Missed { heard, .. } => {
                self.missed(heard, fen, taking, cx);
                None
            }
            VoiceEvent::Heard { heard, .. } => Some(heard.clone()),
        }
    }

    fn missed(&mut self, heard: &Heard, fen: &str, taking: bool, cx: &mut App) {
        if self.control.enabled {
            self.record(heard, VoiceOutcome::Unclear, None, fen, taking, cx);
        }
    }

    /// A voice event on this board, as `phrase` takes its phrase: `None` when it is another page's,
    /// or too unsure (or only noise), which is recorded at `setup` and asks nothing of the page.
    pub fn hear(
        &mut self,
        event: &VoiceEvent,
        setup: &Setup,
        turn: Turn,
        command: impl FnOnce(&str) -> Option<Reply>,
        cx: &mut App,
    ) -> Option<Action> {
        let heard = self.heard(event, &setup.fen, turn.taking, cx)?;
        Some(self.phrase(&heard, setup, turn, command, cx))
    }

    /// A phrase on this board: the page's command, a choice's number, confirm or cancel, or a
    /// move.
    fn phrase(
        &mut self,
        heard: &Heard,
        setup: &Setup,
        turn: Turn,
        command: impl FnOnce(&str) -> Option<Reply>,
        cx: &mut App,
    ) -> Action {
        let Turn {
            taking,
            idle,
            immediate,
        } = turn;
        if !self.control.enabled {
            return Action::Nothing;
        }
        let fen = setup.fen.clone();
        self.control.heard = Some(heard.text.clone().into());
        if let Some(reply) = command(&heard.text) {
            let outcome = if reply.understood {
                VoiceOutcome::Command
            } else {
                VoiceOutcome::Invalid
            };
            self.record(heard, outcome, Some(&reply.said), &fen, false, cx);
            // Drop a pending move now, so that the command's own answer stays on screen.
            if !self.choices.is_empty() {
                self.settle(VoiceOutcome::Abandoned, None, cx);
            }
            self.choices.clear();
            self.control.feedback = Some(reply.feedback.into());
            return Action::Nothing;
        }
        if !taking {
            self.record(
                heard,
                VoiceOutcome::Invalid,
                Some("not your move"),
                &fen,
                false,
                cx,
            );
            self.control.feedback = idle.map(|idle| SharedString::from(idle.to_string()));
            return Action::Nothing;
        }
        let number = kchess_domain::voice::spoken_choice(&heard.text);
        if let Some(number) = number
            && !self.choices.is_empty()
            && !heard.unclear
        {
            self.record(
                heard,
                VoiceOutcome::Command,
                Some(&format!("#{number}")),
                &fen,
                true,
                cx,
            );
            return match self
                .choices
                .get(usize::from(number).saturating_sub(1))
                .cloned()
            {
                Some(choice) => self.choose(choice, VoiceOutcome::Confirmed, cx),
                None => {
                    self.control.feedback = Some("Choose one of the numbered moves".into());
                    Action::Nothing
                }
            };
        }
        self.hear_move(heard, setup, immediate, &fen, cx)
    }

    /// A phrase that is neither the page's command nor a choice's number: cancel, confirm or a
    /// move.
    fn hear_move(
        &mut self,
        heard: &Heard,
        setup: &Setup,
        immediate: bool,
        fen: &str,
        cx: &mut App,
    ) -> Action {
        let parsed = spoken_move(&heard.text, setup);
        match parsed {
            SpokenMove::Cancel if !heard.unclear => {
                self.record(heard, VoiceOutcome::Command, Some("cancel"), fen, true, cx);
                self.cancel(cx);
                Action::Nothing
            }
            SpokenMove::Confirm if !heard.unclear => {
                self.record(heard, VoiceOutcome::Command, Some("confirm"), fen, true, cx);
                match self.choices.as_slice() {
                    [only] => {
                        let only = only.clone();
                        self.choose(only, VoiceOutcome::Confirmed, cx)
                    }
                    _ => {
                        self.control.feedback = Some("Say a move, or choose its number".into());
                        Action::Nothing
                    }
                }
            }
            SpokenMove::Move { choices } => {
                let offered: Vec<Choice> = choices
                    .into_iter()
                    .map(|choice| Choice {
                        uci: choice.uci,
                        san: choice.san,
                    })
                    .collect();
                self.offer(heard, offered, immediate, fen, cx)
            }
            _ => {
                self.record(
                    heard,
                    if heard.unclear {
                        VoiceOutcome::Unclear
                    } else {
                        VoiceOutcome::Invalid
                    },
                    None,
                    fen,
                    true,
                    cx,
                );
                self.control.feedback = Some(
                    if heard.unclear {
                        "Didn’t catch that. Repeat, or try “Echo four” for E4.".to_string()
                    } else {
                        format!("Heard “{}”: no legal move matches.", heard.text)
                    }
                    .into(),
                );
                Action::Nothing
            }
        }
    }

    /// A voice event on a training board: one of the commands `offers` (as its button, when it
    /// does something now), else as `hear` takes it; `None` as for `hear`.
    pub fn hear_offered(
        &mut self,
        event: &VoiceEvent,
        setup: &Setup,
        turn: Turn,
        offers: &[Offer],
        cx: &mut App,
    ) -> Option<Said> {
        let mut chosen = None;
        let command = |text: &str| {
            let command = kchess_domain::voice::puzzle_command(text)?;
            let offer = offers.iter().find(|offer| offer.command == command)?;
            chosen = offer.now.then_some(command);
            Some(Reply {
                said: command.as_str().into(),
                feedback: if offer.now { offer.done } else { offer.not_now }.into(),
                understood: offer.now,
            })
        };
        let action = self.hear(event, setup, turn, command, cx)?;
        Some(match action {
            Action::Play(uci) => Said::Play(uci),
            Action::Nothing => chosen.map_or(Said::Nothing, Said::Command),
        })
    }

    fn offer(
        &mut self,
        heard: &Heard,
        offered: Vec<Choice>,
        immediate: bool,
        fen: &str,
        cx: &mut App,
    ) -> Action {
        let sans = offered
            .iter()
            .map(|choice| choice.san.as_str())
            .collect::<Vec<_>>()
            .join("|");
        // Saying the move waiting again confirms it.
        if let ([only], [pending]) = (offered.as_slice(), self.choices.as_slice())
            && only.uci == pending.uci
        {
            let pending = pending.clone();
            self.record(
                heard,
                VoiceOutcome::Command,
                Some(&format!("repeat {sans}")),
                fen,
                true,
                cx,
            );
            return self.choose(pending, VoiceOutcome::Confirmed, cx);
        }
        if !self.choices.is_empty() {
            self.settle(VoiceOutcome::Replaced, None, cx);
        }
        let confirm = crate::settings::frontend(cx).voice_confirm_moves;
        if let [only] = offered.as_slice()
            && (immediate || (!confirm && !heard.unclear))
        {
            self.record(heard, VoiceOutcome::Played, Some(&sans), fen, true, cx);
            let only = only.clone();
            return self.choose(only, VoiceOutcome::Played, cx);
        }
        self.pending = self.record(heard, VoiceOutcome::Pending, Some(&sans), fen, true, cx);
        self.control.feedback = Some(
            match offered.as_slice() {
                [only] if heard.unclear => {
                    format!(
                        "Did you mean {}? Say “confirm”, or repeat the move.",
                        only.san
                    )
                }
                [only] => format!("Play {}? Say “confirm” or “cancel”.", only.san),
                _ => "Several moves match: say its number, or select it.".into(),
            }
            .into(),
        );
        self.choices = offered;
        Action::Nothing
    }

    fn choose(&mut self, choice: Choice, outcome: VoiceOutcome, cx: &App) -> Action {
        // Settled before the move: the board's change abandons any choice still waiting.
        self.settle(outcome, Some(&choice.san), cx);
        self.choices.clear();
        self.control.feedback = Some(format!("Played {}", choice.san).into());
        Action::Play(choice.uci)
    }

    /// The numbered choices, and Cancel; `pick` plays the one clicked.
    pub(crate) fn choice_buttons(
        &self,
        id: &'static str,
        pick: impl Fn(String, &mut Window, &mut App) + Clone + 'static,
        cancel: impl Fn(&mut Window, &mut App) + 'static,
    ) -> Vec<AnyElement> {
        let mut buttons: Vec<AnyElement> = self
            .choices
            .iter()
            .enumerate()
            .map(|(index, choice)| {
                let pick = pick.clone();
                let uci = choice.uci.clone();
                // The bar's own buttons take the low numbers.
                Button::new((id, CHOICE_IDS + index))
                    .small()
                    .outline()
                    .label(format!("{} · {}", index + 1, choice.san))
                    .on_click(move |_, window, cx| pick(uci.clone(), window, cx))
                    .into_any_element()
            })
            .collect();
        if !self.choices.is_empty() {
            buttons.push(
                Button::new((id, 99usize))
                    .small()
                    .ghost()
                    .icon(icon("x"))
                    .accessibility_label("Cancel move")
                    .on_click(move |_, window, cx| cancel(window, cx))
                    .into_any_element(),
            );
        }
        buttons
    }

    /// A choice was clicked (`picked`).
    pub(crate) fn picked(&mut self, uci: &str, cx: &App) -> Action {
        match self
            .choices
            .iter()
            .find(|choice| choice.uci == uci)
            .cloned()
        {
            Some(choice) => self.choose(choice, VoiceOutcome::Picked, cx),
            None => Action::Nothing,
        }
    }

    pub(crate) fn cancel(&mut self, cx: &App) {
        self.settle(VoiceOutcome::Cancelled, None, cx);
        self.choices.clear();
        self.control.feedback = Some("Move cancelled".into());
    }
}

/// What a board page passes to its voice bar.
pub struct BoardBar {
    pub id: &'static str,
    pub hint: &'static str,
    /// The page takes moves now.
    pub active: bool,
    /// The recognizer listens now (moves, or the page's commands).
    pub listening: bool,
    pub grammar: Vec<String>,
}

/// How a page reaches its voice state to change it.
pub struct Access<V> {
    pub write: fn(&mut V) -> &mut VoiceMoves,
    /// Plays a move the player chose.
    pub play: fn(&mut V, &str, &mut Window, &mut Context<V>),
}

impl<V> Clone for Access<V> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<V> Copy for Access<V> {}

/// A board page's voice bar: its toggle, the numbered choices and Cancel.
/// `state` is the page's voice state, read here as the page renders.
pub fn board_bar<V: 'static>(
    state: &VoiceMoves,
    page: WeakEntity<V>,
    access: Access<V>,
    bar: BoardBar,
    cx: &App,
) -> (AnyElement, Option<AnyElement>) {
    let (owner, on) = (state.control.owner, state.is_on(cx));
    let (feedback, heard) = (state.control.feedback.clone(), state.control.heard.clone());
    let (pick, cancel, toggle) = (page.clone(), page.clone(), page);
    let extra = state.choice_buttons(
        bar.id,
        move |uci, window, cx| {
            pick.update(cx, |this, cx| {
                if let Action::Play(uci) = (access.write)(this).picked(&uci, cx) {
                    (access.play)(this, &uci, window, cx);
                }
                cx.notify();
            })
            .ok();
        },
        move |_, cx| {
            cancel
                .update(cx, |this, cx| {
                    (access.write)(this).cancel(cx);
                    cx.notify();
                })
                .ok();
        },
    );
    let (grammar, listening) = (bar.grammar, bar.listening);
    let bar = super::bar::Bar {
        id: bar.id,
        owner,
        enabled: on,
        active: bar.active,
        hint: bar.hint.into(),
        feedback,
        heard,
        extra,
        inline: false,
        end: true,
    };
    let line = super::bar::voice_line(&bar, cx);
    let controls = super::voice_bar(
        bar,
        move |on, _, cx| {
            let grammar = grammar.clone();
            toggle
                .update(cx, |this, cx| {
                    (access.write)(this).toggle(on, grammar, listening, cx);
                    cx.notify();
                })
                .ok();
        },
        cx,
    );
    (controls, line)
}

#[cfg(test)]
mod tests {
    use super::{Action, Offer, Said, Setup, SpokenMove, Turn, VoiceMoves, meant, spoken_move};
    use crate::voice::{Heard, VoiceEvent};
    use kchess_contracts::types::VoiceSource;
    use kchess_domain::voice::PuzzleCommand;

    /// A board acts on a phrase only when it is its own and clear enough; a move then waits for
    /// the player's turn, and a command the page offers comes before any move.
    #[gpui_kit::test]
    fn a_board_acts_only_on_its_own_clear_phrases(cx: &mut gpui_kit::TestAppContext) {
        // A scripted core answers on the test's executor: a real core's thread would still hold
        // the history's saves, which run on the main thread, when the test ends.
        let script = cx.update(|cx| {
            gpui_kit::init(cx);
            let script = kchess_ui_app::scripted::start(cx);
            kchess_ui_app::settings::init_for_tests(cx);
            crate::voice::init(cx);
            script
        });
        script.answer::<kchess_contracts::calls::SaveVoiceAttempt>(1);
        cx.update(|cx| {
            let start = Setup::standard();
            let turn = |taking| Turn {
                taking,
                idle: Some("Wait for your move"),
                immediate: true,
            };
            let mut board = VoiceMoves::new(VoiceSource::Puzzles, cx);
            let mut other = VoiceMoves::new(VoiceSource::Puzzles, cx);
            let theirs = other.control.hear_clearly("e four");
            assert_eq!(board.hear(&theirs, &start, turn(true), |_| None, cx), None);
            let mine = board.control.hear_clearly("e four");
            let unsure = VoiceEvent::Missed {
                owner: board.control.owner,
                heard: Heard::clear("e four"),
            };
            assert_eq!(board.hear(&unsure, &start, turn(true), |_| None, cx), None);
            assert_eq!(board.control.feedback, None);
            assert_eq!(
                board.hear(&mine, &start, turn(false), |_| None, cx),
                Some(Action::Nothing)
            );
            assert_eq!(
                board.control.feedback.as_ref().map(ToString::to_string),
                Some("Wait for your move".to_string())
            );
            assert_eq!(
                board.hear(&mine, &start, turn(true), |_| None, cx),
                Some(Action::Play("e2e4".into()))
            );
            let offers = [Offer::new(PuzzleCommand::Hint, true, "Hint", "No hint")];
            let hint = board.control.hear_clearly("hint");
            assert_eq!(
                board.hear_offered(&hint, &start, turn(true), &offers, cx),
                Some(Said::Command(PuzzleCommand::Hint))
            );
            let not_now = [Offer::new(PuzzleCommand::Hint, false, "Hint", "No hint")];
            assert_eq!(
                board.hear_offered(&hint, &start, turn(true), &not_now, cx),
                Some(Said::Nothing)
            );
            assert_eq!(
                board.control.feedback.as_ref().map(ToString::to_string),
                Some("No hint".to_string())
            );
        });
        cx.run_until_parked();
        // What this board heard was saved to the voice history.
        assert!(script.count::<kchess_contracts::calls::SaveVoiceAttempt>() >= 1);
    }

    #[test]
    fn phrases_learn_the_move_played_next_and_nothing_else() {
        let line = |sans: &[&str]| sans.iter().map(|san| san.to_string()).collect::<Vec<_>>();
        assert_eq!(meant(&line(&["e4"]), &line(&["e4", "e5"])), Some("e5"));
        assert_eq!(meant(&[], &line(&["d4"])), Some("d4"));
        // A takeback, a jump through the moves, or another line teaches nothing.
        assert_eq!(meant(&line(&["e4", "e5"]), &line(&["e4"])), None);
        assert_eq!(meant(&line(&["e4"]), &line(&["e4", "e5", "Nf3"])), None);
        assert_eq!(meant(&line(&["e4"]), &line(&["d4", "d5"])), None);
    }

    #[test]
    fn spoken_words_become_legal_moves() {
        let start = Setup::standard();
        let first = |text: &str| match spoken_move(text, &start) {
            SpokenMove::Move { choices } => choices[0].clone(),
            other => panic!("{text}: {other:?}"),
        };
        assert_eq!(first("e four").uci, "e2e4");
        assert_eq!(first("e four").san, "e4");
        assert_eq!(first("knight f three").uci, "g1f3");
        assert_eq!(spoken_move("confirm", &start), SpokenMove::Confirm);
        // An illegal setup hears no move.
        let empty = Setup::standard_at("8/8/8/8/8/8/8/8 w - - 0 1");
        assert_eq!(spoken_move("e four", &empty), SpokenMove::Invalid);
    }
}

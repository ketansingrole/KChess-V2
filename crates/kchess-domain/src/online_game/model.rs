//! The state of one online game, what a transition reads from its host, and what it returns to
//! the driver: the effects the host must see in order, and any network call the driver must make.

use serde::{Deserialize, Serialize};

use crate::named::Named;
use crate::perf::Speed;
use crate::records::challenge::OnlineOptions;
use crate::said::Said;
use crate::variant::Variant;

use super::connection::OnlineConnection;
use crate::color::{self, Color};
use crate::misc::constants::NotificationKind;
use crate::replay::replay_setup;
use crate::result::GameResult;
use crate::rules::INITIAL_FEN;
pub(crate) use crate::variant::Setup;

crate::union!(
    /// Where the board's online game stands.
    GamePhase {
        Idle = "idle",
        Seeking = "seeking",
        Playing = "playing",
        Finished = "finished",
        /// A game the board cannot reach right now, or Lichess being asked for one.
        Disconnected = "disconnected",
    }
);

crate::union!(
    /// A draw or takeback offer on the board: none, ours, or the opponent's.
    Offer {
        None = "none",
        Mine = "mine",
        Theirs = "theirs",
    }
);

crate::wire_enum!(
    /// Which chat room a message belongs to.
    ChatRoom, CHAT_ROOMS refused crate::said::CHECK_INVALID_CHAT_ROOM {
        Player = "player",
        Spectator = "spectator",
    }
);

/// `{ initial, increment }` in seconds.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct ClockConfig {
    pub initial: f64,
    pub increment: f64,
}

/// The last game, kept for a rematch.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct FinishedGame {
    pub id: String,
    pub account: String,
    pub opponent: String,
    #[serde(with = "color::by_name")]
    #[schemars(with = "color::ColorName")]
    pub color: Color,
    pub rated: bool,
    pub setup: Setup,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub minutes: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub increment: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub days: Option<f64>,
}

/// The game's state, with the connection epoch and the request generation (a newer request
/// supersedes every earlier one). Absent options are `null` on the wire.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Model {
    pub online_phase: GamePhase,
    pub online_id: String,
    pub online_account: String,
    pub online_connection: Option<OnlineConnection>,
    pub online_moves: Vec<String>,
    #[serde(with = "color::by_name")]
    #[schemars(with = "color::ColorName")]
    pub online_color: Color,
    #[serde(deserialize_with = "crate::said::or_text")]
    pub online_opponent: Said,
    pub online_opponent_rating: Option<f64>,
    /// Our own rating in this game, as Lichess sent it with the players.
    #[serde(default)]
    pub online_rating: Option<f64>,
    pub online_status: Option<crate::said::Said>,
    /// The finished game's result; none (the empty string) while none is known.
    #[serde(default, with = "crate::result::empty_as_none")]
    #[schemars(with = "String")]
    pub online_result: Option<GameResult>,
    pub online_initial: f64,
    pub online_game_rated: bool,
    pub online_setup: Setup,
    pub online_unsupported: String,
    /// The speed Lichess names the game's; absent (`""` on the wire) until it says.
    #[serde(with = "crate::named::empty_as_none")]
    #[schemars(with = "String")]
    pub online_speed: Option<Named<Speed>>,
    pub online_clock_config: Option<ClockConfig>,
    pub online_days_per_turn: Option<f64>,
    pub online_tournament: String,
    pub opponent_id: String,
    pub opponent_gone: bool,
    pub claim_at: Option<f64>,
    pub draw_offer: Offer,
    pub takeback_offer: Offer,
    pub first_move_by: Option<f64>,
    pub berserked: bool,
    pub chat: Vec<ChatEntry>,
    /// How many lines the stream has brought to each room, ever: a chat load keeps those heard
    /// after it was asked for, which Lichess's answer may lack.
    #[serde(skip)]
    pub chat_heard: ChatHeard,
    /// The lines a chat load's answer held that the stream had yet to bring, in order: the stream
    /// brings each later, which is then not shown again.
    #[serde(skip)]
    pub chat_ahead: Vec<ChatEntry>,
    pub last_game: Option<FinishedGame>,
    pub state_epoch: f64,
    pub shown_game: String,
    pub generation: f64,
    /// The app's own check for a game in progress is out: from `checking` to `checked`.
    #[serde(skip)]
    pub checking: bool,
    /// The game asked for while that check was out, opened once it answers (`checked`).
    #[serde(skip)]
    pub opening: Option<Left>,
}

/// A line of a game's chat: who said it, what, and in which room.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct ChatEntry {
    pub user: Option<String>,
    pub text: Option<String>,
    pub room: ChatRoom,
}

impl ChatEntry {
    /// Said by the players, not the spectators.
    pub fn players(&self) -> bool {
        self.room == ChatRoom::Player
    }
}

/// How many lines the stream has added to each chat room, and the last line it brought there.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ChatHeard {
    pub players: u64,
    pub spectators: u64,
    pub last: [Option<ChatEntry>; 2],
}

impl ChatHeard {
    /// The count of `room`.
    pub(crate) fn of(&self, room: ChatRoom) -> u64 {
        match room {
            ChatRoom::Player => self.players,
            ChatRoom::Spectator => self.spectators,
        }
    }

    /// The last line the stream brought to `room`.
    pub(crate) fn last(&self, room: ChatRoom) -> Option<&ChatEntry> {
        self.last[usize::from(room == ChatRoom::Spectator)].as_ref()
    }

    /// The stream brought `line`, added to the chat shown when `added`.
    pub(crate) fn heard(&mut self, line: &ChatEntry, added: bool) {
        if added {
            match line.room {
                ChatRoom::Player => self.players += 1,
                ChatRoom::Spectator => self.spectators += 1,
            }
        }
        self.last[usize::from(line.room == ChatRoom::Spectator)] = Some(line.clone());
    }
}

/// What the host read at the moment of a transition.
#[derive(Debug, Clone, Default, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Ctx {
    pub now: f64,
    pub active_account: String,
    pub chat_enabled: bool,
}

/// One effect for the driver, in order; `warn` and `failed` take the cause the driver caught.
#[derive(Debug, Clone, PartialEq, Serialize, schemars::JsonSchema)]
#[serde(tag = "effect", rename_all = "camelCase")]
pub enum Effect {
    Warn {
        message: &'static str,
    },
    Notify {
        kind: NotificationKind,
        title: Said,
        body: Said,
    },
    Moved {
        san: Option<String>,
    },
    ResetView,
    ConnectionChanged,
    MoveAcknowledged {
        ms: f64,
    },
    Failed,
    ClockPause,
    ClockSet {
        white: f64,
        black: f64,
        #[serde(skip_serializing_if = "Option::is_none")]
        ticking: Option<&'static str>,
        #[serde(skip_serializing_if = "Option::is_none")]
        initial_seconds: Option<f64>,
    },
    LoadChat {
        id: String,
    },
}

/// A network call the driver makes with the core, then reports back with `settle`.
#[derive(Debug, Clone, PartialEq)]
pub enum Call {
    /// A seek or challenge with these options.
    StartOnline(OnlineOptions),
    CancelOnline,
    ResumeOnline,
    OpenGame {
        account: String,
        id: String,
    },
    PlayOnline {
        id: String,
        uci: String,
    },
    OnlineAction {
        id: String,
        action: OnlineAction,
    },
    OnlineChat {
        id: String,
    },
}

/// The game a real-time seek left: a correspondence game being played, to go back to.
#[derive(Debug, Clone, PartialEq, Serialize, schemars::JsonSchema)]
pub struct Left {
    pub id: String,
    pub account: String,
}

/// What a call `begin` made needs to settle its reply. `generation` is the request's: a newer
/// request supersedes it.
#[derive(Debug, Clone, PartialEq, Serialize, schemars::JsonSchema)]
#[serde(tag = "op", rename_all = "camelCase")]
pub enum Pending {
    Start {
        generation: f64,
        correspondence: bool,
        previous: GamePhase,
        #[serde(skip_serializing_if = "Option::is_none")]
        left: Option<Left>,
    },
    Stop,
    Reconnect {
        generation: f64,
    },
    Open {
        generation: f64,
        account: String,
        id: String,
    },
    Move {
        generation: f64,
        id: String,
        epoch: f64,
        sent: f64,
    },
    Action {
        generation: f64,
        id: String,
        epoch: f64,
        action: OnlineAction,
    },
    Chat {
        id: String,
        /// The lines heard when it was asked for (`Model::chat_heard`).
        #[serde(skip)]
        heard: ChatHeard,
    },
}

/// A network-backed operation the host asks for.
#[derive(Debug, Clone, PartialEq)]
pub enum Op {
    /// A seek or challenge with these options.
    Start(OnlineOptions),
    Stop,
    Reconnect,
    Open {
        account: String,
        id: String,
    },
    Move(String),
    Action(OnlineAction),
    Chat(String),
}

crate::wire_enum!(#[doc = "An action the player can take in an online game, such as resigning, aborting, offering or declining a takeback or draw, claiming a result, going berserk, or giving the opponent 15 seconds."] OnlineAction, ONLINE_ACTIONS refused crate::said::CHECK_INVALID_GAME_ACTION {
    Resign = "resign",
    Abort = "abort",
    Takeback = "takeback",
    DeclineTakeback = "declineTakeback",
    OfferDraw = "offerDraw",
    AcceptDraw = "acceptDraw",
    DeclineDraw = "declineDraw",
    ClaimVictory = "claimVictory",
    ClaimDraw = "claimDraw",
    Berserk = "berserk",
    AddTime = "addTime",
});

/// The core's reply to a call: what the rules read of its answer, or a failure whose cause the
/// driver keeps.
#[derive(Debug, Clone, PartialEq)]
pub enum Reply {
    Failed,
    /// A call whose answer the rules do not read.
    Done,
    /// A seek or challenge began; a challenge has an address to wait at.
    Started {
        challenge: bool,
    },
    /// Lichess's game in progress, if it has one.
    Resumed(Option<Resumed>),
    Chat(Vec<ChatEntry>),
}

/// The game in progress `resumeOnline` put back on the board, and its account.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
pub struct Resumed {
    pub id: String,
    pub account: String,
}

/// What a transition returns to its driver; the state changed in place.
#[derive(Debug, Default, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Outcome {
    pub effects: Vec<Effect>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ret: Option<bool>,
    #[serde(skip)]
    pub call: Option<Call>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pending: Option<Pending>,
    /// The call's failure is the operation's: the host reports its cause.
    pub rethrow: bool,
}

/// The board's view of the state.
#[derive(Debug, Clone, PartialEq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct View {
    /// The live position.
    pub position: Setup,
    /// The SAN of each move played.
    pub history: Vec<String>,
    /// Moves this side has made.
    pub own_moves: usize,
    pub correspondence: bool,
    /// The challenge that starts a rematch of the last game.
    pub rematch: Option<Rematch>,
}

/// The challenge that starts a rematch of a finished game: its opponent and clock, colours
/// swapped. A set-up position is sent only for standard rules.
#[derive(Debug, Clone, PartialEq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Rematch {
    pub target: String,
    pub account: String,
    #[serde(with = "color::by_name")]
    #[schemars(with = "color::ColorName")]
    pub color: Color,
    pub rated: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub minutes: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub increment: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub days: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub variant: Option<Variant>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fen: Option<String>,
}

/// A replay of the moves: the position they reach and the SAN of each move played.
pub(crate) struct Replayed {
    pub setup: Setup,
    pub played: Vec<String>,
}

/// One transition: the state it changes, its effects so far, and what the host read.
pub struct Run<'a> {
    pub m: &'a mut Model,
    pub fx: Vec<Effect>,
    pub ctx: &'a Ctx,
}

impl<'a> Run<'a> {
    pub fn new(m: &'a mut Model, ctx: &'a Ctx) -> Run<'a> {
        Run {
            m,
            fx: Vec::new(),
            ctx,
        }
    }

    pub(crate) fn effect(&mut self, effect: Effect) {
        self.fx.push(effect);
    }

    pub(crate) fn warn(&mut self, message: &'static str) {
        self.fx.push(Effect::Warn { message });
    }

    pub(crate) fn notify(&mut self, kind: NotificationKind, title: Said, body: Said) {
        self.fx.push(Effect::Notify { kind, title, body });
    }

    pub(crate) fn clock_pause(&mut self) {
        self.fx.push(Effect::ClockPause);
    }

    /// A new request supersedes every earlier one.
    pub(crate) fn next_generation(&mut self) -> f64 {
        self.m.generation += 1.0;
        self.m.generation
    }

    /// The effects so far, and nothing more.
    pub fn done(self) -> Outcome {
        Outcome {
            effects: self.fx,
            ..Outcome::default()
        }
    }

    /// The operation's answer.
    pub(crate) fn answer(self, ret: bool) -> Outcome {
        Outcome {
            ret: Some(ret),
            ..self.done()
        }
    }

    /// The call to make, and what settles its reply.
    pub(crate) fn call(self, call: Call, pending: Pending) -> Outcome {
        Outcome {
            call: Some(call),
            pending: Some(pending),
            ..self.done()
        }
    }

    /// The call failed, and the host reports why.
    pub(crate) fn rethrow(self) -> Outcome {
        Outcome {
            rethrow: true,
            ..self.done()
        }
    }
}

impl Model {
    /// The position the moves reach and the SAN of each move played. An illegal setup falls back
    /// to the standard start with no history.
    pub(crate) fn replayed(&self) -> Replayed {
        let setup = &self.online_setup;
        match replay_setup(setup.variant, &setup.fen, &self.online_moves) {
            None => Replayed {
                setup: Setup::standard(),
                played: Vec::new(),
            },
            Some(replay) => {
                // Without a move the position is the setup as given, not its normalized FEN.
                let fen = if replay.played.is_empty() {
                    setup.fen.clone()
                } else {
                    replay.fen
                };
                Replayed {
                    setup: Setup {
                        variant: setup.variant,
                        fen,
                    },
                    played: replay.played.into_iter().map(|m| m.san).collect(),
                }
            }
        }
    }

    /// Whose turn the position reached by the moves is.
    pub(crate) fn turn(&self) -> Color {
        // `replayed()` without its SAN and FEN: only the side to move is wanted.
        let setup = &self.online_setup;
        match crate::replay::replay_setup_turn(setup.variant, &setup.fen, &self.online_moves) {
            None => crate::rules::fen_turn(&Setup::standard().fen),
            // Without a move the position is the setup as given.
            Some((0, _)) => crate::rules::fen_turn(&setup.fen),
            Some((_, turn)) => turn,
        }
    }

    /// Moves this side has made so far.
    pub fn own_moves(&self) -> usize {
        let white_first = crate::rules::fen_turn(&self.online_setup.fen).is_white();
        let mine = usize::from(self.online_color == Color::Black);
        self.online_moves
            .iter()
            .enumerate()
            .filter(|(i, _)| (if white_first { i % 2 } else { (i + 1) % 2 }) == mine)
            .count()
    }

    /// A correspondence game: days per move, or a speed Lichess names so.
    pub fn correspondence(&self) -> bool {
        self.online_speed
            .as_ref()
            .is_some_and(|speed| *speed == Speed::Correspondence)
            || self.online_days_per_turn.is_some()
    }

    /// The challenge that starts a rematch of the last game, colours swapped.
    pub(crate) fn rematch(&self) -> Option<Rematch> {
        let game = self.last_game.as_ref()?;
        let variant = (!game.setup.variant.is_standard()).then_some(game.setup.variant);
        Some(Rematch {
            target: game.opponent.clone(),
            account: game.account.clone(),
            color: !game.color,
            rated: game.rated,
            minutes: game.minutes,
            increment: game.increment,
            days: game.days,
            variant,
            fen: (variant.is_none() && game.setup.fen != INITIAL_FEN)
                .then(|| game.setup.fen.clone()),
        })
    }

    /// A board with no game.
    pub fn idle() -> Model {
        Model {
            online_phase: GamePhase::Idle,
            online_id: String::new(),
            online_account: String::new(),
            online_connection: None,
            online_moves: Vec::new(),
            online_color: Color::White,
            online_opponent: crate::said::OPPONENT,
            online_opponent_rating: None,
            online_rating: None,
            online_status: None,
            online_result: None,
            online_initial: 0.0,
            online_game_rated: false,
            online_setup: Setup::standard(),
            online_unsupported: String::new(),
            online_speed: None,
            online_clock_config: None,
            online_days_per_turn: None,
            online_tournament: String::new(),
            opponent_id: String::new(),
            opponent_gone: false,
            claim_at: None,
            draw_offer: Offer::None,
            takeback_offer: Offer::None,
            first_move_by: None,
            berserked: false,
            chat: Vec::new(),
            chat_heard: ChatHeard::default(),
            chat_ahead: Vec::new(),
            last_game: None,
            state_epoch: -1.0,
            shown_game: String::new(),
            generation: 0.0,
            checking: false,
            opening: None,
        }
    }
}

//! Everything the core reports without being asked: one `CoreEvent` per kind, crossing as its
//! name and its JSON payload (`docs/shared-core.md`, "Frames"). Each line names the type its
//! payload holds.

use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;

use kchess_domain::online_game::server::ServerEvent;

use crate::types::*;

/// What an event holds: its contract type, read from and written to the JSON it crosses as.
pub(crate) trait EventPayload: Serialize + DeserializeOwned {
    fn into_json(self) -> serde_json::Result<Value> {
        serde_json::to_value(self)
    }

    fn from_json(payload: Value) -> serde_json::Result<Self> {
        serde_json::from_value(payload)
    }
}

impl EventPayload for () {}
impl EventPayload for ServerEvent {}
impl EventPayload for String {}
impl EventPayload for OnlineConnection {}
impl EventPayload for Assistance {}
impl EventPayload for PuzzleDbProgress {}
impl EventPayload for GameDbProgress {}
impl EventPayload for TablebaseProgress {}
impl EventPayload for crate::voice::Progress {}
impl EventPayload for AnalysisUpdate {}
impl EventPayload for Box<ReviewUpdate> {}
impl EventPayload for ReviewStatus {}
impl EventPayload for Vec<ChallengeInfo> {}
impl EventPayload for LobbyState {}
impl EventPayload for WatchState {}
impl EventPayload for Box<WatchFrame> {}
impl EventPayload for BroadcastUpdate {}
impl EventPayload for GamesUpdate {}
impl EventPayload for BroadcastRoundStarted {}
impl EventPayload for FollowedGameStarted {}
impl EventPayload for Box<ChallengeInfo> {}
impl EventPayload for CoreSettings {}
impl EventPayload for ProfileChange {}
impl EventPayload for AlertOwner {}
impl EventPayload for crate::host::HostAsk {}

macro_rules! core_events {
    ($(
        $(#[doc = $doc:literal])*
        $variant:ident = $name:literal ($payload:ty),
    )*) => {
        /// A core event: its kind and its payload.
        #[derive(Clone, Debug, PartialEq)]
        pub enum CoreEvent {
            $(
                $(#[doc = $doc])*
                #[doc = concat!("`", $name, "`.")]
                $variant($payload),
            )*
        }

        impl CoreEvent {
            /// Every event's name, in declaration order.
            pub const NAMES: &'static [&'static str] = &[$($name),*];

            /// The name it crosses with.
            pub fn name(&self) -> &'static str {
                match self {
                    $(CoreEvent::$variant(_) => $name,)*
                }
            }

            /// The JSON it crosses with, or why its payload could not be written as JSON.
            pub fn into_payload(self) -> serde_json::Result<Value> {
                match self {
                    $(CoreEvent::$variant(payload) => payload.into_json(),)*
                }
            }

            /// Each event's payload as JSON Schema, in declaration order: the wire schema's
            /// events (`crate::wire`), its types' schemas left in `generator`.
            #[doc(hidden)]
            pub fn payload_schemas(
                generator: &mut schemars::SchemaGenerator,
            ) -> Vec<(&'static str, schemars::Schema)> {
                vec![$(($name, generator.subschema_for::<$payload>()),)*]
            }

            /// The event a name and a payload make; `None` for a name no event has, or for a
            /// payload that is not its event's shape.
            pub fn from_wire(name: &str, payload: Value) -> Option<CoreEvent> {
                Some(match name {
                    $($name => CoreEvent::$variant(EventPayload::from_json(payload).ok()?),)*
                    _ => return None,
                })
            }
        }
    };
}

core_events! {
    OnlineState = "online:state" (OnlineConnection),
    /// A Lichess stream event the core read, as the online game reads it.
    OnlineEvent = "online:event" (ServerEvent),
    OnlineError = "online:error" (String),
    /// The engine, review and explorer help the core lends, whenever it changes.
    Assistance = "online:assistance" (Assistance),
    PuzzleDbProgress = "puzzledb:progress" (PuzzleDbProgress),
    GameDbProgress = "gamedb:progress" (GameDbProgress),
    VoiceModelProgress = "voicemodel:progress" (crate::voice::Progress),
    TablebaseProgress = "tablebase:progress" (TablebaseProgress),
    /// To the window that started the analysis.
    Analysis = "engine:analysis" (AnalysisUpdate),
    ReviewUpdate = "review:update" (Box<ReviewUpdate>),
    ReviewStatus = "review:status" (ReviewStatus),
    ChallengesUpdate = "challenges:update" (Vec<ChallengeInfo>),
    OnlineLobby = "online:lobby" (LobbyState),
    OngoingChanged = "online:ongoing-changed" (()),
    /// To the window that watches.
    WatchState = "watch:state" (WatchState),
    WatchFrame = "watch:frame" (Box<WatchFrame>),
    WatchBroadcast = "watch:broadcast" (BroadcastUpdate),
    /// The games a games stream knows now (`watchPlayersGames`, `watchGames`).
    WatchGames = "watch:games" (GamesUpdate),
    /// A broadcast round the player asked to be alerted to went live (`broadcastAlerts`), told
    /// once; frontends decide how to alert.
    BroadcastRoundStarted = "broadcast:round-started" (BroadcastRoundStarted),
    /// A player on the Following list started a game (`notifyFollowing`), told once; frontends
    /// decide how to alert.
    FollowedGameStarted = "following:game-started" (FollowedGameStarted),
    /// A challenge that was not pending before; frontends decide how to alert.
    ChallengeReceived = "challenge:received" (Box<ChallengeInfo>),
    SettingsSaved = "settings:saved" (CoreSettings),
    /// Another window (or this one) changed part of the profile; refetch what is shown.
    ProfileChanged = "profile:changed" (ProfileChange),
    /// Which window raises system notifications now; the others stay quiet.
    AlertsOwner = "alerts:owner" (AlertOwner),
    /// The core asks its host for a capability (`crate::host`); answered with `host.reply`.
    HostRequest = "host:request" (crate::host::HostAsk),
}

impl CoreEvent {
    /// A progress update a slow client may miss: the next one carries the whole state.
    pub fn coalesced(&self) -> bool {
        matches!(
            self,
            CoreEvent::Analysis(_)
                | CoreEvent::WatchFrame(_)
                | CoreEvent::PuzzleDbProgress(_)
                | CoreEvent::GameDbProgress(_)
                | CoreEvent::VoiceModelProgress(_)
                | CoreEvent::TablebaseProgress(_)
        ) && !self.is_terminal()
    }

    /// The last update of a progress event: no later one follows to carry the state. The voice
    /// model's download has none: its method's answer ends it.
    pub(crate) fn is_terminal(&self) -> bool {
        match self {
            CoreEvent::Analysis(update) => update.done,
            CoreEvent::PuzzleDbProgress(progress) => progress.phase.is_terminal(),
            CoreEvent::GameDbProgress(progress) => progress.phase.is_terminal(),
            CoreEvent::TablebaseProgress(progress) => progress.phase.is_terminal(),
            _ => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{CoreEvent, ServerEvent};
    use crate::types::*;
    use kchess_domain::color::Color;
    use serde_json::json;

    fn analysis(done: bool) -> CoreEvent {
        CoreEvent::Analysis(AnalysisUpdate {
            id: 1,
            fen: "8/8/8/8/8/8/8/8 w - - 0 1".into(),
            depth: 10.,
            nps: None,
            lines: Vec::new(),
            done,
            context: String::new(),
            client_id: None,
            reason: None,
            engine: "stockfish".into(),
            error: None,
        })
    }

    fn puzzle_db(phase: PuzzleDbPhase) -> CoreEvent {
        CoreEvent::PuzzleDbProgress(PuzzleDbProgress {
            phase,
            received: 0,
            kept: 0,
            total: None,
            message: None,
        })
    }

    /// `event` crosses as `expected`, and reading those bytes back gives the event again.
    fn crosses_as(event: CoreEvent, expected: &str) {
        let name = event.name();
        let payload = event.clone().into_payload().unwrap();
        assert_eq!(serde_json::to_string(&payload).unwrap(), sorted(expected));
        assert_eq!(CoreEvent::from_wire(name, payload), Some(event));
    }

    /// The JSON text with its keys in the order a `Value` keeps them.
    fn sorted(text: &str) -> String {
        let value: serde_json::Value = serde_json::from_str(text).unwrap();
        serde_json::to_string(&value).unwrap()
    }

    fn player(name: &str, title: Option<&str>, rating: Option<f64>) -> WatchPlayer {
        WatchPlayer {
            name: name.into(),
            title: title.map(Into::into),
            rating,
        }
    }

    #[test]
    fn only_a_progress_update_before_the_last_is_coalesced() {
        assert!(analysis(false).coalesced());
        let last = analysis(true);
        assert!(last.is_terminal() && !last.coalesced());
        assert!(puzzle_db(PuzzleDbPhase::Downloading).coalesced());
        assert!(puzzle_db(PuzzleDbPhase::Importing).coalesced());
        for phase in [
            PuzzleDbPhase::Done,
            PuzzleDbPhase::Cancelled,
            PuzzleDbPhase::Failed,
        ] {
            assert!(puzzle_db(phase).is_terminal());
            assert!(!puzzle_db(phase).coalesced());
        }
        let frame: WatchFrame = serde_json::from_str(
            r#"{"session":1,"source":"game","gameId":"g","white":{"name":"A"},"black":{"name":"B"},"orientation":"white","fen":"f","variant":"standard","finished":false}"#,
        )
        .unwrap();
        assert!(CoreEvent::WatchFrame(Box::new(frame)).coalesced());
        assert!(
            CoreEvent::VoiceModelProgress(crate::voice::Progress {
                phase: crate::voice::Phase::Checking,
                received: 0,
                total: None,
            })
            .coalesced()
        );
        assert!(!CoreEvent::OngoingChanged(()).coalesced());
    }
}

//! What the board and the pages know of the live Lichess game the app plays
//! (`kchess_page_online::state`): whether engine help may show, and whether a game holds the
//! connection. The app keeps it up to date; a page reads it, or observes it to stop its engine
//! as a game starts, and asks again what the core refused while help was held back (`Refused`).
//! Where a failed check for a game in progress holds help back, a page offers Check again
//! (`check_again_button`), which the app's game answers (`CheckAgain`).

use gpui_kit::component::Sizable as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::{App, AppContext as _, Context, Entity, EventEmitter, Global, Subscription};
use kchess_contracts::{CoreError, ErrorKind};
use kchess_ui::text;

/// Why engine help is held back now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pause {
    /// Lichess is being asked for a game in progress.
    Checking,
    /// Lichess could not be asked, or did not answer: offered again (`check_again_button`).
    Unverified,
    /// A live game is being played, looked for, or not yet seen to end.
    LiveGame,
    /// An account is in a Lichess arena and not paused: a game may start any moment.
    Arena,
}

impl Pause {
    pub fn text(self) -> &'static str {
        match self {
            Pause::Checking => text::board::CHECKING_LICHESS_FOR_A_GAME_IN.as_str(),
            Pause::Unverified => text::board::COULD_NOT_CHECK_LICHESS_FOR_A.as_str(),
            Pause::LiveGame => text::board::PAUSED_DURING_YOUR_LICHESS_GAME.as_str(),
            Pause::Arena => text::board::PAUSED_WHILE_YOU_ARE_IN_A_LICHESS.as_str(),
        }
    }
}

pub struct LiveGame {
    pause: Option<Pause>,
    busy_with_game: bool,
}

/// Check again was asked for: the app's game asks Lichess again for a game in progress.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CheckAgain;

impl EventEmitter<CheckAgain> for LiveGame {}

impl LiveGame {
    /// The engine may help: no live game, and none still being looked for.
    pub fn assistance_allowed(&self) -> bool {
        self.pause.is_none()
    }

    /// Why engine help is held back, if it is.
    pub fn pause(&self) -> Option<Pause> {
        self.pause
    }

    /// A game of the account's is using the connection.
    pub fn busy_with_game(&self) -> bool {
        self.busy_with_game
    }

    /// The live game's state now: why help is held back (`None` while it is lent) and whether a
    /// game holds the connection. Observers hear only of a change.
    pub fn set(&mut self, pause: Option<Pause>, busy_with_game: bool, cx: &mut Context<Self>) {
        if (self.pause, self.busy_with_game) != (pause, busy_with_game) {
            self.pause = pause;
            self.busy_with_game = busy_with_game;
            cx.notify();
        }
    }
}

/// The Check again link shown where a failed check holds engine help back.
pub fn check_again_button(id: &'static str) -> Button {
    Button::new(id)
        .link()
        .small()
        .label(text::board::CHECK_AGAIN)
        .on_click(|_, _, cx| check_again(cx))
}

/// Ask the app's game to check Lichess again for a game in progress (`CheckAgain`).
pub(crate) fn check_again(cx: &mut App) {
    if let Some(LiveGameHandle(live)) = cx.try_global::<LiveGameHandle>().cloned() {
        live.update(cx, |_, cx| cx.emit(CheckAgain));
    }
}

/// How views reach it: `cx.global::<LiveGameHandle>().0`, or `handle(cx)`.
#[derive(Clone)]
pub struct LiveGameHandle(pub Entity<LiveGame>);

impl Global for LiveGameHandle {}

pub fn handle(cx: &App) -> Entity<LiveGame> {
    cx.global::<LiveGameHandle>().0.clone()
}

/// No help until the app's game has checked Lichess for a game in progress, as it starts.
pub fn init(cx: &mut App) {
    let live = cx.new(|_| LiveGame {
        pause: Some(Pause::Checking),
        busy_with_game: false,
    });
    cx.set_global(LiveGameHandle(live));
}

/// Whether a page's latest request was refused while help was held back (`ErrorKind::Withheld`),
/// so it is asked again once help is lent. A page opened as the app starts asks before Lichess has
/// answered whether a game is in progress: the Database page kept that refusal until a filter
/// changed (2026-11-25).
#[derive(Debug, Default)]
pub struct Refused {
    /// The latest request was refused while help was held back.
    withheld: bool,
    /// The latest request is the one made again as its refusal came back after help was lent:
    /// refused too, it waits for help to change rather than asking at once again.
    made_again: bool,
}

impl Refused {
    /// Watches help for the view whose `Refused` `slot` finds: once lent, a refused request is
    /// made again by `again`. Told by the refusal, not by seeing help switch off and on: both can
    /// land in one notification, or while the request is still on its way. Kept with the view's
    /// subscriptions.
    pub fn watch<V: 'static>(
        cx: &mut Context<V>,
        slot: fn(&mut V) -> &mut Refused,
        again: fn(&mut V, &mut Context<V>),
    ) -> Subscription {
        cx.observe(&handle(cx), move |view, live, cx| {
            if live.read(cx).assistance_allowed() && slot(view).withheld {
                again(view, cx);
            }
        })
    }

    /// A request goes out, or none will: an earlier refusal no longer counts.
    pub fn asking(&mut self) {
        self.withheld = false;
        self.made_again = false;
    }

    /// The latest request's answer. Refused while help was held back, it is asked again once help
    /// is lent; if help is lent already (lent while the refusal was on its way, so no change of
    /// help is left to answer it), at once, but only once. Asked after this update, as `again`
    /// may replace the task that answered.
    pub fn answered<V: 'static, T>(
        &mut self,
        answer: &Result<T, CoreError>,
        slot: fn(&mut V) -> &mut Refused,
        again: fn(&mut V, &mut Context<V>),
        cx: &mut Context<V>,
    ) {
        self.withheld = matches!(answer, Err(cause) if cause.kind == Some(ErrorKind::Withheld));
        let lent = handle(cx).read(cx).assistance_allowed();
        if !self.withheld || !lent || self.made_again {
            return;
        }
        let view = cx.entity().downgrade();
        cx.defer(move |cx| {
            // Closed meanwhile, the view has nothing to ask.
            view.update(cx, |view, cx| {
                if slot(view).withheld {
                    again(view, cx);
                    slot(view).made_again = true;
                }
            })
            .ok();
        });
    }
}

#[cfg(test)]
mod tests {

    use super::Refused;
    use gpui_kit::{AppContext as _, Context, Subscription};
    use kchess_contracts::{CoreError, ErrorKind};

    /// A page whose requests count how often they were made.
    struct Page {
        refused: Refused,
        asked: usize,
        _watch: Subscription,
    }

    fn ask(page: &mut Page, _: &mut Context<Page>) {
        page.refused.asking();
        page.asked += 1;
    }

    fn page(cx: &mut gpui_kit::TestAppContext) -> gpui_kit::Entity<Page> {
        cx.update(super::init);
        cx.new(|cx| Page {
            refused: Refused::default(),
            asked: 0,
            _watch: Refused::watch(cx, |page| &mut page.refused, ask),
        })
    }

    fn answer(
        page: &gpui_kit::Entity<Page>,
        answer: Result<(), CoreError>,
        cx: &mut gpui_kit::TestAppContext,
    ) {
        page.update(cx, |page, cx| {
            page.refused
                .answered(&answer, |page| &mut page.refused, ask, cx)
        });
        cx.run_until_parked();
    }

    fn lend(lent: bool, cx: &mut gpui_kit::TestAppContext) {
        cx.update(|cx| {
            super::handle(cx).update(cx, |live, cx| {
                live.set((!lent).then_some(super::Pause::LiveGame), false, cx)
            })
        });
        cx.run_until_parked();
    }

    fn withheld() -> Result<(), CoreError> {
        Err(
            CoreError::new(kchess_contracts::said::Said::data("Held back."))
                .with_kind(ErrorKind::Withheld),
        )
    }

    fn asked(page: &gpui_kit::Entity<Page>, cx: &mut gpui_kit::TestAppContext) -> usize {
        page.read_with(cx, |page, _| page.asked)
    }

    /// 2026-11-25: the Database page, opened as the app started, was refused its games before
    /// Lichess had answered whether a game was in progress, and kept the refusal once help was
    /// lent. Refused while help is held back, a request is made again as help is lent.
    #[gpui_kit::test]
    fn a_refusal_is_asked_again_once_help_is_lent(cx: &mut gpui_kit::TestAppContext) {
        let page = page(cx);
        answer(&page, withheld(), cx);
        assert_eq!(asked(&page, cx), 0, "help is still held back");
        lend(true, cx);
        assert_eq!(asked(&page, cx), 1);
        answer(&page, Ok(()), cx);
        lend(false, cx);
        lend(true, cx);
        assert_eq!(asked(&page, cx), 1, "an answer is not asked again");
    }
}

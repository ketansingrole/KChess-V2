use gpui_kit::component::Sizable as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::{App, AppContext as _, Context, Entity, EventEmitter, Global, Subscription};
use kchess_contracts::{CoreError, ErrorKind};
use kchess_ui::text;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pause {
    Checking,
    Unverified,
    LiveGame,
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CheckAgain;

impl EventEmitter<CheckAgain> for LiveGame {}

impl LiveGame {
    pub fn assistance_allowed(&self) -> bool {
        self.pause.is_none()
    }

    pub fn pause(&self) -> Option<Pause> {
        self.pause
    }

    pub fn busy_with_game(&self) -> bool {
        self.busy_with_game
    }

    pub fn set(&mut self, pause: Option<Pause>, busy_with_game: bool, cx: &mut Context<Self>) {
        if (self.pause, self.busy_with_game) != (pause, busy_with_game) {
            self.pause = pause;
            self.busy_with_game = busy_with_game;
            cx.notify();
        }
    }
}

pub fn check_again_button(id: &'static str) -> Button {
    Button::new(id)
        .link()
        .small()
        .label(text::board::CHECK_AGAIN)
        .on_click(|_, _, cx| check_again(cx))
}

pub(crate) fn check_again(cx: &mut App) {
    if let Some(LiveGameHandle(live)) = cx.try_global::<LiveGameHandle>().cloned() {
        live.update(cx, |_, cx| cx.emit(CheckAgain));
    }
}

#[derive(Clone)]
pub struct LiveGameHandle(pub Entity<LiveGame>);

impl Global for LiveGameHandle {}

pub fn handle(cx: &App) -> Entity<LiveGame> {
    cx.global::<LiveGameHandle>().0.clone()
}

pub fn init(cx: &mut App) {
    let live = cx.new(|_| LiveGame {
        pause: Some(Pause::Checking),
        busy_with_game: false,
    });
    cx.set_global(LiveGameHandle(live));
}

#[derive(Debug, Default)]
pub struct Refused {
    withheld: bool,
    made_again: bool,
}

impl Refused {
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

    pub fn asking(&mut self) {
        self.withheld = false;
        self.made_again = false;
    }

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

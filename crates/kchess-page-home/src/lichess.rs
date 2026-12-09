//! Home → Your Lichess activity: the account's games and ratings, its rating history by mode and range, and
//! its latest synced games. What was saved last time shows at once; Lichess's answer follows.
//!
//! A Chess.com player's card is the same, built from the games synced here: Chess.com keeps no
//! profile KChess asks for.

use crate::loading::{Loading, failure};
use crate::widgets::KeyboardFocus as _;
use gpui_kit::component::button::Button;
use gpui_kit::component::{Disableable as _, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use kchess_contracts::check::{GameAccount, Username};
use kchess_contracts::types::{
    GameLibraryOverview, GamePage, GamePageQuery, InsightsQuery, LichessGame, LichessUser,
    RatingSeries, UserPerf,
};
use kchess_contracts::{CoreError, calls};
use kchess_ui::space;
use kchess_ui::theme::font;

use crate::core::AppCore;
use crate::rating_history::RatingHistory;
use crate::theme::{Palette, radii};
use crate::widgets;
use crate::widgets::Pressable as _;
use kchess_ui::icon;
use kchess_ui_board::game_rows::{RowDetail, game_row};
use kchess_ui_nav::link::Link;

/// Synced games shown.
const RECENT: u64 = 6;

/// Under a chart drawn from games, as each source has them.
const LICHESS_HINT: &str =
    "Built from your synced rated games. Lichess has no rating history for this account.";
const CHESSCOM_HINT: &str = "Built from your synced rated games.";

/// Where the account's games come from.
#[derive(Clone, Debug, PartialEq)]
enum Source {
    Lichess,
    /// A Chess.com player, by name: the ratings are the synced games'.
    Chesscom(String),
}

impl Source {
    /// The source of a game account (`name@chess.com` is a Chess.com player's).
    fn of(account: &str) -> Source {
        match kchess_domain::chesscom::username_of(account) {
            Some(name) => Source::Chesscom(name.to_string()),
            None => Source::Lichess,
        }
    }

    fn heading(&self) -> &'static str {
        match self {
            Source::Lichess => "Lichess",
            Source::Chesscom(_) => "Chess.com",
        }
    }

    fn games_hint(&self) -> &'static str {
        match self {
            Source::Lichess => LICHESS_HINT,
            Source::Chesscom(_) => CHESSCOM_HINT,
        }
    }

    /// Download the account's new games.
    fn sync(&self, account: &str, window: &mut Window, cx: &mut App) {
        let (source, account) = (self.clone(), account.to_string());
        crate::accounts::handle(cx).update(cx, |accounts, cx| match source {
            Source::Lichess => accounts.sync(Some(account), window, cx),
            Source::Chesscom(name) => accounts.sync_chesscom(Some(name), window, cx),
        })
    }
}

pub struct LichessActivity {
    account: String,
    source: Source,
    profile: LichessUser,
    history: Entity<RatingHistory>,
    /// `gameLibraryOverview`: wins, losses and draws by account.
    overview: Option<GameLibraryOverview>,
    recent: Vec<LichessGame>,
    /// The read of what is kept here: an empty list means none only once it has answered, and
    /// its failure shows in place of the games. The profile's answer counts while it is current.
    games: Loading,
    /// A sync ran when the accounts last changed: its end brings the new games.
    syncing: bool,
    _accounts: Subscription,
}

impl LichessActivity {
    pub(crate) fn new(window: &mut Window, cx: &mut Context<Self>) -> LichessActivity {
        let accounts = crate::accounts::handle(cx);
        let _accounts = cx.observe(&accounts, |this, accounts, cx| {
            let syncing = accounts.read(cx).working();
            if std::mem::replace(&mut this.syncing, syncing) && !syncing && !this.account.is_empty()
            {
                let account = this.account.clone();
                this.load(&account, cx);
            }
        });
        LichessActivity {
            account: String::new(),
            source: Source::Lichess,
            profile: LichessUser::default(),
            history: cx
                .new(|cx| RatingHistory::new(LICHESS_HINT, window, cx).without_mode_picker()),
            overview: None,
            recent: Vec::new(),
            games: Loading::default(),
            syncing: accounts.read(cx).working(),
            _accounts,
        }
    }

    /// "No synced games yet": only once the saved games are known to be none, not while they load.
    pub(crate) fn shows_empty(&self) -> bool {
        !self.account.is_empty()
            && !self.games.busy()
            && self.games.error().is_none()
            && self.recent.is_empty()
    }

    /// Forget the account shown before `account`: its profile, ratings and recent games.
    fn switch_account(&mut self, account: &str, cx: &mut Context<Self>) {
        self.account = account.to_string();
        self.source = Source::of(account);
        self.profile = LichessUser::default();
        let hint = self.source.games_hint();
        self.history.update(cx, |history, cx| {
            history.set_games_hint(hint, cx);
            history.set(Vec::new(), Vec::new(), cx)
        });
        self.recent.clear();
    }

    /// Show `account`, or read its profile and game history again.
    pub(crate) fn load(&mut self, account: &str, cx: &mut Context<Self>) {
        if self.account != account {
            self.switch_account(account, cx);
        }
        let turn = self.games.start();
        let core = cx.global::<AppCore>().clone();
        let overview = core.lookup(calls::GameLibraryOverview {});
        let recent = core.lookup(calls::GamePage {
            query: GamePageQuery {
                account: Some(account.to_string()),
                offset: 0,
                limit: RECENT,
                ..GamePageQuery::default()
            },
        });
        let fallback = core.lookup(calls::GameRatingHistory {
            account: GameAccount(account.to_string()),
        });
        if let Source::Chesscom(_) = self.source {
            // No profile to ask for: each speed's games come from the synced games' report.
            let speeds = core.lookup(calls::Insights {
                query: InsightsQuery {
                    account: account.to_string(),
                    speed: None,
                    rated: None,
                    days: None,
                    variant: None,
                },
            });
            let task = cx.spawn(async move |this, cx| {
                let (overview, recent, fallback, speeds) =
                    (overview.await, recent.await, fallback.await, speeds.await);
                this.update(cx, |this, cx| {
                    if !this.games.is_current(turn) {
                        return;
                    }
                    let speeds = speeds
                        .map_err(|cause| failure("home-activity", &cause))
                        .ok();
                    if let Ok(fallback) = &fallback {
                        this.profile = local_profile(fallback, speeds.as_ref());
                    }
                    this.show_local(turn, overview, recent, fallback, cx);
                })
                .ok();
            });
            self.games.hold(task);
            return;
        }
        let name = Username(account.to_string());
        let saved = core.lookup(calls::CachedProfile {
            username: name.clone(),
        });
        let profile = core.lookup(calls::Profile {
            username: name.clone(),
        });
        let history = core.lookup(calls::RatingHistory { username: name });
        let task = cx.spawn(async move |this, cx| {
            // What was saved last time paints first.
            let saved = saved.await;
            let local = (overview.await, recent.await, fallback.await);
            let current = |this: &mut Self| this.games.is_current(turn);
            this.update(cx, |this, cx| {
                if !current(this) {
                    return;
                }
                match saved {
                    Ok(saved) => {
                        this.profile = saved.profile.unwrap_or_default();
                        this.history.update(cx, |history, cx| {
                            history.set_official(saved.rating_history.unwrap_or_default(), cx)
                        });
                    }
                    Err(cause) => {
                        failure("home-activity", &cause);
                    }
                }
                let (overview, recent, fallback) = local;
                this.show_local(turn, overview, recent, fallback, cx);
            })
            .ok();
            let (profile, history) = (profile.await, history.await);
            this.update(cx, |this, cx| {
                if !current(this) {
                    return;
                }
                this.show_lichess(profile, history, cx);
            })
            .ok();
        });
        self.games.hold(task);
    }

    /// What Lichess answered of the account: its profile and its rating history, each shown on
    /// its own. A failure of one is logged and leaves what was saved last time of it; it once
    /// threw away the other's answer too.
    fn show_lichess(
        &mut self,
        profile: Result<LichessUser, CoreError>,
        history: Result<Vec<RatingSeries>, CoreError>,
        cx: &mut Context<Self>,
    ) {
        let failed = |what: &str, cause: CoreError| {
            crate::log::write(
                kchess_contracts::Level::Warn,
                "account-profile",
                &format!("loading {what} failed: {}", cause.message),
            )
        };
        match profile {
            Ok(profile) => self.profile = profile,
            Err(cause) => failed("profile", cause),
        }
        match history {
            Ok(history) => self
                .history
                .update(cx, |chart, cx| chart.set_official(history, cx)),
            Err(cause) => failed("rating history", cause),
        }
        cx.notify();
    }

    /// What is kept here, read for `turn`: the record by account, the latest games and the history
    /// from games. A failed read of the games shows in their place; each failure is logged.
    fn show_local(
        &mut self,
        turn: crate::loading::Turn,
        overview: Result<GameLibraryOverview, CoreError>,
        recent: Result<GamePage, CoreError>,
        fallback: Result<Vec<RatingSeries>, CoreError>,
        cx: &mut Context<Self>,
    ) {
        match overview {
            Ok(overview) => self.overview = Some(overview),
            Err(cause) => {
                failure("home-activity", &cause);
            }
        }
        if self.games.settle(turn, "home-activity", &recent)
            && let Ok(recent) = recent
        {
            self.recent = recent.games;
        }
        match fallback {
            Ok(fallback) => self
                .history
                .update(cx, |history, cx| history.set_fallback(fallback, cx)),
            Err(cause) => {
                failure("home-activity", &cause);
            }
        }
        cx.notify();
    }
}

/// A profile from the games synced here (a Chess.com player's): each speed's latest rating
/// from `gameRatingHistory`, and its games from the `insights` report's `bySpeed`.
fn local_profile(
    history: &[RatingSeries],
    report: Option<&kchess_contracts::types::InsightsReport>,
) -> LichessUser {
    let mut perfs = std::collections::BTreeMap::new();
    for (key, _) in PERFS {
        let rating = history
            .iter()
            .find(|series| series.name == key)
            .and_then(|series| series.points.last())
            .map(|point| point[3]);
        let games = report
            .into_iter()
            .flat_map(|report| &report.by_speed)
            .find(|speed| speed.speed.as_str() == key)
            .map(|speed| speed.record.total);
        if rating.is_some() || games.is_some() {
            perfs.insert(
                key.to_string(),
                UserPerf {
                    rating,
                    games: Some(games.unwrap_or_default()),
                    ..UserPerf::default()
                },
            );
        }
    }
    LichessUser {
        perfs,
        ..LichessUser::default()
    }
}

/// The speeds a rating card can show, in Lichess's order.
const PERFS: [(&str, &str); 6] = [
    ("bullet", "Bullet"),
    ("blitz", "Blitz"),
    ("rapid", "Rapid"),
    ("classical", "Classical"),
    ("correspondence", "Correspondence"),
    ("puzzle", "Puzzles"),
];
/// Rating cards shown: the speeds played most.
const CARDS: usize = 4;

/// The speeds to show a card for: those played, most games first; Blitz and Rapid until the
/// profile is known.
fn shown_perfs(profile: &LichessUser) -> Vec<(&'static str, &'static str)> {
    let mut played = profile.played(PERFS);
    if played.is_empty() {
        return vec![PERFS[1], PERFS[2]];
    }
    played.truncate(CARDS);
    played
}

impl LichessActivity {
    /// The games, wins, losses and draws: Lichess's lifetime counts, else the synced games'.
    fn counts(&self) -> [f64; 4] {
        if let Some(count) = &self.profile.count
            && let Some(all) = count.all
        {
            let of = |count: Option<i64>| count.unwrap_or_default() as f64;
            return [all as f64, of(count.win), of(count.loss), of(count.draw)];
        }
        self.overview
            .as_ref()
            .and_then(|overview| overview.by_account.get(&self.account.to_lowercase()))
            .map_or([0.; 4], |record| {
                [record.total, record.win, record.loss, record.draw].map(|count| count as f64)
            })
    }

    /// The name shown: a Chess.com player's without the account's suffix.
    fn handle(&self) -> &str {
        match &self.source {
            Source::Lichess => &self.account,
            Source::Chesscom(name) => name,
        }
    }

    /// The heading, the name shown and the games counted.
    #[cfg(any(test, feature = "test-support"))]
    pub fn summary(&self) -> (&'static str, String, f64) {
        (
            self.source.heading(),
            format!("@{}", self.handle()),
            self.counts()[0],
        )
    }
}

impl LichessActivity {
    /// The account's heading, its handle and record, and Sync games.
    fn render_header(&self, busy: bool, online: bool, palette: &Palette) -> Div {
        let tally = |value: f64, letter: &'static str, color: Hsla| {
            h_flex()
                .items_baseline()
                .gap(space::XXS)
                .child(div().text_color(color).child(widgets::format_count(value)))
                .child(div().text_color(palette.text_muted).child(letter))
        };
        let [games, wins, losses, draws] = self.counts();
        let (sync_source, sync_account) = (self.source.clone(), self.account.clone());
        let account_line = h_flex()
            .flex_wrap()
            .items_baseline()
            .gap_x(space::M_NUDGE)
            .gap_y(space::XXS)
            .text_size(font::BODY)
            .text_color(palette.text_muted)
            .child(format!("@{}", self.handle()))
            .when(games > 0., |line| {
                line.child(widgets::format_counted(games, "game", "games"))
                    .child(
                        h_flex()
                            .id("home-record")
                            .test_support()
                            .gap(space::S)
                            .child(tally(wins, "W", palette.win))
                            .child(tally(losses, "L", palette.loss))
                            .child(tally(draws, "D", palette.text)),
                    )
            });
        h_flex()
            .items_start()
            .justify_between()
            .gap(space::M)
            .child(
                v_flex()
                    .min_w_0()
                    .gap(space::XXS)
                    .child(widgets::heading(self.source.heading(), palette).text_size(font::TITLE))
                    .child(account_line),
            )
            .child(
                Button::new("home-sync")
                    .outline()
                    .small()
                    .flex_none()
                    .icon(icon("refresh-cw"))
                    .label("Sync games")
                    .loading(busy)
                    .disabled(!online || busy)
                    .when(!online, |button| {
                        button.tooltip("Needs a connection to Lichess")
                    })
                    .on_click(move |_, window, cx| sync_source.sync(&sync_account, window, cx)),
            )
    }

    /// A speed's card: its rating and progress, its games, and a press shows its chart.
    fn perf_card(
        &self,
        key: &'static str,
        label: &'static str,
        chosen: bool,
        palette: &Palette,
    ) -> impl IntoElement + use<> {
        let perf = self.profile.perfs.get(key).cloned().unwrap_or_default();
        let rating = perf.rating;
        let progress = perf.prog.filter(|prog| *prog != 0);
        let played = perf.games.unwrap_or_default();
        let history = self.history.clone();
        v_flex()
            .id(SharedString::from(format!("home-perf-{key}")))
            .test_support()
            // The cards choose the chart's speed, as tabs would.
            .role(Role::Tab)
            .aria_selected(chosen)
            .aria_label(match rating {
                Some(rating) => format!("{label} rating {rating}"),
                None => format!("{label} rating"),
            })
            .keyboard_focus(palette.primary)
            .flex_1()
            .flex_basis(px(150.))
            .min_w(px(140.))
            .gap(space::XXS)
            .px(space::L)
            .py(space::M)
            .rounded(radii::BOX)
            .border_1()
            .bg(palette.elevated)
            .border_color(if chosen {
                palette.primary
            } else {
                palette.border
            })
            .cursor_pointer()
            .pressable_card(palette)
            .on_click(move |_, window, cx| {
                history.update(cx, |history, cx| history.show_mode(key, window, cx))
            })
            .child(
                div()
                    .text_size(font::BODY)
                    .text_color(palette.text_muted)
                    .child(label),
            )
            .child(
                h_flex()
                    .items_baseline()
                    .gap(space::S)
                    .child(
                        div()
                            .text_size(font::DISPLAY)
                            .line_height(px(36.))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(palette.highlighted)
                            .child(rating.map_or_else(|| "—".into(), |rating| format!("{rating}"))),
                    )
                    .children(progress.map(|prog| {
                        div()
                            .text_size(font::BODY)
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(if prog > 0 { palette.win } else { palette.loss })
                            .child(format!(
                                "{}{}",
                                if prog > 0 { "+" } else { "−" },
                                prog.abs()
                            ))
                    })),
            )
            .child(widgets::caption(
                if played > 0 {
                    format!(
                        "{} {}",
                        widgets::format_count(played as f64),
                        if key == "puzzle" { "puzzles" } else { "games" }
                    )
                } else {
                    "\u{a0}".into()
                },
                palette,
            ))
    }

    /// The account's recent games, with a way to all of them, its failure, or Sync games when
    /// there are none.
    fn render_recent(&self, busy: bool, online: bool, palette: &Palette) -> Div {
        let (source, account_name) = (self.source.clone(), self.account.clone());
        let all_source = source.clone();
        let all_account = account_name.clone();
        widgets::card(palette)
            .flex_1()
            .min_w(px(300.))
            .gap(space::XS)
            .child(
                h_flex()
                    .justify_between()
                    .mb(space::XS)
                    .child(widgets::heading("Games", palette))
                    .when(!self.recent.is_empty(), |header| {
                        header.child(crate::view_all("home-lichess-all").on_click(
                            move |_, window, cx| match &all_source {
                                Source::Lichess => {
                                    kchess_ui_nav::link::follow(Link::LichessGames, window, cx)
                                }
                                Source::Chesscom(_) => kchess_ui_nav::link::follow(
                                    Link::LichessAccount(all_account.clone()),
                                    window,
                                    cx,
                                ),
                            },
                        ))
                    }),
            )
            .children(self.games.error().cloned().map(|error| {
                div()
                    .id("home-lichess-error")
                    .test_support()
                    .py(space::XXL)
                    .text_size(font::BODY)
                    .text_color(palette.error)
                    .child(error)
            }))
            .when(self.shows_empty(), |card| {
                card.child(
                    widgets::empty_state(icon("history"), "No synced games yet", "Synced games are kept on this computer, to review and practise your mistakes.", palette)
                        .py(space::XXL)
                        .child(
                            h_flex().mt(space::S).child(
                                Button::new("home-lichess-sync")
                                    .outline()
                                    .small()
                                    .icon(icon("refresh-cw"))
                                    .label("Sync games")
                                    .loading(busy)
                                    .disabled(busy || !online)
                                    .when(!online, |button| {
                                        button.tooltip("Needs a connection to Lichess")
                                    })
                                    .on_click(move |_, window, cx| {
                                        source.sync(&account_name, window, cx)
                                    }),
                            ),
                        ),
                )
            })
            .child(
                v_flex()
                    .mx(-space::M)
                    .children(self.recent.iter().enumerate().map(|(index, game)| {
                        let chosen = game.clone();
                        game_row(
                            ("home-lichess-game", index),
                            game,
                            None,
                            RowDetail::Brief,
                            move |window, cx| {
                                kchess_ui_nav::link::follow(
                                    Link::LichessGame(Box::new(chosen.clone())),
                                    window,
                                    cx,
                                )
                            },
                            palette,
                        )
                    })),
            )
    }
}

impl Render for LichessActivity {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = *cx.global::<Palette>();
        let chart_mode = self.history.read(cx).mode().to_string();
        let busy = {
            let accounts = crate::accounts::handle(cx).read(cx);
            match self.source {
                Source::Lichess => accounts.busy,
                Source::Chesscom(_) => accounts.working(),
            }
        };
        let online = crate::network::online(cx);
        let header = self.render_header(busy, online, &palette);
        let cards = h_flex()
            .id("home-perfs")
            .role(Role::TabList)
            .aria_label("Ratings")
            .flex_wrap()
            .items_stretch()
            .gap(space::M)
            .children(
                shown_perfs(&self.profile)
                    .into_iter()
                    .map(|(key, label)| self.perf_card(key, label, chart_mode == key, &palette)),
            );
        let chart_card = widgets::card(&palette)
            .flex_1()
            .min_w(px(300.))
            .child(self.history.clone());
        let recent_card = self.render_recent(busy, online, &palette);
        let stacked = kchess_ui_nav::size_class::SizeClass::of_page(window).is_compact();
        v_flex().gap(space::L).child(header).child(cards).child(
            if stacked {
                v_flex()
            } else {
                h_flex().items_stretch()
            }
            .gap(space::L)
            .child(chart_card)
            .child(recent_card),
        )
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{LichessActivity, local_profile, shown_perfs};

    /// A Chess.com player's cards: each speed's latest rating, its games, most played first.
    #[test]
    fn games_kept_here_make_the_cards() {
        let history: Vec<kchess_contracts::types::RatingSeries> = serde_json::from_value(json!([
            { "name": "rapid", "points": [[2020, 0, 11, 1480], [2020, 0, 12, 1500]] },
            { "name": "blitz", "points": [[2020, 0, 11, 1300]] },
        ]))
        .unwrap();
        let speed = |speed: &str, total| kchess_contracts::types::SpeedRecord {
            speed: speed.into(),
            record: kchess_contracts::types::GameRecord {
                total,
                ..Default::default()
            },
        };
        let report = kchess_contracts::types::InsightsReport {
            by_speed: vec![speed("rapid", 2), speed("blitz", 5), speed("bullet", 1)],
            ..Default::default()
        };
        let profile = local_profile(&history, Some(&report));
        assert_eq!(
            json!(profile.perfs),
            json!({
                "bullet": { "games": 1 },
                "blitz": { "rating": 1300, "games": 5 },
                "rapid": { "rating": 1500, "games": 2 },
            })
        );
        let keys: Vec<_> = shown_perfs(&profile)
            .into_iter()
            .map(|(key, _)| key)
            .collect();
        assert_eq!(keys, ["blitz", "rapid", "bullet"]);
    }

    #[test]
    fn the_speeds_played_most_get_the_cards() {
        let profile = serde_json::from_value(json!({ "perfs": {
            "bullet": { "games": 10 },
            "blitz": { "games": 900 },
            "rapid": { "games": 300 },
            "classical": { "games": 0 },
            "puzzle": { "games": 400 },
            "correspondence": { "games": 2 },
        } }))
        .expect("a user");
        let keys: Vec<_> = shown_perfs(&profile)
            .into_iter()
            .map(|(key, _)| key)
            .collect();
        assert_eq!(keys, ["blitz", "puzzle", "rapid", "bullet"]);
        let unknown: Vec<_> = shown_perfs(&Default::default())
            .into_iter()
            .map(|(key, _)| key)
            .collect();
        assert_eq!(unknown, ["blitz", "rapid"]);
    }

    use gpui_kit::AppContext as _;
    use kchess_contracts::calls;
    use kchess_contracts::types::{CachedProfile, GameLibraryOverview, GamePage};
    use kchess_ui_app::scripted::Script;
    use kchess_ui_board::testing::Started;

    /// What a fresh profile's core reads for an account with no synced games and no profile.
    fn nothing_saved(script: &Script) {
        script
            .answer::<calls::GameLibraryOverview>(GameLibraryOverview {
                by_account: Default::default(),
                versus: Default::default(),
            })
            .answer::<calls::GamePage>(GamePage {
                games: Vec::new(),
                total: 0,
            })
            .answer::<calls::GameRatingHistory>(Vec::new())
            .answer::<calls::CachedProfile>(CachedProfile {
                profile: None,
                rating_history: None,
                profile_fetched_at: None,
            })
            .answer::<calls::Profile>(Default::default())
            .answer::<calls::RatingHistory>(Vec::new());
    }

    /// The empty state waits for the saved games: it does not flash before them.
    #[gpui_kit::test]
    fn no_synced_games_shows_only_once_they_are_read(cx: &mut gpui_kit::TestAppContext) {
        let (mut app, script) = Started::scripted(cx);
        nothing_saved(&script);
        let games = script.hold::<calls::GamePage>();
        let activity = app.with_window(|window, cx| {
            let activity = cx.new(|cx| LichessActivity::new(window, cx));
            activity.update(cx, |activity, cx| activity.load("nobody", cx));
            activity
        });
        app.cx().run_until_parked();
        assert_eq!(games.held(), 1);
        assert!(
            !app.with_window(|_, cx| activity.read(cx).shows_empty()),
            "still reading the saved games"
        );
        games.release();
        app.cx().run_until_parked();
        assert!(app.with_window(|_, cx| activity.read(cx).shows_empty()));
    }

    /// A read of the games that fails shows its failure, not "No synced games yet" with a sync
    /// that cannot help: the failure used to be dropped, and the empty state shown in its place.
    #[gpui_kit::test]
    fn a_failed_read_shows_its_failure_not_an_empty_list(cx: &mut gpui_kit::TestAppContext) {
        let (mut app, script) = Started::scripted(cx);
        nothing_saved(&script);
        script.fail::<calls::GamePage>("The account name is not valid.");
        let activity = app.with_window(|window, cx| {
            let activity = cx.new(|cx| LichessActivity::new(window, cx));
            activity.update(cx, |activity, cx| activity.load("not a name!", cx));
            activity
        });
        app.cx().run_until_parked();
        let activity = app.with_window(|_, cx| {
            let activity = activity.read(cx);
            (
                activity.games.busy(),
                activity.shows_empty(),
                activity.games.error().cloned(),
            )
        });
        assert!(!activity.0, "every read answered");
        assert!(!activity.1, "no empty state for a read that failed");
        assert!(activity.2.is_some(), "the failure is shown");
    }
}

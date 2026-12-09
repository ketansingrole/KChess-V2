//! Players on Chess.com: a username looked up from Chess.com's public profile and stats (the
//! core's `chesscomPlayer`), shown in the Lichess player's cards: the profile with a rating per
//! speed, and the Record card with a speed's rating, best rating and results.

use super::cards::{detail_rows, player_heading};
use super::*;
use kchess_contracts::check::{ChesscomUsername, Validate as _};
use kchess_contracts::types::{ChesscomPlayer, ChesscomRating, ChesscomSpeed};
use kchess_ui::space;
use kchess_ui::type_scale;

/// The sites a player is looked up on, in the order offered.
pub(super) const SITES: [GameSite; 2] = [GameSite::Lichess, GameSite::Chesscom];

pub(super) fn site_label(site: GameSite) -> &'static str {
    match site {
        GameSite::Lichess => "Lichess",
        GameSite::Chesscom => "Chess.com",
    }
}

/// The field's name on `site`.
pub(super) fn field_label(site: GameSite) -> &'static str {
    match site {
        GameSite::Lichess => "Lichess username",
        GameSite::Chesscom => "Chess.com username",
    }
}

/// The speeds a player has a rating in, most played first.
pub(super) fn played_speeds(player: &ChesscomPlayer) -> Vec<&ChesscomRating> {
    let mut played: Vec<&ChesscomRating> = player.ratings.iter().collect();
    played.sort_by_key(|rating| std::cmp::Reverse(rating.games()));
    played
}

/// "2502 · 9 Apr 2022", or the rating alone without its date.
fn dated(rating: i64, at: Option<i64>) -> String {
    match at {
        Some(at) => format!("{rating} · {}", local_date(at as f64)),
        None => rating.to_string(),
    }
}

impl PlayersPage {
    /// Look players up on `site` from now on: the player open on the other site goes.
    pub(super) fn choose_site(
        &mut self,
        site: GameSite,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.site == site {
            return;
        }
        self.site = site;
        self.profile_loading.stop();
        self.profile = None;
        self.chesscom = None;
        self.names.clear();
        self.input.update(cx, |input, cx| {
            input.set_placeholder(field_label(site), window, cx);
            input.set_value("", window, cx);
        });
        if site == GameSite::Lichess && self.board.is_none() && !self.board_loading.busy() {
            self.load_board(cx);
        }
        cx.notify();
    }

    /// `lookup` on Chess.com: its profile and stats in one answer.
    pub(super) fn lookup_chesscom(
        &mut self,
        name: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let username = match ChesscomUsername::validate(name.clone().into()) {
            Ok(username) => username,
            Err(refusal) => {
                self.profile_loading.refuse(if name.is_empty() {
                    "Enter a Chess.com username".to_string()
                } else {
                    refusal
                });
                cx.notify();
                return;
            }
        };
        let turn = self.profile_loading.start();
        self.names.clear();
        cx.notify();
        let player = cx
            .global::<AppCore>()
            .lookup(calls::ChesscomPlayer { username });
        let task = cx.spawn_in(window, async move |this, cx| {
            let found = player.await;
            this.update_in(cx, |this, window, cx| {
                if !this.profile_loading.settle(turn, "players", &found) {
                    return;
                }
                match found {
                    Ok(player) => this.found_chesscom(player, window, cx),
                    Err(_) => this.chesscom = None,
                }
                cx.notify();
            })
            .ok();
        });
        self.profile_loading.hold(task);
    }

    fn found_chesscom(
        &mut self,
        player: ChesscomPlayer,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let username = player.username.clone();
        self.input.update(cx, |input, cx| {
            input.set_value(username.clone(), window, cx)
        });
        player_search::remember(GameSite::Chesscom, &username, cx);
        let speeds = played_speeds(&player);
        self.chesscom_speed = speeds
            .first()
            .map_or(ChesscomSpeed::Blitz, |rating| rating.speed);
        let items: Vec<Choice> = speeds
            .iter()
            .map(|rating| Choice::new(rating.speed.as_str(), rating.speed.label()))
            .collect();
        let chosen = SharedString::new_static(self.chesscom_speed.as_str());
        self.perf_select.update(cx, |select, cx| {
            select.set_items(items, window, cx);
            select.set_selected_value(&chosen, window, cx);
        });
        self.chesscom = Some(player);
    }

    /// The Chess.com player open, the speed of their record and the speeds offered for it.
    #[cfg(any(test, feature = "test-support"))]
    pub fn chesscom_record(&self) -> Option<(String, &'static str, Vec<&'static str>)> {
        let player = self.chesscom.as_ref()?;
        let speeds = played_speeds(player)
            .into_iter()
            .map(|rating| rating.speed.as_str())
            .collect();
        Some((
            player.username.clone(),
            self.chesscom_speed.as_str(),
            speeds,
        ))
    }

    /// The speed chosen in the Record card.
    pub(super) fn choose_chesscom_speed(&mut self, key: &str, cx: &mut Context<Self>) {
        if let Some(speed) = ChesscomSpeed::ALL
            .iter()
            .copied()
            .find(|speed| speed.as_str() == key)
        {
            self.chesscom_speed = speed;
            cx.notify();
        }
    }

    /// The Chess.com player's profile: who they are and their rating in each speed.
    pub(super) fn chesscom_profile_card(
        &self,
        player: &ChesscomPlayer,
        palette: &Palette,
    ) -> impl IntoElement + use<> {
        let games: i64 = player.ratings.iter().map(ChesscomRating::games).sum();
        let mut line = format!("{} games", widgets::format_count(games as f64));
        if let Some(joined) = player.joined_at {
            line.push_str(&format!(" · joined {}", local_date(joined as f64)));
        }
        if let Some(seen) = player.seen_at {
            line.push_str(&format!(" · seen {}", local_date(seen as f64)));
        }
        let ratings: Vec<(&'static str, String)> = played_speeds(player)
            .into_iter()
            .map(|rating| {
                let mut value = rating.rating.to_string();
                if let Some(best) = rating.best {
                    value.push_str(&format!(" · best {best}"));
                }
                (rating.speed.label(), value)
            })
            .collect();
        widgets::card(palette)
            .id("players-chesscom")
            .test_support()
            .gap(space::M)
            .child(player_heading(
                player.title.as_deref(),
                player.username.clone(),
                None,
                line,
                palette,
            ))
            .children(
                player
                    .name
                    .clone()
                    .map(|name| div().text_size(type_scale::BODY).child(name)),
            )
            .child(if ratings.is_empty() {
                widgets::hint("No rated games yet", palette).into_any_element()
            } else {
                v_flex()
                    .gap(space::XS)
                    .child(widgets::heading("Ratings", palette))
                    .child(detail_rows(ratings, palette))
                    .into_any_element()
            })
    }

    /// The Record card for the chosen Chess.com speed: its rating, best rating and results.
    pub(super) fn chesscom_record_card(&self, player: &ChesscomPlayer, palette: &Palette) -> Div {
        let Some(rating) = player
            .ratings
            .iter()
            .find(|rating| rating.speed == self.chesscom_speed)
        else {
            return self
                .record_frame(None, palette)
                .child(widgets::hint("No rated games yet", palette));
        };
        let parts = rating
            .deviation
            .map(|deviation| vec![format!("± {deviation}")])
            .unwrap_or_default();
        let count = |value: i64| value as f64;
        let mut rows = vec![("Games", widgets::format_count(count(rating.games())))];
        if let Some(best) = rating.best {
            rows.push(("Best", dated(best, rating.best_at)));
        }
        if let Some(at) = rating.rated_at {
            rows.push(("Last rated game", local_date(at as f64)));
        }
        self.record_frame(Some((rating.rating.to_string(), parts)), palette)
            .child(widgets::result_row(
                "Results",
                None,
                (count(rating.win), count(rating.draw), count(rating.loss)),
                palette,
            ))
            .child(detail_rows(rows, palette))
    }
}

#[cfg(test)]
mod tests {
    use super::played_speeds;
    use kchess_contracts::types::{ChesscomPlayer, ChesscomRating, ChesscomSpeed};

    fn rating(speed: ChesscomSpeed, games: i64) -> ChesscomRating {
        ChesscomRating {
            speed,
            rating: 1500,
            deviation: None,
            rated_at: None,
            best: None,
            best_at: None,
            win: games,
            draw: 0,
            loss: 0,
        }
    }

    #[test]
    fn speeds_come_most_played_first() {
        let player = ChesscomPlayer {
            username: "p".into(),
            title: None,
            name: None,
            joined_at: None,
            seen_at: None,
            ratings: vec![
                rating(ChesscomSpeed::Bullet, 3),
                rating(ChesscomSpeed::Rapid, 40),
                rating(ChesscomSpeed::Daily, 7),
            ],
        };
        let speeds: Vec<_> = played_speeds(&player)
            .into_iter()
            .map(|rating| rating.speed)
            .collect();
        assert_eq!(
            speeds,
            [
                ChesscomSpeed::Rapid,
                ChesscomSpeed::Daily,
                ChesscomSpeed::Bullet
            ]
        );
    }
}

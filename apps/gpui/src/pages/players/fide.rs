//! A FIDE player on Players: the search of FIDE's rating lists (the FIDE pill), and the card a
//! result, a broadcast's player or a lichess.org/fide link opens, with their federation, birth
//! year, ratings and rating history.

use super::*;
use kchess_contracts::check::FideId;
use kchess_contracts::types::{FidePlayer, FideRatingHistory, FideRatingPoint, RatingSeries};

/// The search's sites, in the pills' order.

/// FIDE's ratings as the chart draws a rating history: a line per time control, each rating from
/// the first of its month.
pub(super) fn fide_series(history: &FideRatingHistory) -> Vec<RatingSeries> {
    let series = |name: &str, points: &[FideRatingPoint]| RatingSeries {
        name: name.into(),
        points: points
            .iter()
            .map(|point| {
                [
                    i64::from(point.year),
                    i64::from(point.month) - 1,
                    1,
                    i64::from(point.rating),
                ]
            })
            .collect(),
    };
    vec![
        series("Standard", &history.standard),
        series("Rapid", &history.rapid),
        series("Blitz", &history.blitz),
    ]
}

impl PlayersPage {
    /// What the search field says, and is called, for where it searches.
    pub(super) fn field_name(&self) -> &'static str {
        if self.fide_search {
            "FIDE player"
        } else {
            super::chesscom::field_label(self.site)
        }
    }

    /// Search FIDE's rating lists (`fide`) or the site chosen, as the pills chose; the next
    /// visit searches the same.
    pub(crate) fn choose_fide(&mut self, fide: bool, window: &mut Window, cx: &mut Context<Self>) {
        if fide != self.fide_search {
            crate::prefs::set(cx, ViewPreference::PlayersFide(Some(fide)));
        }
        self.set_site(fide, window, cx);
    }

    /// The search looks in FIDE's lists (`fide`) or among Lichess's players: what was typed for
    /// the other, and what it found, goes.
    pub(super) fn set_site(&mut self, fide: bool, window: &mut Window, cx: &mut Context<Self>) {
        if fide == self.fide_search {
            return;
        }
        self.fide_search = fide;
        // A Chess.com player open goes with its search.
        self.chesscom = None;
        self.names.clear();
        self.profile_loading.clear_error();
        self.fide_loading.clear_error();
        let placeholder = self.field_name();
        self.input.update(cx, |input, cx| {
            input.set_value("", window, cx);
            input.set_placeholder(placeholder, window, cx);
        });
        cx.notify();
    }

    /// FIDE's players the typed name matches, once typing settles.
    pub(super) fn search_fide(&mut self, cx: &mut Context<Self>) {
        let typed = self.input.read(cx).value().to_string();
        self.names
            .search_fide(&typed, |page: &mut Self| &mut page.names, cx);
    }

    /// Enter in the FIDE search: the row chosen, an id typed, or else the first player found.
    pub(super) fn enter_fide(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let typed = self.input.read(cx).value().to_string();
        let first = self.names.found().first().map(|found| found.pick.clone());
        let id = self
            .names
            .entered(&typed)
            .and_then(|pick| pick.parse::<u64>().ok())
            .or_else(|| first.and_then(|pick| pick.parse().ok()));
        if let Some(id) = id {
            self.show_fide(id, window, cx);
        }
    }

    /// A row of the list under the field was picked: a FIDE id in the FIDE search, a name on
    /// the site chosen otherwise.
    pub(super) fn pick(&mut self, pick: String, window: &mut Window, cx: &mut Context<Self>) {
        if !self.fide_search {
            self.pick_name(pick, window, cx);
        } else if let Ok(id) = pick.parse() {
            self.show_fide(id, window, cx);
        }
    }

    /// The FIDE card of the player with FIDE id `id`, unless it is open.
    pub fn show_fide(&mut self, id: u64, window: &mut Window, cx: &mut Context<Self>) {
        self.set_site(true, window, cx);
        if self.fide.as_ref().is_some_and(|player| player.id == id) {
            return;
        }
        // A FIDE player replaces a Lichess one, and any look-up of one on its way.
        self.profile_loading.stop();
        self.profile = None;
        self.names.clear();
        let turn = self.fide_loading.start();
        cx.notify();
        let player = cx
            .global::<AppCore>()
            .request(calls::FidePlayer { id: FideId(id) });
        cx.spawn_in(window, async move |this, cx| {
            let found = player.await;
            this.update_in(cx, |this, window, cx| {
                if !this.fide_loading.settle(turn, "players", &found) {
                    return;
                }
                match found {
                    Ok(found) => this.fide_found(found, window, cx),
                    Err(_) => this.fide = None,
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn fide_found(&mut self, player: FidePlayer, window: &mut Window, cx: &mut Context<Self>) {
        let (id, name) = (player.id, player.name.clone());
        self.input
            .update(cx, |input, cx| input.set_value(name, window, cx));
        self.fide = Some(player);
        self.load_fide_history(id, cx);
    }

    /// The open FIDE player's rating history.
    fn load_fide_history(&mut self, id: u64, cx: &mut Context<Self>) {
        let turn = self.fide_loading.current();
        self.fide_history
            .update(cx, |history, cx| history.clear(cx));
        let ratings = cx
            .global::<AppCore>()
            .request(calls::FideRatings { id: FideId(id) });
        let page = cx.entity().downgrade();
        cx.spawn(async move |this, cx| {
            let answer = ratings.await;
            this.update(cx, |this, cx| {
                if !this.fide_loading.is_current(turn) {
                    return;
                }
                let (series, withheld) = match answer {
                    Ok(history) => (fide_series(&history), None),
                    Err(cause) => {
                        crate::loading::failure("players", &cause);
                        let retry: Retry = Rc::new(move |_, cx| {
                            page.update(cx, |page, cx| page.load_fide_history(id, cx))
                                .ok();
                        });
                        let text = SharedString::new_static(
                            "Lichess isn’t sending this player’s FIDE ratings right now",
                        );
                        (Vec::new(), Some((text, retry)))
                    }
                };
                this.fide_history.update(cx, |history, cx| {
                    history.set(series, Vec::new(), cx);
                    history.set_withheld(withheld, cx);
                });
            })
            .ok();
        })
        .detach();
    }

    /// The open FIDE player's card: their title and name, federation, birth year and FIDE id,
    /// whether FIDE lists them as inactive, their ratings now and their rating history.
    pub(super) fn fide_card(
        &self,
        player: &FidePlayer,
        palette: &Palette,
    ) -> impl IntoElement + use<> {
        let mut line = Vec::new();
        if !player.federation.is_empty() {
            line.push(player.federation.clone());
        }
        if let Some(year) = player.year {
            line.push(format!("born {year}"));
        }
        line.push(format!("FIDE ID {}", player.id));
        let ratings = [
            ("Standard", player.standard),
            ("Rapid", player.rapid),
            ("Blitz", player.blitz),
        ];
        widgets::card(palette)
            .id("players-fide-card")
            .test_support()
            .gap(px(12.))
            .child(
                v_flex()
                    .gap(px(2.))
                    .child(
                        h_flex()
                            .gap(px(8.))
                            .text_size(px(16.))
                            .font_weight(FontWeight::MEDIUM)
                            .children(
                                player
                                    .title
                                    .clone()
                                    .map(|title| widgets::badge(title, Look::Primary, palette)),
                            )
                            .child(player.name.clone())
                            .when(player.inactive, |row| {
                                row.child(widgets::badge("Inactive", Look::NeutralSoft, palette))
                            }),
                    )
                    .child(widgets::hint(line.join(" · "), palette)),
            )
            .child(
                h_flex()
                    .flex_wrap()
                    .gap(px(24.))
                    .children(ratings.into_iter().map(|(label, rating)| {
                        v_flex()
                            .id(SharedString::from(format!(
                                "players-fide-{}",
                                label.to_lowercase()
                            )))
                            .test_support()
                            .aria_label(format!(
                                "{label} {}",
                                rating.map_or("unrated".to_string(), |r| r.to_string())
                            ))
                            .child(
                                div()
                                    .text_size(px(12.))
                                    .text_color(palette.text_muted)
                                    .child(label),
                            )
                            .child(
                                div()
                                    .text_size(px(16.))
                                    .font_weight(FontWeight::MEDIUM)
                                    .font_features(widgets::tabular())
                                    .child(rating.map_or("–".to_string(), |r| r.to_string())),
                            )
                    })),
            )
            .child(self.fide_history.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::fide_series;
    use kchess_contracts::types::{FideRatingHistory, FideRatingPoint};

    /// A FIDE month is the first of that month on the chart, January its month 0.
    #[test]
    fn fide_months_are_drawn_from_their_first_day() {
        let history = FideRatingHistory {
            standard: vec![FideRatingPoint {
                year: 2026,
                month: 1,
                rating: 2746,
            }],
            ..FideRatingHistory::default()
        };
        let series = fide_series(&history);
        assert_eq!(series[0].name, "Standard");
        assert_eq!(series[0].points, [[2026, 0, 1, 2746]]);
        assert!(series[1].points.is_empty() && series[2].points.is_empty());
    }
}

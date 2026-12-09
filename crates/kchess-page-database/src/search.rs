//! The search: the filters as the core reads them, the typed fields read back, and the games
//! loaded a page at a time.

use super::{DatabasePage, MOST_MOVES};
use crate::core::AppCore;
use crate::widgets::Choice;
use gpui_kit::component::input::InputState;
use gpui_kit::*;
use kchess_contracts::calls;
use kchess_contracts::types::{
    GameDbQuery, GameDbResult, GameDbSide, GameDbSort, GameDbStructure, Speed,
};
use kchess_domain::gamedb::patterns::{Material, Placement};

pub(super) fn choices(items: &[(&str, &str)]) -> Vec<Choice> {
    items
        .iter()
        .map(|(value, label)| Choice::new(*value, *label))
        .collect()
}

pub(super) fn sort_of(key: &str) -> GameDbSort {
    match key {
        "oldest" => GameDbSort::Oldest,
        "rating" => GameDbSort::Rating,
        _ => GameDbSort::Newest,
    }
}

pub(super) fn sort_key(sort: GameDbSort) -> &'static str {
    match sort {
        GameDbSort::Oldest => "oldest",
        GameDbSort::Rating => "rating",
        GameDbSort::Newest => "newest",
    }
}

pub(super) fn speed_of(key: &str) -> Option<Speed> {
    Some(match key {
        "ultraBullet" => Speed::UltraBullet,
        "bullet" => Speed::Bullet,
        "blitz" => Speed::Blitz,
        "rapid" => Speed::Rapid,
        "classical" => Speed::Classical,
        "correspondence" => Speed::Correspondence,
        _ => return None,
    })
}

pub(super) fn structure_of(key: &str) -> Option<GameDbStructure> {
    Some(match key {
        "isolatedQueenPawn" => GameDbStructure::IsolatedQueenPawn,
        "hangingPawns" => GameDbStructure::HangingPawns,
        "carlsbad" => GameDbStructure::Carlsbad,
        "maroczyBind" => GameDbStructure::MaroczyBind,
        "stonewall" => GameDbStructure::Stonewall,
        _ => return None,
    })
}

/// A number of moves typed in a moves field; anything else is none.
fn moves(text: &str) -> Option<u32> {
    text.trim()
        .parse::<u32>()
        .ok()
        .filter(|moves| *moves <= MOST_MOVES)
}

/// Material typed in its field, once it reads as each side's pieces ("R vs B"): until then, as a
/// year half typed, it filters nothing.
fn material(text: &str) -> Option<String> {
    Material::parse(text).map(|_| text.trim().to_string())
}

/// Pieces typed in their field, once they read as each side's ("Nd5 vs e6"): until then, as
/// material half typed, they filter nothing.
fn pieces(text: &str) -> Option<String> {
    Placement::parse(text).map(|_| text.trim().to_string())
}

/// A year typed in a year field; anything else is no year.
fn year(text: &str) -> Option<i32> {
    let text = text.trim();
    (text.len() == 4)
        .then(|| text.parse::<i32>().ok())
        .flatten()
}

/// A field's text, trimmed; none when it is blank.
pub(super) fn typed(text: &str) -> Option<String> {
    let text = text.trim();
    (!text.is_empty()).then(|| text.to_string())
}

/// The offset and the number of the games on page `page` (from 0) of `page_size` games.
fn page_window(page: usize, page_size: usize) -> (u32, u32) {
    (
        u32::try_from(page.saturating_mul(page_size)).unwrap_or(u32::MAX),
        u32::try_from(page_size).unwrap_or(20),
    )
}

/// What the filters' fields hold, as typed.
#[derive(Default)]
struct TypedFilters {
    player: String,
    event: String,
    from: String,
    to: String,
    min_moves: String,
    max_moves: String,
    material: String,
    pieces: String,
}

impl TypedFilters {
    /// `query` narrowed by what is typed, a player's games on `side`; a field that does not yet
    /// read as its filter (a year half typed) narrows nothing.
    fn applied(&self, side: GameDbSide, query: GameDbQuery) -> GameDbQuery {
        let player = typed(&self.player);
        GameDbQuery {
            side: player.as_ref().map(|_| side),
            player,
            event: typed(&self.event),
            year_from: typed(&self.from).and_then(|text| year(&text)),
            year_to: typed(&self.to).and_then(|text| year(&text)),
            min_moves: typed(&self.min_moves).and_then(|text| moves(&text)),
            max_moves: typed(&self.max_moves).and_then(|text| moves(&text)),
            material: typed(&self.material).and_then(|text| material(&text)),
            pieces: typed(&self.pieces).and_then(|text| pieces(&text)),
            ..query
        }
    }

    /// Whether anything is typed in a field.
    fn any(&self) -> bool {
        [&self.player, &self.event, &self.from, &self.to]
            .iter()
            .any(|text| typed(text).is_some())
            || self.more()
    }

    /// Whether anything is typed in a field under More filters.
    fn more(&self) -> bool {
        [
            &self.min_moves,
            &self.max_moves,
            &self.material,
            &self.pieces,
        ]
        .iter()
        .any(|text| typed(text).is_some())
    }
}

impl DatabasePage {
    /// What the filters' fields hold now.
    fn typed_filters(&self, cx: &App) -> TypedFilters {
        let read = |input: &Entity<InputState>| input.read(cx).value().to_string();
        TypedFilters {
            player: read(&self.player_input),
            event: read(&self.event_input),
            from: read(&self.from_input),
            to: read(&self.to_input),
            min_moves: read(&self.min_moves_input),
            max_moves: read(&self.max_moves_input),
            material: read(&self.material_input),
            pieces: read(&self.pieces_input),
        }
    }

    /// The filters to keep for the next start: each field typed in and each choice made.
    fn kept_filters(&self, cx: &App) -> std::collections::BTreeMap<String, String> {
        let typed_in = [
            ("player", &self.player_input),
            ("event", &self.event_input),
            ("from", &self.from_input),
            ("to", &self.to_input),
            ("minMoves", &self.min_moves_input),
            ("maxMoves", &self.max_moves_input),
            ("material", &self.material_input),
            ("pieces", &self.pieces_input),
        ]
        .map(|(key, input)| (key, typed(&input.read(cx).value())));
        let chosen = [
            ("side", &self.side_select, "either"),
            ("rating", &self.rating_select, "0"),
            ("speed", &self.speed_select, "any"),
            ("structure", &self.structure_select, "any"),
        ]
        .map(|(key, select, unset)| {
            let value = select
                .read(cx)
                .selected_value()
                .map(|value| value.to_string());
            (key, value.filter(|value| value != unset))
        });
        typed_in
            .into_iter()
            .chain(chosen)
            .filter_map(|(key, value)| Some((key.to_string(), value?)))
            .collect()
    }

    /// Set the filters kept from the last start (`kept_filters`).
    pub(super) fn restore_filters(
        &mut self,
        kept: &std::collections::BTreeMap<String, String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        for (key, input) in [
            ("player", &self.player_input),
            ("event", &self.event_input),
            ("from", &self.from_input),
            ("to", &self.to_input),
            ("minMoves", &self.min_moves_input),
            ("maxMoves", &self.max_moves_input),
            ("material", &self.material_input),
            ("pieces", &self.pieces_input),
        ] {
            if let Some(text) = kept.get(key) {
                input.update(cx, |input, cx| input.set_value(text.clone(), window, cx));
            }
        }
        for (key, select) in [
            ("side", &self.side_select),
            ("rating", &self.rating_select),
            ("speed", &self.speed_select),
            ("structure", &self.structure_select),
        ] {
            if let Some(value) = kept.get(key) {
                select.update(cx, |state, cx| {
                    state.set_selected_value(&SharedString::from(value.clone()), window, cx)
                });
            }
        }
        let value = |key: &str| kept.get(key).map(String::as_str).unwrap_or_default();
        self.side = match value("side") {
            "white" => GameDbSide::White,
            "black" => GameDbSide::Black,
            _ => GameDbSide::Either,
        };
        self.min_elo = value("rating").parse::<u32>().ok().filter(|elo| *elo > 0);
        self.speed = speed_of(value("speed"));
        self.structure = structure_of(value("structure"));
        self.more = self.more_filtered(cx);
    }

    /// The search the filters make of database `database`, for the page shown.
    pub(super) fn query(&self, database: String, cx: &App) -> GameDbQuery {
        let (offset, limit) = page_window(self.page, self.page_size);
        let query = GameDbQuery {
            database,
            min_elo: self.min_elo,
            result: self.result,
            position: self.position.clone(),
            speed: self.speed,
            structure: self.structure,
            sort: Some(self.sort),
            offset,
            limit,
            ..GameDbQuery::default()
        };
        self.typed_filters(cx).applied(self.side, query)
    }

    pub(super) fn filtered(&self, cx: &App) -> bool {
        self.typed_filters(cx).any()
            || self.min_elo.is_some()
            || self.result.is_some()
            || self.position.is_some()
            || self.more_filtered(cx)
    }

    /// Whether a filter under More filters is set.
    pub(super) fn more_filtered(&self, cx: &App) -> bool {
        self.typed_filters(cx).more() || self.speed.is_some() || self.structure.is_some()
    }

    /// The first page of what the filters now match. The last search's games go at once: kept
    /// until the answer came, they and the pager under them jumped to the new search's size.
    pub(super) fn reload(&mut self, cx: &mut Context<Self>) {
        self.page = 0;
        self.games.clear();
        self.total = 0;
        self.load(cx);
    }

    /// The shown database's games count and last change.
    pub(super) fn edited(&self, cx: &App) -> Option<(u64, i64)> {
        self.shown_database(cx)
            .map(|info| (info.games, info.updated_at))
    }

    /// A filter was typed in: once typing settles, the first page of what the filters match, if
    /// that is not the search already sent.
    pub(super) fn typed(&mut self, cx: &mut Context<Self>) {
        self.typing = Some(cx.spawn(async move |this, cx| {
            // As names are searched: in a database of millions of games, a letter's search may
            // take seconds.
            cx.background_executor()
                .timer(kchess_ui_data::player_search::SEARCH_WAIT)
                .await;
            this.update(cx, |this, cx| {
                let asked = this
                    .database
                    .clone()
                    .map(|database| this.query(database, cx));
                if asked.is_none() || asked != this.asked {
                    this.page = 0;
                    this.load(cx);
                }
            })
            .ok();
        }));
    }

    pub(super) fn load(&mut self, cx: &mut Context<Self>) {
        // A search sent now replaces the one typing waited to send.
        self.typing = None;
        let filters = self.kept_filters(cx);
        super::store(cx, |kept| kept.filters = filters);
        self.read_from = self.edited(cx);
        self.refused.asking();
        let Some(database) = self.database.clone() else {
            self.asked = None;
            self.loading.stop();
            self.games.clear();
            self.total = 0;
            cx.notify();
            return;
        };
        let query = self.query(database, cx);
        self.asked = Some(query.clone());
        // Replaced by a newer search before its answer, it is dropped (`Loading::load`), which
        // stops it in the core rather than counting a million games for nobody.
        let request = cx.global::<AppCore>().lookup(calls::GameDbGames { query });
        self.loading.load(
            cx,
            "database",
            |this| &mut this.loading,
            request,
            |this, answer, cx| {
                this.refused
                    .answered(&answer, |this| &mut this.refused, Self::load, cx);
                match answer {
                    Ok(page) => {
                        this.total = usize::try_from(page.total).unwrap_or(usize::MAX);
                        this.games = page.games;
                        let pages = this.total.div_ceil(this.page_size).max(1);
                        if this.page >= pages {
                            this.page = pages - 1;
                            this.load(cx);
                        }
                    }
                    Err(_) => {
                        this.asked = None;
                        this.games.clear();
                        this.total = 0;
                    }
                }
            },
        );
    }

    pub(super) fn choose_result(&mut self, index: usize, cx: &mut Context<Self>) {
        self.result = match index {
            1 => Some(GameDbResult::White),
            2 => Some(GameDbResult::Draw),
            3 => Some(GameDbResult::Black),
            _ => None,
        };
        self.reload(cx);
    }

    pub(super) fn clear_filters(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        for input in [
            &self.player_input,
            &self.event_input,
            &self.from_input,
            &self.to_input,
            &self.min_moves_input,
            &self.max_moves_input,
            &self.material_input,
            &self.pieces_input,
        ] {
            input.update(cx, |input, cx| input.set_value("", window, cx));
        }
        for (select, value) in [
            (&self.side_select, "either"),
            (&self.rating_select, "0"),
            (&self.speed_select, "any"),
            (&self.structure_select, "any"),
        ] {
            select.update(cx, |state, cx| {
                state.set_selected_value(&SharedString::new_static(value), window, cx)
            });
        }
        self.side = GameDbSide::Either;
        self.min_elo = None;
        self.speed = None;
        self.structure = None;
        self.result = None;
        self.position = None;
        self.reload(cx);
    }
}

#[cfg(test)]
mod tests {
    use super::{
        GameDbQuery, GameDbSide, GameDbSort, MOST_MOVES, TypedFilters, moves, page_window,
        sort_key, sort_of, speed_of, structure_of, year,
    };
    use crate::STRUCTURES;
    use kchess_contracts::types::Speed;

    #[test]
    fn a_year_is_four_digits() {
        assert_eq!(year(" 1999 "), Some(1999));
        for not_yet in ["199", "19999", "", "abcd", "20 4"] {
            assert_eq!(year(not_yet), None, "{not_yet:?}");
        }
    }

    #[test]
    fn a_number_of_moves_is_whole_and_at_most_the_most_a_field_takes() {
        assert_eq!(moves(" 40 "), Some(40));
        assert_eq!(moves("0"), Some(0));
        assert_eq!(moves(&MOST_MOVES.to_string()), Some(MOST_MOVES));
        assert_eq!(moves(&(MOST_MOVES + 1).to_string()), None);
        assert_eq!(moves("-1"), None);
        assert_eq!(moves("4.5"), None);
    }

    #[test]
    fn the_sort_is_kept_by_its_key_and_an_unknown_one_is_newest_first() {
        for sort in [GameDbSort::Newest, GameDbSort::Oldest, GameDbSort::Rating] {
            assert_eq!(sort_of(sort_key(sort)), sort);
        }
        assert_eq!(sort_of("longest"), GameDbSort::Newest);
    }

    #[test]
    fn a_speed_filter_reads_its_key_and_any_other_is_any_speed() {
        assert_eq!(speed_of("ultraBullet"), Some(Speed::UltraBullet));
        assert_eq!(speed_of("correspondence"), Some(Speed::Correspondence));
        assert_eq!(speed_of("any"), None);
    }

    #[test]
    fn every_pawn_structure_listed_reads_back_with_its_name() {
        for (key, name) in STRUCTURES.iter().skip(1) {
            let structure = structure_of(key);
            assert_eq!(structure.map(|structure| structure.as_str()), Some(*key));
            assert_eq!(
                structure.map(kchess_contracts::types::GameDbStructure::label),
                Some(*name)
            );
        }
        assert_eq!(structure_of("any"), None);
    }

    #[test]
    fn a_page_starts_after_the_pages_before_it() {
        assert_eq!(page_window(0, 50), (0, 50));
        assert_eq!(page_window(3, 20), (60, 20));
        assert_eq!(page_window(usize::MAX, 200).0, u32::MAX);
    }

    #[test]
    fn blank_fields_filter_nothing() {
        let blank = TypedFilters {
            player: "  ".into(),
            event: " ".into(),
            ..TypedFilters::default()
        };
        assert!(!blank.any());
        assert_eq!(
            blank.applied(GameDbSide::White, GameDbQuery::default()),
            GameDbQuery::default()
        );
    }

    #[test]
    fn a_player_is_searched_on_the_side_chosen() {
        let typed = TypedFilters {
            player: " Carlsen ".into(),
            ..TypedFilters::default()
        };
        let query = typed.applied(GameDbSide::Black, GameDbQuery::default());
        assert_eq!(query.player.as_deref(), Some("Carlsen"));
        assert_eq!(query.side, Some(GameDbSide::Black));
        assert!(typed.any() && !typed.more());
    }

    #[test]
    fn a_field_half_typed_counts_as_a_filter_but_narrows_nothing_yet() {
        let typed = TypedFilters {
            from: "19".into(),
            min_moves: "x".into(),
            material: "R".into(),
            ..TypedFilters::default()
        };
        assert!(typed.any() && typed.more());
        let query = typed.applied(GameDbSide::Either, GameDbQuery::default());
        assert_eq!(query.year_from, None);
        assert_eq!(query.min_moves, None);
        assert_eq!(query.material, None);
    }

    #[test]
    fn the_typed_filters_narrow_the_search_and_keep_the_rest() {
        let typed = TypedFilters {
            event: "Hastings".into(),
            from: "2001".into(),
            to: "2010".into(),
            min_moves: "20".into(),
            max_moves: "60".into(),
            material: " R vs B ".into(),
            ..TypedFilters::default()
        };
        let asked = GameDbQuery {
            database: "own".into(),
            min_elo: Some(2400),
            ..GameDbQuery::default()
        };
        let query = typed.applied(GameDbSide::Either, asked);
        assert_eq!(query.database, "own");
        assert_eq!(query.min_elo, Some(2400));
        assert_eq!(query.event.as_deref(), Some("Hastings"));
        assert_eq!((query.year_from, query.year_to), (Some(2001), Some(2010)));
        assert_eq!((query.min_moves, query.max_moves), (Some(20), Some(60)));
        assert_eq!(query.material.as_deref(), Some("R vs B"));
        // No player: no side either.
        assert_eq!(query.side, None);
    }
}

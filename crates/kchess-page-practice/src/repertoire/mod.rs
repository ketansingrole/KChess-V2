//! Repertoire: drill a repertoire. Any saved study is a
//! tree of moves; KChess plays the other side's moves from it (lines due for review first, then
//! favouring the lines you get wrong) and you answer with one of yours. Each line, root to leaf,
//! is scheduled by spaced repetition: a line finished without a mistake comes back later and
//! later, a missed one at once. One chapter can be drilled, or all of them: chapters from the
//! same starting position are one tree. An opening chosen on the Openings page is drilled without a
//! study: its named line, then the explorer's popular moves for a few more.

use crate::prefs::ViewPreference;
use kchess_contracts::types::{Keyed, RepertoireMisses, RepertoireSchedule, Study};
use kchess_ui::space;
use kchess_ui::type_scale;
use std::time::Duration;

use gpui_kit::base::TestSupportExt as _;
use gpui_kit::component::select::{Select, SelectEvent, SelectState};
use gpui_kit::component::{Sizable as _, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use kchess_domain::training::repetition;
use shakmaty::Color;

use super::run;
use crate::board::{Arrow, BoardEvent, BoardState, ChessBoard};
use crate::game::tree::TreeNode;
use crate::settings::{SettingsChanged, SettingsHandle};
use crate::studies::StudyHandle;
use crate::theme::Palette;
use crate::voice::moves::VoiceMoves;
use crate::widgets::{self, Choice};
use draw::{color_pills, comment_note, feedback_banner, help_popover, panel_head};
use kchess_ui_board::game::OpeningChoice;
use kchess_ui_nav::play_layout::{PANEL_MAX, PANEL_MIN, PlayLayout, tab_bar_height};

pub(crate) mod check;
mod choices;
mod draw;
mod drill;
mod lines;
mod make;
mod misses;
pub(crate) mod your_games;
use lines::*;

/// Whether there are game databases but Your games, whether there is Your games, and each
/// player's from Player's games: its id and the name a menu gives them.
type Sources = (bool, bool, Vec<(String, String)>);
/// Your games' database id, as the core names it.
const OWN_DATABASE: &str = "own";
/// The repertoire's value when it is the chosen opening rather than a study.
const OPENING: &str = "opening";
const ALL_CHAPTERS: &str = "all";
/// How far past the named line an opening drill goes, in half-moves…
const EXTRA_PLIES: usize = 6;
/// …and how many positions it asks the explorer about to get there.
const LOOKUP_BUDGET: usize = 16;
const REPLY: Duration = Duration::from_millis(450);
const FIRST_REPLY: Duration = Duration::from_millis(400);
const NEXT_LINE: Duration = Duration::from_millis(1400);

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Ok,
    Wrong,
    Done,
    Info,
}

struct Feedback {
    kind: Kind,
    text: String,
    detail: Option<String>,
}

/// The repertoire trainer's actions, as its buttons offer them.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum RepertoireAction {
    ShowMove,
    Restart,
    Review,
    Forget,
    Save,
}

/// What the trees are built from: the study as last edited, its chapter, the side and the
/// opening.
#[derive(Clone, PartialEq)]
struct Choices {
    edited: Option<serde_json::Number>,
    study: String,
    chapter: String,
    color: Color,
    opening: Option<OpeningChoice>,
}

/// Each player's database (its id, its player's username and its name) with the name its menu
/// item gives the player: their username, or the database's name when two share one.
fn player_names(players: &[(&str, &str, &str)]) -> Vec<(String, String)> {
    players
        .iter()
        .map(|&(id, username, name)| {
            let shared = players
                .iter()
                .filter(|(_, other, _)| other.eq_ignore_ascii_case(username))
                .count()
                > 1;
            (
                id.to_string(),
                if shared { name } else { username }.to_string(),
            )
        })
        .collect()
}

/// What a wrong move is told the repertoire expected: its moves there, or that the line ended.
fn expected_text(expected: &[&str]) -> String {
    if expected.is_empty() {
        "Expected nothing (line ended)".to_string()
    } else {
        format!("Expected {}", expected.join(" or "))
    }
}

pub struct Repertoire {
    studies: Vec<Study>,
    misses: RepertoireMisses,
    /// Every repertoire's spaced-repetition schedule: key → line → card.
    schedule: RepertoireSchedule,
    /// The latest read or write of the misses and schedule, each answered with them whole: an
    /// earlier one answering after it would put back what it replaced (a miss's answer arriving
    /// after Forget mistakes, the misses forgotten).
    misses_read: crate::loading::Epoch,
    /// The line being drilled, when one was chosen (a due line): the opponent's moves follow it.
    target: Option<String>,
    /// Whether this line had a wrong move or a shown one: it is then answered wrong.
    line_missed: bool,
    /// Only due lines come up, until none is left.
    reviewing: bool,
    /// An opening's drill tree, and the opening and side it was built for.
    drill: Option<TreeNode>,
    drill_for: Option<(Option<OpeningChoice>, Color)>,
    preparing: bool,
    note: String,
    drill_task: Option<Task<()>>,
    roots: Vec<TreeNode>,
    /// The position on the board: a tree and the path in it.
    at: Option<(usize, String)>,
    feedback: Option<Feedback>,
    hint: Vec<Arrow>,
    lines: u32,
    correct: u32,
    wrong: u32,
    saving: bool,
    /// A repertoire is being made from games (`make_from_games`).
    making: bool,
    /// The game databases its lines are checked against and made from (`databases`).
    sources: Sources,
    reply: Option<Task<()>>,
    board: Entity<ChessBoard>,
    layout: PlayLayout,
    move_box: crate::game::surface::MoveBox,
    /// Spoken moves, and Show move and Restart line said aloud.
    voice: VoiceMoves,
    study_select: Entity<SelectState<Vec<Choice>>>,
    chapter_select: Entity<SelectState<Vec<Choice>>>,
    /// The selects' items are to be rebuilt as the update under way ends, where there is a window
    /// (`refresh_selects_soon`).
    stale_selects: bool,
    /// The choices the trees were built for: another page (Openings' Train) may change them.
    built_for: Option<Choices>,
    _subscriptions: Vec<Subscription>,
}

impl Repertoire {
    /// What the trainer follows outside itself: the studies, the preferences, the game
    /// databases and the settings.
    fn follow_app(cx: &mut Context<Self>) -> Vec<Subscription> {
        let settings = cx.global::<SettingsHandle>().0.clone();
        vec![
            // Studies saved, renamed or removed anywhere show in the select.
            cx.observe(&cx.global::<StudyHandle>().0.clone(), |this, _, cx| {
                this.studies = Self::studies_of(cx);
                this.refresh_selects_soon(cx);
                this.follow_choices(cx);
                cx.notify();
            }),
            cx.observe_global::<crate::prefs::Preferences>(|this, cx| this.follow_choices(cx)),
            // A database added or removed changes what Check and From games offer.
            cx.observe(
                &cx.global::<kchess_ui_data::game_db::GameDbHandle>()
                    .0
                    .clone(),
                |this, _, cx| {
                    let sources = Self::databases(cx);
                    if sources != this.sources {
                        this.sources = sources;
                        cx.notify();
                    }
                },
            ),
            // The board follows blindfold mode.
            cx.subscribe(&settings, |this, _, _: &SettingsChanged, cx| {
                this.redraw(cx)
            }),
        ]
    }

    pub(crate) fn new(window: &mut Window, cx: &mut Context<Self>) -> Repertoire {
        let board = cx.new(|_| ChessBoard::new(BoardState::start()));
        let (move_box, typed) = crate::game::surface::MoveBox::new(Self::typed_move, window, cx);
        let study_select = cx.new(|cx| SelectState::new(Vec::<Choice>::new(), None, window, cx));
        let chapter_select = cx.new(|cx| SelectState::new(Vec::<Choice>::new(), None, window, cx));
        let trainer = cx.entity().downgrade();
        let voice = crate::voice::handle(cx);
        let mut subscriptions = vec![
            cx.subscribe(&voice, |this, _, event: &crate::voice::VoiceEvent, cx| {
                this.voice_heard(event, cx)
            }),
            cx.observe(&voice, |_, _, cx| cx.notify()),
            // Another window practised a repertoire: its misses and schedule are the profile's.
            crate::core::profile_changes(
                cx,
                &[kchess_contracts::types::ProfileArea::Repertoire],
                move |cx| {
                    trainer
                        .update(cx, |trainer, cx| trainer.load_misses(cx))
                        .ok();
                },
            ),
            cx.subscribe(&board, |this, _, event: &BoardEvent, cx| {
                if let BoardEvent::Move(uci) = event {
                    this.play(uci, cx);
                }
            }),
            typed,
            cx.subscribe(
                &study_select,
                |this, _, event: &SelectEvent<Vec<Choice>>, cx| {
                    if let SelectEvent::Confirm(Some(value)) = event {
                        crate::prefs::set(
                            cx,
                            ViewPreference::RepertoireStudy(Some(value.to_string())),
                        );
                        this.refresh_selects_soon(cx);
                        this.rebuild(cx);
                    }
                },
            ),
            cx.subscribe(
                &chapter_select,
                |this, _, event: &SelectEvent<Vec<Choice>>, cx| {
                    if let SelectEvent::Confirm(Some(value)) = event {
                        crate::prefs::set(
                            cx,
                            ViewPreference::RepertoireChapter(Some(value.to_string())),
                        );
                        this.rebuild(cx);
                    }
                },
            ),
        ];
        subscriptions.extend(Self::follow_app(cx));
        let mut drill = Repertoire {
            studies: Self::studies_of(cx),
            misses: Keyed::default(),
            schedule: Keyed::default(),
            misses_read: crate::loading::Epoch::default(),
            target: None,
            line_missed: false,
            reviewing: false,
            drill: None,
            drill_for: None,
            preparing: false,
            note: String::new(),
            drill_task: None,
            roots: Vec::new(),
            at: None,
            feedback: None,
            hint: Vec::new(),
            lines: 0,
            correct: 0,
            wrong: 0,
            saving: false,
            making: false,
            sources: Self::databases(cx),
            reply: None,
            board,
            layout: PlayLayout::under(tab_bar_height::<crate::Tab>),
            move_box,
            voice: VoiceMoves::new(crate::voice::VoiceSource::Repertoire, cx),
            study_select,
            chapter_select,
            stale_selects: false,
            built_for: None,
            _subscriptions: subscriptions,
        };
        drill.refresh_selects(window, cx);
        drill.load_misses(cx);
        drill.rebuild(cx);
        drill
    }

    /// The opening whose drill tree is built, when one is drilled.
    #[cfg(any(test, feature = "test-support"))]
    pub fn drilled_opening(&self) -> Option<&str> {
        let (opening, _) = self.drill_for.as_ref()?;
        opening.as_ref().map(|opening| opening.name.as_str())
    }

    /// How many repertoires have missed moves.
    #[cfg(any(test, feature = "test-support"))]
    pub fn missed_repertoires(&self) -> usize {
        self.misses.len()
    }
}

impl Render for Repertoire {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = *cx.global::<Palette>();
        let opening = Self::opening(cx);
        if self.studies.is_empty() && opening.is_none() {
            return self.render_nothing(window, &palette, cx);
        }
        let drills_opening = Self::drills_opening(cx);
        let color = Self::color(cx);
        let your_turn = self.your_turn(cx);
        // The board's column: the board and the move box's row, once a line is on the board.
        let around = if self.at.is_some() {
            widgets::MOVE_BOX_ROW
        } else {
            px(0.)
        };
        let (board_size, panel_height) = self.layout.board_and_panel(around, window);
        let board_column = v_flex()
            .id("repertoire-column")
            .test_support()
            .w(board_size)
            .flex_none()
            .gap(widgets::STACK_GAP);
        let board_column = self.with_board(board_column, drills_opening, your_turn, &palette, cx);
        let help = help_popover(drills_opening);
        let chapters = self.study(cx).map_or(0, |study| study.chapters.len());
        let summary = self.summary(cx);
        let schedule = schedule_text(&summary, kchess_games::now_ms() as f64);
        let panel = widgets::side_panel(&palette)
            .id("repertoire-panel")
            .test_support()
            .h(panel_height)
            .flex_1()
            .min_w(PANEL_MIN)
            .max_w(PANEL_MAX)
            .gap(space::M)
            .child(panel_head(help, &palette, cx))
            .child(run::field(
                "Lines from",
                Select::new(&self.study_select)
                    .small()
                    .placeholder("Choose an opening or study")
                    .accessibility_label("Lines from"),
                &palette,
            ))
            .when(!drills_opening && chapters > 1, |panel| {
                panel.child(run::field(
                    "Chapter",
                    Select::new(&self.chapter_select)
                        .small()
                        .accessibility_label("Chapter"),
                    &palette,
                ))
            })
            .child(run::field(
                "You play",
                color_pills(color, &palette, cx),
                &palette,
            ))
            .when(drills_opening && self.preparing, |panel| {
                panel.child(widgets::loading("Loading popular replies…", &palette))
            })
            .children(self.opening_note(drills_opening, &palette))
            .children(
                self.feedback
                    .as_ref()
                    .filter(|_| self.at.is_some())
                    .map(feedback_banner),
            )
            .child(div().text_size(type_scale::HEADLINE).child(self.tally()))
            .children(schedule.map(|text| {
                div()
                    .id("repertoire-due")
                    .test_support()
                    .aria_label(SharedString::from(text.clone()))
                    .text_size(type_scale::HEADLINE)
                    .text_color(palette.text_muted)
                    .child(text)
            }))
            .child(self.render_actions(drills_opening, your_turn, summary.due, &palette, cx))
            .children(
                self.node_comment()
                    .filter(|text| !text.is_empty())
                    .map(|text| comment_note(text, &palette)),
            );
        div()
            .size_full()
            .child(
                self.layout
                    .render("repertoire", board_column, panel, window, cx),
            )
            .into_any_element()
    }
}

/// Practice → Repertoire on a study.
pub(crate) fn train_study(id: String, window: &mut Window, cx: &mut App) {
    kchess_ui_nav::link::follow(kchess_ui_nav::link::Link::TrainStudy(id), window, cx);
}

/// The repertoire the Openings tab drills next: study `id`'s, or with `color` its lines for that
/// side from every chapter, where its due lines come first.
pub(crate) fn choose_study(id: String, color: Option<Color>, cx: &mut App) {
    crate::prefs::set(cx, ViewPreference::RepertoireStudy(Some(id)));
    let Some(color) = color else {
        return;
    };
    crate::prefs::set(
        cx,
        ViewPreference::RepertoireColor(Some(kchess_domain::color::name(color).to_string())),
    );
    crate::prefs::set(
        cx,
        ViewPreference::RepertoireChapter(Some(ALL_CHAPTERS.to_string())),
    );
}

/// The repertoire the Openings tab drills next: an opening's line (`Link::TrainOpening`).
pub(crate) fn choose_opening(choice: kchess_ui_board::game::OpeningChoice, cx: &mut App) {
    crate::prefs::set(cx, ViewPreference::RepertoireOpening(Some(choice)));
    crate::prefs::set(
        cx,
        ViewPreference::RepertoireStudy(Some("opening".to_string())),
    );
}

#[cfg(test)]
mod tests {
    use super::{
        Keyed, Kind, RepertoireAction, TreeNode, due_in, expected_text, leads_to, pick_weak,
        player_names, same_move_at, schedule_text, study_roots, to_play, weakness,
    };
    use kchess_contracts::calls;
    use kchess_contracts::types::{Library, StudyChapter as Chapter};
    use serde_json::json;

    /// A player's menu item names them by their username, or by the database's name when another
    /// database is of the same player, whatever the letter case.
    #[test]
    fn players_sharing_a_name_are_told_apart_by_their_databases() {
        assert_eq!(
            player_names(&[
                ("1", "Magnus", "Carlsen blitz"),
                ("2", "magnus", "Carlsen classical"),
                ("3", "Hikaru", "Nakamura"),
            ]),
            [
                ("1".to_string(), "Carlsen blitz".to_string()),
                ("2".to_string(), "Carlsen classical".to_string()),
                ("3".to_string(), "Hikaru".to_string()),
            ]
        );
        assert!(player_names(&[]).is_empty());
    }

    #[test]
    fn a_wrong_move_is_told_what_was_expected() {
        assert_eq!(expected_text(&["Nf3", "Nc3"]), "Expected Nf3 or Nc3");
        assert_eq!(expected_text(&[]), "Expected nothing (line ended)");
    }

    /// A line of a study, drilled as White: the opponent's replies come by themselves, a move
    /// outside the repertoire is refused, counted and kept as a miss, a shown move marks the line
    /// missed, and the line ends reviewed in the schedule.
    #[gpui_kit::test]
    fn a_study_line_is_drilled_to_its_end(cx: &mut gpui_kit::TestAppContext) {
        use gpui_kit::AppContext as _;
        let (mut app, script) = kchess_ui_board::testing::Started::scripted(cx);
        script
            .answer::<calls::PracticeLibrary>(Library::default())
            .answer::<calls::RecordRepertoireMiss>(Default::default())
            .answer::<calls::ReviewRepertoireLine>(Default::default());
        let library: Library = serde_json::from_value(json!({
            "studies": [{
                "id": "s1", "name": "Italian", "pgn": "", "updatedAt": 1,
                "chapters": [{ "id": "c1", "name": "Main", "pgn": "1. e4 e5 2. Nf3" }],
            }],
            "games": [], "mistakes": [], "sessions": {}, "joinedTournaments": [],
            "repertoireMisses": {}, "repertoireSchedule": {},
        }))
        .expect("a library");
        let trainer = app.with_window(|window, cx| {
            crate::studies::init(&library, cx);
            crate::prefs::set(
                cx,
                crate::prefs::ViewPreference::RepertoireStudy(Some("s1".into())),
            );
            cx.new(|cx| super::Repertoire::new(window, cx))
        });
        app.cx().run_until_parked();
        let wait = |app: &mut kchess_ui_board::testing::Started| {
            app.cx()
                .executor()
                .advance_clock(std::time::Duration::from_secs(2));
            app.cx().run_until_parked();
        };
        app.with_window(|_, cx| {
            trainer.update(cx, |trainer, cx| {
                assert_eq!(trainer.roots.len(), 1, "the chapter's line");
                assert!(trainer.your_turn(cx), "White starts");
                assert_eq!(
                    trainer.actions(cx),
                    [RepertoireAction::ShowMove, RepertoireAction::Restart]
                );
                trainer.play("e2e4", cx);
                assert_eq!(trainer.correct, 1);
                assert!(!trainer.your_turn(cx), "the reply comes");
            })
        });
        wait(&mut app);
        app.with_window(|_, cx| {
            trainer.update(cx, |trainer, cx| {
                assert!(trainer.your_turn(cx), "Black replied");
                trainer.play("d2d4", cx);
                assert_eq!((trainer.correct, trainer.wrong), (1, 1));
                let feedback = trainer.feedback.as_ref().expect("feedback");
                assert!(feedback.kind == Kind::Wrong);
                assert_eq!(feedback.detail.as_deref(), Some("Expected Nf3"));
                assert_eq!(trainer.hint_shown(), 1, "the expected move is drawn");
                assert!(trainer.has_misses(cx));
                assert!(trainer.actions(cx).contains(&RepertoireAction::Forget));
                trainer.show_answer(cx);
                assert!(trainer.line_missed);
                trainer.play("g1f3", cx);
                assert_eq!((trainer.correct, trainer.lines), (2, 1), "the line ends");
                let feedback = trainer.feedback.as_ref().expect("feedback");
                assert_eq!(feedback.text, "End of this line");
            })
        });
        wait(&mut app);
        assert_eq!(script.count::<calls::RecordRepertoireMiss>(), 1);
        let reviewed = script.calls::<calls::ReviewRepertoireLine>();
        assert_eq!(reviewed.len(), 1, "{reviewed:?}");
        assert_eq!(
            reviewed[0][2], false,
            "a line with a miss is answered wrong"
        );
        app.with_window(|_, cx| {
            let trainer = trainer.read(cx);
            assert!(trainer.your_turn(cx), "the next line starts");
            assert!(!trainer.line_missed);
        });
    }
    use kchess_domain::training::repertoire_lines::merge;
    use kchess_domain::training::repetition::Summary;
    use shakmaty::Color;

    fn chapter(pgn: &str) -> Chapter {
        Chapter {
            id: pgn.into(),
            name: pgn.into(),
            pgn: pgn.into(),
        }
    }

    /// The opponent's reply that ended a line left the board on the player's turn: a move in
    /// the pause before the next line counted as wrong ("Expected nothing (line ended)") and
    /// marked the position as missed.
    #[test]
    fn a_finished_line_has_nothing_to_play() {
        let roots = study_roots(&[chapter("1. e4 e5")]);
        let e4 = &roots[0].children[0];
        let e5 = &e4.children[0];
        assert!(to_play(&roots[0], Color::White));
        assert!(to_play(e4, Color::Black));
        assert!(!to_play(e5, Color::White));
        assert!(!to_play(e5, Color::Black));
    }

    #[test]
    fn castling_either_way_is_the_same_move() {
        let castles = "r3k2r/8/8/8/8/8/8/R3K2R w KQkq - 0 1";
        assert!(same_move_at(castles, "e1h1", "e1g1"));
        assert!(!same_move_at(castles, "e1g1", "e1c1"));
        let black = "r3k2r/8/8/8/8/8/8/R3K2R b KQkq - 0 1";
        assert!(same_move_at(black, "e8c8", "e8a8"));
    }

    /// A rook's move from e1 to h1 was taken for the repertoire's Rg1, as if it castled.
    #[test]
    fn a_rook_move_is_not_castling() {
        assert!(!same_move_at(
            "1k6/8/8/8/8/8/8/K3R3 w - - 0 1",
            "e1h1",
            "e1g1"
        ));
    }

    #[test]
    fn missed_lines_come_up_more_often() {
        let mut tree = TreeNode::new(None);
        let e4 = tree.add_move("", "e2e4").unwrap();
        tree.add_move("", "d2d4").unwrap();
        let fen = tree.node_at(&e4).fen.clone();
        let table = Keyed(vec![(fen, serde_json::Number::from(3))]);
        let children: Vec<&TreeNode> = tree.children.iter().collect();
        assert_eq!(weakness(children[0], Some(&table)), 3.);
        // Weights 7 and 1: draws below 7/8 pick the weak line.
        assert_eq!(pick_weak(&children, Some(&table), 0.8), Some(0));
        assert_eq!(pick_weak(&children, Some(&table), 0.9), Some(1));
        assert_eq!(pick_weak(&[], Some(&table), 0.5), None);
        let mut other = TreeNode::new(None);
        other.add_move("", "c2c4").unwrap();
        merge(&mut tree, other);
        assert_eq!(tree.children.len(), 3);
    }

    #[test]
    fn a_path_leads_to_the_lines_through_it() {
        assert!(leads_to("e2e4", "e2e4 e7e5"));
        assert!(leads_to("e2e4 e7e5", "e2e4 e7e5"));
        assert!(!leads_to("e2e4 e7e6", "e2e4 e7e5 g1f3"));
    }

    #[test]
    fn the_schedule_reads_as_due_lines_or_the_next_one() {
        let now = 1_000_000_000.;
        let summary = |due, next_due| Summary {
            due,
            new: 0,
            next_due,
        };
        assert_eq!(schedule_text(&summary(0, None), now), None);
        assert_eq!(
            schedule_text(&summary(1, Some(now)), now).as_deref(),
            Some("1 line due")
        );
        assert_eq!(
            schedule_text(&summary(3, None), now).as_deref(),
            Some("3 lines due")
        );
        assert_eq!(
            schedule_text(&summary(0, Some(now + 86_400_000.)), now).as_deref(),
            Some("Next line due in 1 day")
        );
        assert_eq!(due_in(now + 30_000., now), "in 1 min");
        assert_eq!(due_in(now + 3. * 3_600_000., now), "in 3 h");
        assert_eq!(due_in(now + 6. * 86_400_000., now), "in 6 days");
    }
}

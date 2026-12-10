//! Download strong Lichess games: the dialog that asks how strong (both players rated at least
//! a floor) and which month of Lichess's rated games, and says how large that month's download
//! is. The month is read as it downloads and only its strong games are kept, in the floor's own
//! database; the download then runs as the page's import does, its progress on the import card.

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::select::{Select, SelectEvent, SelectState};
use gpui_kit::component::{Disableable as _, Sizable as _, WindowExt as _, v_flex};
use gpui_kit::*;
use kchess_contracts::calls;
use kchess_contracts::check::LichessMonth;
use kchess_contracts::types::{LichessArchive, LichessGames, LichessGamesFields};
use kchess_ui::dialog_size::DialogSize;
use kchess_ui::direction::h_flex;
use kchess_ui::space;
use kchess_ui::text;
use kchess_ui_app::log::ResultExt as _;
use kchess_ui_board::widgets;

use crate::core::AppCore;
use crate::game_db::GameDbHandle;
use crate::loading::Loading;
use crate::theme::Palette;
use crate::widgets::Choice;

/// The floors offered: the rating both players had at least.
const RATINGS: [(u32, kchess_ui::text::Message); 4] = [
    (2000, text::database::BOTH_2000),
    (2200, text::database::BOTH_2200),
    (2400, text::database::BOTH_2400),
    (2500, text::database::BOTH_2500),
];
pub(crate) const RATING: u32 = 2400;

fn month_label(month: &str) -> String {
    let named = month.split_once('-').and_then(|(year, number)| {
        kchess_ui::dates::month_format(
            year.parse().ok()?,
            number.parse().ok()?,
            kchess_ui::locale::Form::LongMonthYear,
        )
    });
    named.unwrap_or_else(|| month.to_string())
}

/// The months of `archive` that the database of games rated `rating` and up lacks, newest first.
fn missing_months(archive: &LichessArchive, rating: u32) -> Vec<String> {
    let held = archive
        .held
        .iter()
        .find(|held| held.min_rating == rating)
        .map(|held| held.months.as_slice())
        .unwrap_or_default();
    archive
        .months
        .iter()
        .filter(|month| !held.contains(month))
        .cloned()
        .collect()
}

/// Opens the dialog for the floor `rating` (a Lichess database's, to add a month to it), or the
/// usual one.
pub(crate) fn open(rating: Option<u32>, window: &mut Window, cx: &mut App) {
    let dialog = cx.new(|cx| LichessDialog::new(rating.unwrap_or(RATING), window, cx));
    widgets::open_dialog(window, cx, move |dialog_box, _, _| {
        dialog_box
            .title(text::database::DOWNLOAD_LICHESS_GAMES)
            .w(DialogSize::Small)
            .child(dialog.clone())
    });
}

pub(crate) struct LichessDialog {
    rating: u32,
    rating_select: Entity<SelectState<Vec<Choice>>>,
    month_select: Entity<SelectState<Vec<Choice>>>,
    /// Lichess's months, once read.
    archive: Option<LichessArchive>,
    months: Loading,
    /// The month chosen, and how many bytes it downloads once Lichess says.
    month: Option<String>,
    size: Option<u64>,
    sizing: Option<Task<()>>,
    error: Option<kchess_contracts::said::Said>,
    _subscriptions: Vec<Subscription>,
}

impl LichessDialog {
    fn new(rating: u32, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let ratings = |_: &App| -> Vec<Choice> {
            RATINGS
                .iter()
                .map(|(value, label)| Choice::new(value.to_string(), *label))
                .collect()
        };
        let rating_select = cx.new(|cx| kchess_ui::relabel::select(ratings, None, window, cx));
        rating_select.update(cx, |state, cx| {
            state.set_selected_value(&SharedString::from(rating.to_string()), window, cx)
        });
        let month_select = cx.new(|cx| SelectState::new(Vec::<Choice>::new(), None, window, cx));
        let _subscriptions = vec![
            cx.subscribe_in(
                &rating_select,
                window,
                |this, _, event: &SelectEvent<Vec<Choice>>, window, cx| {
                    if let SelectEvent::Confirm(Some(value)) = event
                        && let Ok(rating) = value.parse()
                    {
                        this.rating = rating;
                        this.show_months(window, cx);
                    }
                },
            ),
            cx.subscribe(
                &month_select,
                |this, _, event: &SelectEvent<Vec<Choice>>, cx| {
                    if let SelectEvent::Confirm(Some(value)) = event {
                        this.choose_month(Some(value.to_string()), cx);
                    }
                },
            ),
        ];
        let mut dialog = LichessDialog {
            rating,
            rating_select,
            month_select,
            archive: None,
            months: Loading::default(),
            month: None,
            size: None,
            sizing: None,
            error: None,
            _subscriptions,
        };
        dialog.load_months(window, cx);
        dialog
    }

    fn load_months(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let turn = self.months.start();
        let request = cx.global::<AppCore>().lookup(calls::GameDbLichessMonths {});
        let task = cx.spawn_in(window, async move |this, cx| {
            let answer = request.await;
            this.update_in(cx, |this, window, cx| {
                if !this.months.settle(turn, "game-db", &answer) {
                    return;
                }
                if let Ok(archive) = answer {
                    this.archive = Some(archive);
                    this.show_months(window, cx);
                }
                cx.notify();
            })
            .ok();
        });
        self.months.hold(task);
    }

    /// The months the floor's database lacks, newest first.
    fn open_months(&self) -> Vec<String> {
        self.archive
            .as_ref()
            .map(|archive| missing_months(archive, self.rating))
            .unwrap_or_default()
    }

    /// Lists the months the floor's database lacks, the newest of them chosen.
    fn show_months(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let months = self.open_months();
        let choices: Vec<Choice> = months
            .iter()
            .map(|month| Choice::new(month.clone(), month_label(month)))
            .collect();
        let chosen = self
            .month
            .clone()
            .filter(|month| months.contains(month))
            .or_else(|| months.first().cloned());
        self.month_select.update(cx, |state, cx| {
            state.set_items(choices, window, cx);
            if let Some(month) = &chosen {
                state.set_selected_value(&SharedString::from(month.clone()), window, cx);
            }
        });
        self.choose_month(chosen, cx);
    }

    /// Chooses `month`, and asks how large it is.
    fn choose_month(&mut self, month: Option<String>, cx: &mut Context<Self>) {
        self.error = None;
        if month != self.month || self.size.is_none() {
            self.size = None;
            self.sizing = month.clone().map(|month| {
                let request = cx.global::<AppCore>().request(calls::build(|| {
                    Ok(calls::GameDbLichessSize {
                        month: LichessMonth::new(month)?,
                    })
                }));
                cx.spawn(async move |this, cx| {
                    let size = request.await.warn_on_err().flatten();
                    this.update(cx, |this, cx| {
                        this.size = size;
                        cx.notify();
                    })
                    .ok();
                })
            });
        }
        self.month = month;
        cx.notify();
    }

    /// Starts the download, once the request is one the core takes, and closes the dialog: its
    /// progress shows on the page.
    fn download(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let request = LichessGames::new(LichessGamesFields {
            month: self.month.clone(),
            min_rating: self.rating,
        });
        let request = match request.map_err(|refusal| refusal.said) {
            Ok(request) => request,
            Err(refusal) => {
                self.error = Some(refusal);
                cx.notify();
                return;
            }
        };
        window.close_dialog(cx);
        kchess_ui_data::game_db::with_room(
            self.size,
            text::database::DOWNLOAD_ANYWAY.as_str(),
            window,
            cx,
            move |_, cx| {
                let db = cx.global::<GameDbHandle>().0.clone();
                db.update(cx, |db, cx| db.install_lichess(request.clone(), cx));
            },
        );
    }
}

impl Render for LichessDialog {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = *cx.global::<Palette>();
        let busy = cx.global::<GameDbHandle>().0.read(cx).busy(cx);
        let loaded = self.archive.is_some();
        let complete = loaded && self.month.is_none();
        let label = match self.size {
            Some(bytes) => SharedString::from(text::database::download(widgets::format_bytes(
                bytes as f64,
            ))),
            None => text::database::DOWNLOAD_2.text(),
        };
        let month: AnyElement = if self.months.busy() {
            widgets::loading(text::database::LOADING_MONTHS, &palette).into_any_element()
        } else if complete {
            widgets::caption(text::database::EVERY_MONTH_IS_IN_THIS_DATABASE, &palette)
                .into_any_element()
        } else {
            div()
                .w(px(200.))
                .child(
                    Select::new(&self.month_select)
                        .small()
                        .accessibility_label(text::database::MONTH)
                        .disabled(!loaded),
                )
                .into_any_element()
        };
        let error = self
            .error
            .as_ref()
            .map(|error| SharedString::from(text::said(error)))
            .or_else(|| self.months.error())
            .map(|error| ("lichess-error", error));
        v_flex()
            .gap(space::M)
            .child(
                h_flex().gap(space::S).child(
                    div().w(px(200.)).child(
                        Select::new(&self.rating_select)
                            .small()
                            .accessibility_label(text::database::PLAYERS_RATED),
                    ),
                ),
            )
            .child(month)
            // Why a download of some 30 GB keeps so few games.
            .child(widgets::caption(
                text::database::ONLY_RATED_GAMES_OF_TWO_PLAYERS,
                &palette,
            ))
            .child(widgets::dialog_footer(
                error,
                None,
                [
                    Button::new("lichess-cancel")
                        .ghost()
                        .label(text::CANCEL)
                        .on_click(|_, window, cx| window.close_dialog(cx))
                        .into_any_element(),
                    Button::new("lichess-download")
                        .primary()
                        .icon(kchess_ui::icon("download"))
                        .label(label)
                        // One download runs at a time.
                        .disabled(busy || self.month.is_none())
                        .on_click(cx.listener(|this, _, window, cx| this.download(window, cx)))
                        .into_any_element(),
                ],
                &palette,
            ))
    }
}

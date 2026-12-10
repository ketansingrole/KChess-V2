//! Every shared widget drawn with sample content, as Zed's component preview shows its components:
//! a change to a widget is seen everywhere it looks, in the current theme, without finding a page
//! that draws it in each state. A development build opens it from Quick Pick ("Component
//! gallery"); its test draws every sample in a light and a dark theme.
//!
//! A new shared widget adds its samples to `samples`, one for each state a page draws it in.

use crate::space;
use gpui_kit::base::TestSupportExt as _;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::*;

use crate::icon;
use crate::theme::Palette;
use crate::widgets::{self, Look, Pill, StatusBanner, Tone};

/// One widget in one state, under the group it is listed in.
pub struct Sample {
    pub group: &'static str,
    pub name: &'static str,
    pub draw: fn(&Palette) -> AnyElement,
}

/// The gallery's window: every sample, by group, in the current theme.
pub struct Gallery {
    samples: Vec<Sample>,
}

impl Gallery {
    /// The gallery of `samples`: this crate's (`samples`), and any the app adds after them.
    pub fn new(samples: Vec<Sample>) -> Gallery {
        Gallery { samples }
    }
}

impl Render for Gallery {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = *cx.global::<Palette>();
        let mut column = v_flex()
            .id("gallery")
            .size_full()
            .overflow_y_scroll()
            .p(space::XXL)
            .gap(space::XL)
            .bg(palette.bg)
            .text_color(palette.text);
        let mut group = None;
        let mut groups = 0usize;
        for (index, sample) in self.samples.iter().enumerate() {
            if group != Some(sample.group) {
                group = Some(sample.group);
                column = column.child(
                    div()
                        .id(("group", groups))
                        .test_support()
                        .child(widgets::heading(sample.group, &palette)),
                );
                groups += 1;
            }
            column = column.child(
                v_flex()
                    .id(("sample", index))
                    .test_support()
                    .gap(space::S)
                    .child(widgets::hint(sample.name, &palette))
                    .child(
                        div()
                            .id(("drawn", index))
                            .test_support()
                            .child((sample.draw)(&palette)),
                    ),
            );
        }
        column
    }
}

fn nothing(_: usize, _: &mut Window, _: &mut App) {}

fn tabs() -> Vec<(Option<gpui_kit::component::Icon>, SharedString)> {
    vec![
        (Some(icon("swords")), crate::text::ui::GAMES.text()),
        (Some(icon("trophy")), crate::text::ui::TOURNAMENTS.text()),
        (None, crate::text::ui::STUDIES.text()),
    ]
}

fn pills() -> Vec<Pill> {
    let pill = |label: &'static str, badge: Option<&'static str>, disabled| Pill {
        icon: None,
        label: SharedString::new_static(label),
        badge: badge.map(SharedString::new_static),
        disabled,
    };
    vec![
        pill(crate::text::ui::ALL.as_str(), None, false),
        pill(crate::text::ui::RATED.as_str(), Some("12"), false),
        pill(crate::text::ui::CASUAL.as_str(), None, false),
        pill(crate::text::ui::CORRESPONDENCE.as_str(), None, true),
    ]
}

/// This crate's widgets, each in the states the pages draw it in.
pub fn samples() -> Vec<Sample> {
    [
        text_samples(),
        badge_and_button_samples(),
        pill_samples(),
        status_samples(),
        surface_samples(),
    ]
    .into_iter()
    .flatten()
    .collect()
}

/// Headings, hints and details.
fn text_samples() -> Vec<Sample> {
    vec![
        Sample {
            group: crate::text::ui::TEXT.as_str(),
            name: crate::text::ui::HEADING_AND_HINT.as_str(),
            draw: |palette| {
                v_flex()
                    .gap(space::XS)
                    .child(widgets::heading(crate::text::ui::RECENT_GAMES, palette))
                    .child(widgets::hint(
                        crate::text::ui::YOUR_LAST_20_GAMES_ON_THIS,
                        palette,
                    ))
                    .into_any_element()
            },
        },
        Sample {
            group: crate::text::ui::TEXT.as_str(),
            name: crate::text::ui::SECTION_TITLE_WITH_A_COUNT.as_str(),
            draw: |palette| {
                widgets::section_title(
                    crate::text::ui::STUDIES.as_str(),
                    Some("12".into()),
                    palette,
                )
                .into_any_element()
            },
        },
        Sample {
            group: crate::text::ui::TEXT.as_str(),
            name: crate::text::ui::DOTTED_DETAILS.as_str(),
            draw: |_| {
                widgets::dotted([
                    "3+2",
                    crate::text::ui::RATED.as_str(),
                    crate::text::ui::BLITZ.as_str(),
                ])
                .into_any_element()
            },
        },
    ]
}

/// Badges and buttons.
fn badge_and_button_samples() -> Vec<Sample> {
    vec![
        Sample {
            group: crate::text::ui::BADGES.as_str(),
            name: crate::text::ui::EVERY_LOOK.as_str(),
            draw: |palette| {
                let looks = [
                    (crate::text::ui::WON, Look::Success),
                    (crate::text::ui::LOST, Look::Error),
                    (crate::text::ui::LOW_TIME, Look::Warning),
                    (crate::text::ui::NEW, Look::Primary),
                    (crate::text::ui::LIVE, Look::Info),
                    (crate::text::ui::CASUAL, Look::NeutralSoft),
                    (crate::text::ui::DRAFT, Look::NeutralSubtle),
                ];
                h_flex()
                    .flex_wrap()
                    .gap(space::S)
                    .children(
                        looks
                            .into_iter()
                            .map(|(label, look)| widgets::badge(label, look, palette)),
                    )
                    .into_any_element()
            },
        },
        Sample {
            group: crate::text::ui::BADGES.as_str(),
            name: crate::text::ui::WITH_AN_ICON.as_str(),
            draw: |palette| {
                widgets::icon_badge(
                    icon("trophy"),
                    crate::text::ui::ARENA,
                    Look::Primary,
                    palette,
                )
                .into_any_element()
            },
        },
        Sample {
            group: crate::text::ui::BUTTONS.as_str(),
            name: crate::text::ui::TRY_AGAIN_AND_A_TEXT_BUTTON.as_str(),
            draw: |_| {
                h_flex()
                    .gap(space::S)
                    .child(widgets::try_again("gallery-try-again"))
                    .child(
                        widgets::text_button("gallery-text-button")
                            .label(crate::text::ui::SHOW_ALL),
                    )
                    .into_any_element()
            },
        },
    ]
}

/// Pills in each of their forms.
fn pill_samples() -> Vec<Sample> {
    vec![
        Sample {
            group: crate::text::ui::PILLS.as_str(),
            name: crate::text::ui::TABS.as_str(),
            draw: |palette| {
                widgets::pill_tabs("gallery-tabs", tabs(), 0, nothing, palette).into_any_element()
            },
        },
        Sample {
            group: crate::text::ui::PILLS.as_str(),
            name: crate::text::ui::A_SETTINGS_CHOICES.as_str(),
            draw: |palette| {
                widgets::setting_pills("gallery-setting", tabs(), 1, nothing, palette)
                    .into_any_element()
            },
        },
        Sample {
            group: crate::text::ui::PILLS.as_str(),
            name: crate::text::ui::COMPACT_WITH_A_COUNT_AND_A.as_str(),
            draw: |palette| {
                widgets::pills("gallery-pills", pills(), 1, nothing, true, palette)
                    .into_any_element()
            },
        },
        Sample {
            group: crate::text::ui::PILLS.as_str(),
            name: crate::text::ui::IN_A_HEADER.as_str(),
            draw: |palette| {
                widgets::header_pills("gallery-header", pills(), 0, nothing, palette)
                    .into_any_element()
            },
        },
        Sample {
            group: crate::text::ui::PILLS.as_str(),
            name: crate::text::ui::WRAPPING.as_str(),
            draw: |palette| {
                widgets::wrapping_pills("gallery-wrapping", pills(), 2, nothing, palette)
                    .into_any_element()
            },
        },
    ]
}

/// Status banners and loading states.
fn status_samples() -> Vec<Sample> {
    vec![
        Sample {
            group: crate::text::ui::STATUS.as_str(),
            name: crate::text::ui::BANNERS_IN_EVERY_TONE.as_str(),
            draw: |_| {
                let banner = |tone, glyph, title: &'static str| {
                    StatusBanner::new(tone, icon(glyph), SharedString::new_static(title))
                };
                v_flex()
                    .gap(space::S)
                    .child(StatusBanner::turn(crate::text::ui::WHITE_TO_MOVE.into()))
                    .child(
                        banner(Tone::Plain, "circle-dot", "Waiting for your opponent").busy(true),
                    )
                    .child(
                        banner(Tone::Win, "trophy", "You won")
                            .detail(crate::text::ui::CHECKMATE_8_RATING.into()),
                    )
                    .child(
                        banner(Tone::Loss, "flag", "You lost")
                            .detail(crate::text::ui::ON_TIME.into()),
                    )
                    .child(banner(Tone::Alert, "terminal", "Connection lost"))
                    .into_any_element()
            },
        },
        Sample {
            group: crate::text::ui::STATUS.as_str(),
            name: crate::text::ui::LOADING_AND_A_FAILURE_TO_RETRY.as_str(),
            draw: |palette| {
                v_flex()
                    .gap(space::S)
                    .child(widgets::loading(crate::text::ui::LOADING_GAMES, palette))
                    .child(widgets::retry_line(
                        "gallery-retry",
                        crate::text::ui::THE_GAMES_COULD_NOT_BE_LOADED,
                        palette.error,
                        |_, _, _| {},
                    ))
                    .into_any_element()
            },
        },
        Sample {
            group: crate::text::ui::STATUS.as_str(),
            name: crate::text::ui::A_CARD_LOADING_ITS_ROWS.as_str(),
            draw: |palette| {
                widgets::card(palette)
                    .gap(space::S)
                    .child(widgets::heading(crate::text::ui::RECENT_GAMES, palette))
                    .child(widgets::loading_rows(
                        "gallery-loading-rows",
                        crate::text::ui::LOADING_GAMES,
                        3,
                        palette,
                    ))
                    .into_any_element()
            },
        },
        Sample {
            group: crate::text::ui::STATUS.as_str(),
            name: crate::text::ui::A_PAGE_LOADING_ITS_CARDS.as_str(),
            draw: |palette| {
                widgets::loading_cards(
                    "gallery-loading-cards",
                    crate::text::ui::LOADING_INSIGHTS,
                    2,
                    palette,
                )
                .into_any_element()
            },
        },
    ]
}

/// Surfaces and results.
fn surface_samples() -> Vec<Sample> {
    vec![
        Sample {
            group: crate::text::ui::SURFACES.as_str(),
            name: crate::text::ui::CARD_AND_SIDE_PANEL.as_str(),
            draw: |palette| {
                h_flex()
                    .gap(space::L)
                    .items_start()
                    .child(
                        widgets::card(palette)
                            .w(px(240.))
                            .child(widgets::heading(crate::text::ui::A_CARD, palette)),
                    )
                    .child(
                        widgets::side_panel(palette)
                            .w(px(240.))
                            .child(widgets::heading(crate::text::ui::A_SIDE_PANEL, palette))
                            .child(widgets::hint(crate::text::ui::ITS_PARTS_STACK, palette)),
                    )
                    .into_any_element()
            },
        },
        Sample {
            group: crate::text::ui::SURFACES.as_str(),
            name: crate::text::ui::EMPTY_STATE.as_str(),
            draw: |palette| {
                widgets::empty_state(
                    icon("book-open"),
                    crate::text::ui::NO_STUDIES_YET,
                    crate::text::ui::IMPORT_A_PGN_TO_START_ONE,
                    palette,
                )
                .into_any_element()
            },
        },
        Sample {
            group: crate::text::ui::RESULTS.as_str(),
            name: crate::text::ui::A_RESULT_ROW.as_str(),
            draw: |palette| {
                widgets::result_row(crate::text::ui::AS_WHITE, None, (12., 3., 5.), palette)
                    .into_any_element()
            },
        },
    ]
}

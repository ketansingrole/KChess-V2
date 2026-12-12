//! Every shared widget drawn with sample content, as Zed's component preview shows its components:
//! a change to a widget is seen everywhere it looks, in the current theme, without finding a page
//! that draws it in each state. A development build opens it from Quick Pick ("Component
//! gallery"); its test draws every sample in a light and a dark theme.
//!
//! A new shared widget adds its samples to `samples`, one for each state a page draws it in.

use crate::direction::h_flex;
use crate::relabel::Placeholder as _;
use crate::space;
use gpui_kit::base::TestSupportExt as _;
use gpui_kit::component::v_flex;
use gpui_kit::*;

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::input::InputState;

use crate::icon;
use crate::theme::elevation::{Elevate as _, Elevation};
use crate::theme::font::{self, TextRole as _};
use crate::theme::{Palette, icon_size, radii};
use crate::widgets::{self, Look, Pill, StatusBanner, Tone};

/// One widget in one state, under the group it is listed in.
pub struct Sample {
    pub group: &'static str,
    pub name: &'static str,
    pub draw: fn(&Palette, &mut Window, &mut App) -> AnyElement,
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
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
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
                            .child((sample.draw)(&palette, window, cx)),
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
        type_samples(),
        token_surface_samples(),
        text_samples(),
        badge_and_button_samples(),
        pill_samples(),
        input_samples(),
        dialog_samples(),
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
            draw: |palette, _, _| {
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
            draw: |palette, _, _| {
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
            draw: |_, _, _| {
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
            draw: |palette, _, _| {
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
            draw: |palette, _, _| {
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
            name: crate::text::ui::TRY_AGAIN_IN_A_FAILED_LOADS.as_str(),
            draw: |_, _, _| {
                h_flex()
                    .gap(space::S)
                    .child(widgets::try_again("gallery-try-again"))
                    .child(widgets::try_again_beside("gallery-try-again-beside"))
                    .child(widgets::try_again_inline("gallery-try-again-inline"))
                    .into_any_element()
            },
        },
        Sample {
            group: crate::text::ui::BUTTONS.as_str(),
            name: crate::text::ui::TEXT_BUTTONS_SHOW_ALL_SHOW_MORE.as_str(),
            draw: |_, _, _| {
                h_flex()
                    .gap(space::S)
                    .child(
                        widgets::text_button("gallery-show-all").label(crate::text::ui::SHOW_ALL),
                    )
                    .child(
                        widgets::text_button("gallery-show-more").label(crate::text::ui::SHOW_MORE),
                    )
                    .child(
                        widgets::text_button("gallery-show-less").label(crate::text::ui::SHOW_LESS),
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
            draw: |palette, _, _| {
                let tabs = tabs()
                    .into_iter()
                    .enumerate()
                    .map(|(index, (glyph, label))| (index, glyph, label))
                    .collect();
                widgets::pill_tabs("gallery-tabs", tabs, 0, nothing, palette).into_any_element()
            },
        },
        Sample {
            group: crate::text::ui::PILLS.as_str(),
            name: crate::text::ui::A_SETTINGS_CHOICES.as_str(),
            draw: |palette, _, _| {
                widgets::setting_pills("gallery-setting", tabs(), 1, nothing, palette)
                    .into_any_element()
            },
        },
        Sample {
            group: crate::text::ui::PILLS.as_str(),
            name: crate::text::ui::COMPACT_WITH_A_COUNT_AND_A.as_str(),
            draw: |palette, _, _| {
                widgets::pills("gallery-pills", pills(), 1, nothing, true, palette)
                    .into_any_element()
            },
        },
        Sample {
            group: crate::text::ui::PILLS.as_str(),
            name: crate::text::ui::IN_A_HEADER.as_str(),
            draw: |palette, _, _| {
                widgets::header_pills("gallery-header", pills(), 0, nothing, palette)
                    .into_any_element()
            },
        },
        Sample {
            group: crate::text::ui::PILLS.as_str(),
            name: crate::text::ui::WRAPPING.as_str(),
            draw: |palette, _, _| {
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
            draw: |_, _, _| {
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
            draw: |palette, _, _| {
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
            name: crate::text::ui::SPINNERS_BESIDE_A_CAPTION_BESIDE_TEXT.as_str(),
            draw: |_, _, _| {
                h_flex()
                    .gap(space::L)
                    .items_center()
                    .children(
                        [
                            widgets::SpinnerSize::BesideCaption,
                            widgets::SpinnerSize::BesideText,
                            widgets::SpinnerSize::Page,
                        ]
                        .map(widgets::spinner),
                    )
                    .into_any_element()
            },
        },
        Sample {
            group: crate::text::ui::STATUS.as_str(),
            name: crate::text::ui::A_CARD_LOADING_ITS_ROWS.as_str(),
            draw: |palette, _, _| {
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
            draw: |palette, _, _| {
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
            draw: |palette, _, _| {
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
            draw: |palette, _, _| {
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
            draw: |palette, _, _| {
                widgets::result_row(crate::text::ui::AS_WHITE, None, (12., 3., 5.), palette)
                    .into_any_element()
            },
        },
    ]
}

fn type_samples() -> Vec<Sample> {
    vec![
        Sample {
            group: crate::text::ui::TOKENS.as_str(),
            name: crate::text::ui::TYPE_SCALE_THEME_FONT.as_str(),
            draw: |palette, _, _| {
                let steps = [
                    (crate::text::ui::CAPTION, font::CAPTION),
                    (crate::text::ui::SMALL, font::SMALL),
                    (crate::text::ui::BODY, font::BODY),
                    (crate::text::ui::LARGE, font::LARGE),
                    (crate::text::ui::TITLE, font::TITLE),
                    (crate::text::ui::HEADING, font::HEADING),
                    (crate::text::ui::DISPLAY, font::DISPLAY),
                    (crate::text::ui::HERO, font::HERO),
                ];
                v_flex()
                    .gap(space::XS)
                    .children(steps.into_iter().map(|(name, size)| {
                        h_flex()
                            .gap(space::M)
                            .items_center()
                            .child(div().w(px(120.)).child(widgets::caption(
                                format!("{name} {}", f32::from(size)),
                                palette,
                            )))
                            .child(div().text_size(size).child(crate::text::ui::KNIGHT_TO_F3))
                    }))
                    .into_any_element()
            },
        },
        Sample {
            group: crate::text::ui::TOKENS.as_str(),
            name: crate::text::ui::TEXT_ROLES_THEME_FONT_TEXTROLE.as_str(),
            draw: |_, _, _| {
                v_flex()
                    .gap(space::XS)
                    .child(
                        div()
                            .text_label()
                            .child(crate::text::ui::LABEL_A_ROWS_OR_A_CARDS),
                    )
                    .child(
                        div()
                            .text_title()
                            .child(crate::text::ui::TITLE_A_CARDS_HEADING),
                    )
                    .child(
                        div()
                            .text_heading()
                            .child(crate::text::ui::HEADING_A_PAGES_HEADING),
                    )
                    .child(div().text_display().child("1500"))
                    .into_any_element()
            },
        },
        Sample {
            group: crate::text::ui::TOKENS.as_str(),
            name: crate::text::ui::SPACING_SPACE.as_str(),
            draw: |palette, _, _| {
                v_flex()
                    .gap(space::XS)
                    .children(space::STEPS.into_iter().map(|step| {
                        h_flex()
                            .gap(space::M)
                            .items_center()
                            .child(
                                div()
                                    .w(px(40.))
                                    .child(widgets::caption(f32::from(step).to_string(), palette)),
                            )
                            .child(div().w(step).h(space::S).bg(palette.primary))
                    }))
                    .into_any_element()
            },
        },
    ]
}

fn token_surface_samples() -> Vec<Sample> {
    vec![
        Sample {
            group: crate::text::ui::TOKENS.as_str(),
            name: crate::text::ui::CORNER_RADII_AND_ELEVATION.as_str(),
            draw: |palette, _, _| {
                let tile = |name: &'static str| {
                    v_flex()
                        .size(px(96.))
                        .items_center()
                        .justify_center()
                        .border_1()
                        .border_color(palette.border)
                        .bg(palette.elevated)
                        .child(widgets::caption(name, palette))
                };
                h_flex()
                    .gap(space::L)
                    .child(tile(crate::text::ui::SMALL.as_str()).rounded(radii::SMALL))
                    .child(tile(crate::text::ui::BOX.as_str()).rounded(radii::BOX))
                    .child(
                        tile(crate::text::ui::RAISED.as_str())
                            .rounded(radii::BOX)
                            .elevate(Elevation::Raised, palette),
                    )
                    .child(
                        tile(crate::text::ui::OVERLAY.as_str())
                            .rounded(radii::BOX)
                            .elevate(Elevation::Overlay, palette),
                    )
                    .into_any_element()
            },
        },
        Sample {
            group: crate::text::ui::TOKENS.as_str(),
            name: crate::text::ui::ICON_SIZES_THEME_ICON_SIZE.as_str(),
            draw: |_, _, _| {
                h_flex()
                    .gap(space::L)
                    .items_end()
                    .children(
                        [
                            icon_size::TINY,
                            icon_size::SMALL,
                            icon_size::MEDIUM,
                            icon_size::NAV,
                            icon_size::LARGE,
                            icon_size::XL,
                            icon_size::HUGE,
                        ]
                        .map(|size| icon("trophy").size(size)),
                    )
                    .into_any_element()
            },
        },
        Sample {
            group: crate::text::ui::TOKENS.as_str(),
            name: crate::text::ui::COLOUR_ROLES_PALETTE.as_str(),
            draw: |palette, _, _| {
                let roles = [
                    ("bg", palette.bg),
                    ("elevated", palette.elevated),
                    ("accented", palette.accented),
                    ("border", palette.border),
                    ("border_accented", palette.border_accented),
                    ("text", palette.text),
                    ("highlighted", palette.highlighted),
                    ("toned", palette.toned),
                    ("text_muted", palette.text_muted),
                    ("dimmed", palette.dimmed),
                    ("inverted", palette.inverted),
                    ("primary", palette.primary),
                    ("success", palette.success),
                    ("warning", palette.warning),
                    ("error", palette.error),
                    ("info", palette.info),
                    ("win", palette.win),
                    ("loss", palette.loss),
                ];
                h_flex()
                    .flex_wrap()
                    .gap(space::S)
                    .children(roles.into_iter().map(|(name, color)| {
                        v_flex()
                            .w(px(104.))
                            .gap(space::XS)
                            .child(
                                div()
                                    .h(space::XXXL)
                                    .rounded(radii::SMALL)
                                    .border_1()
                                    .border_color(palette.border)
                                    .bg(color),
                            )
                            .child(widgets::caption(name, palette))
                    }))
                    .into_any_element()
            },
        },
    ]
}

fn input_samples() -> Vec<Sample> {
    vec![
        Sample {
            group: crate::text::ui::INPUTS.as_str(),
            name: crate::text::ui::SEARCH_FIELD.as_str(),
            draw: |_, window, cx| {
                let state = window.use_keyed_state("gallery-search", cx, |window, cx| {
                    InputState::new(window, cx).placeholder_in_language(
                        crate::text::ui::SEARCH_GAMES,
                        window,
                        cx,
                    )
                });
                widgets::search_input(&state, crate::text::ui::SEARCH_GAMES).into_any_element()
            },
        },
        Sample {
            group: crate::text::ui::INPUTS.as_str(),
            name: crate::text::ui::SECRET_FIELD.as_str(),
            draw: |_, window, cx| {
                let state = window.use_keyed_state("gallery-secret", cx, |window, cx| {
                    InputState::new(window, cx).masked(true)
                });
                widgets::secret_input(&state, crate::text::ui::ENTRY_CODE, cx).into_any_element()
            },
        },
    ]
}

fn dialog_samples() -> Vec<Sample> {
    vec![Sample {
        group: crate::text::ui::DIALOGS.as_str(),
        name: crate::text::ui::A_DIALOGS_FOOTER_WHAT_WENT_WRONG.as_str(),
        draw: |palette, _, _| {
            widgets::card(palette)
                .gap(space::L)
                .elevate(Elevation::Overlay, palette)
                .child(widgets::heading(crate::text::ui::RENAME_DATABASE, palette))
                .child(widgets::hint(
                    crate::text::ui::A_DATABASES_NAME_IS_HOW_QUICK,
                    palette,
                ))
                .child(widgets::dialog_footer(
                    Some((
                        "gallery-dialog-error",
                        crate::text::ui::THAT_NAME_IS_TAKEN.into(),
                    )),
                    None,
                    [
                        Button::new("gallery-dialog-cancel")
                            .label(crate::text::ui::CANCEL)
                            .into_any_element(),
                        Button::new("gallery-dialog-save")
                            .primary()
                            .label(crate::text::ui::RENAME)
                            .into_any_element(),
                    ],
                    palette,
                ))
                .into_any_element()
        },
    }]
}

#[cfg(test)]
mod tests {
    use gpui_kit::AppContext as _;
    use gpui_kit::test::TestWindowExt as _;

    use super::{Gallery, samples};
    use crate::theme::{ThemeChoice, apply};
    use kchess_contracts::types::Appearance;

    #[gpui_kit::test]
    fn every_sample_draws_in_a_light_and_a_dark_theme(cx: &mut gpui_kit::TestAppContext) {
        cx.update(gpui_kit::init);
        cx.update(|cx| {
            cx.set_global(crate::theme::Palette::of(
                &crate::theme::colors(crate::theme::DEFAULT_THEME, &[], false),
                false,
            ))
        });
        let count = samples().len();
        let window = cx.add_window(|window, cx| {
            gpui_kit::component::Root::new(cx.new(|_| Gallery::new(samples())), window, cx)
        });
        for appearance in [Appearance::Light, Appearance::Dark] {
            let choice = ThemeChoice {
                appearance,
                light: "kchess".into(),
                dark: "kchess".into(),
                custom: Vec::new(),
            };
            cx.update_window(window.into(), |_, window, cx| {
                apply(window, cx, &choice);
                window.render_frame(cx);
                for index in 0..count {
                    let drawn = window.find(("drawn", index));
                    assert!(
                        drawn.bounds().size.height > gpui_kit::px(0.),
                        "{appearance:?}: sample {index} draws nothing"
                    );
                }
            })
            .unwrap();
        }
    }
}

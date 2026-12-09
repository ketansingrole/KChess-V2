//! What's new: each release's notes (`WHATS_NEW.md`, built into the app), whenever asked for from
//! the sidebar's account menu, Settings → Updates, Quick Pick or the menu; and with each update,
//! once: before it installs, from its GitHub releases (`open_before_update`), or else on the first
//! start after it (`on_start`). `updateShowNotes` turns both off; the box in either dialog is that
//! setting. Each shows only the releases new to this profile, newest first.
//!
//! A release reads as its summary, then its items under Added, Changed and Fixed, each with its
//! group's icon. A release from before the groups lists its titled items as it was published.
//!
//! The version last shown is a view preference (`kchess:whats-new-seen`), so a profile shared by
//! several installs shows a release's notes once, and notes read before installing are not shown
//! again after the restart. The mark only moves forward: an install that failed after its notes
//! were read leaves them read. A fresh profile starts with nothing to catch up
//! on; a profile from before this preference existed gets the running release's notes.

use crate::prefs::ViewPreference;
use crate::theme::font;
use crate::theme::icon_size;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::{Sizable as _, WindowExt as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use kchess_ui::space;

use crate::assets::icon;
use crate::theme::Palette;
use crate::updates::parse_version;

/// The notes, newest release first, with the unreleased section that `release-version` dates.
const NOTES: &str = include_str!("../WHATS_NEW.md");
/// The next release's items, one file each (`whats-new/`, `kchess_delta::notes::NEXT`), as
/// `(name, text)`: `release-version` writes them into the notes as it dates them.
const NEXT: &[(&str, &str)] = include!(concat!(env!("OUT_DIR"), "/whats_new.rs"));

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Release {
    pub version: String,
    /// `YYYY-MM-DD`.
    pub date: Option<String>,
    /// What the release is about, in a few sentences.
    pub summary: Option<String>,
    pub items: Vec<Item>,
}

impl Release {
    fn of(section: &kchess_delta::notes::Section) -> Release {
        Release {
            version: section.version.to_string(),
            date: section.date.map(str::to_string),
            summary: section.summary(),
            items: section.items(),
        }
    }

    /// Release `version`'s notes from its GitHub release's text (its section's Markdown,
    /// `kchess_delta::notes::Section::body`), released on `date` (`YYYY-MM-DD`).
    pub(crate) fn from_body(version: &str, date: Option<&str>, body: &str) -> Release {
        Release::of(&kchess_delta::notes::Section {
            version,
            date,
            lines: body.lines().collect(),
        })
    }

    /// Whether there is anything to read.
    pub(crate) fn is_empty(&self) -> bool {
        self.summary.is_none() && self.items.is_empty()
    }
}

pub(crate) use kchess_delta::notes::{Item, Kind};

/// The released sections of `text`, in its order: `## 2026.11.4 (2026-11-20)` headings, each with
/// its summary and items. The `## Unreleased` section and anything before the first heading are
/// left out.
pub(crate) fn parse(text: &str) -> Vec<Release> {
    kchess_delta::notes::sections(text)
        .into_iter()
        .filter(|section| section.release().is_some())
        .map(|section| Release::of(&section))
        .collect()
}

/// Every release up to `current`, newest first.
pub(crate) fn releases_up_to(text: &str, current: &str) -> Vec<Release> {
    let current = parse_version(current);
    let mut releases: Vec<Release> = parse(text)
        .into_iter()
        .filter(|release| parse_version(&release.version) <= current)
        .collect();
    releases.sort_by_key(|release| std::cmp::Reverse(parse_version(&release.version)));
    releases
}

/// What to show at startup, from the release last shown (`seen`) and whether the profile was in use
/// before (any view preference saved): the releases after `seen` up to `current`, or for a profile
/// that never recorded one, the running release's alone. A fresh profile is shown nothing.
pub(crate) fn to_show(text: &str, current: &str, seen: Option<&str>, used: bool) -> Vec<Release> {
    let all = releases_up_to(text, current);
    match seen.map(parse_version) {
        Some(Some(seen)) => all
            .into_iter()
            .filter(|release| parse_version(&release.version).is_some_and(|v| v > seen))
            .collect(),
        // An unreadable mark counts as an old profile's.
        Some(None) | None if used || seen.is_some() => all
            .into_iter()
            .filter(|release| release.version == current)
            .collect(),
        _ => Vec::new(),
    }
}

/// Every release's notes up to the running one, newest first. A development build shows the
/// unreleased notes first, as players will read them.
pub(crate) fn releases() -> Vec<Release> {
    let mut releases = releases_up_to(NOTES, &crate::updates::current_version());
    if cfg!(debug_assertions)
        && let Ok(notes) = kchess_delta::notes::with_next(NOTES, NEXT)
        && let Some(next) = unreleased(&notes)
    {
        releases.insert(0, next);
    }
    releases
}

/// The `## Unreleased` notes, when there are any.
fn unreleased(text: &str) -> Option<Release> {
    kchess_delta::notes::section(text, kchess_delta::notes::UNRELEASED)
        .map(|section| Release::of(&section))
        .filter(|release| !release.is_empty())
}

/// The first start after an update: show what it brought, once, unless the notes were read
/// before it installed or updates show no notes. Waits for a later start while a Lichess game is
/// on, so nothing covers its board.
pub(crate) fn on_start(window: &mut Window, cx: &mut App) {
    let current = crate::updates::current_version();
    let seen = crate::prefs::get(cx).whats_new_seen.clone();
    let behind = match (
        seen.as_deref().and_then(parse_version),
        parse_version(&current),
    ) {
        (Some(seen), Some(current)) => seen < current,
        _ => seen.as_deref() != Some(current.as_str()),
    };
    if !behind {
        return;
    }
    let shown = if crate::settings::frontend(cx).update_show_notes {
        to_show(NOTES, &current, seen.as_deref(), crate::prefs::used(cx))
    } else {
        Vec::new()
    };
    if !shown.is_empty() {
        let live = cx
            .try_global::<crate::online::OnlineHandle>()
            .is_some_and(|_| crate::online::handle(cx).read(cx).live_game_on());
        if live {
            return;
        }
        open_after_update(shown, window, cx);
    }
    crate::prefs::set(cx, ViewPreference::WhatsNewSeen(Some(current)));
}

/// Every release's notes, from the account menu, Settings → Updates, Quick Pick and the menu.
pub(crate) fn open(window: &mut Window, cx: &mut App) {
    let releases = releases();
    crate::widgets::open_dialog(window, cx, move |dialog, window, cx| {
        let palette = *cx.global::<Palette>();
        let (width, room) = room(window, px(180.));
        dialog
            .title("What's new")
            .w(width)
            .child(list(&releases, &palette, room))
    });
}

/// The box that turns the notes off for later updates (`updateShowNotes`), in both dialogs.
fn skip_box(cx: &App) -> Checkbox {
    Checkbox::new("whats-new-skip")
        .checked(!crate::settings::frontend(cx).update_show_notes)
        .label("Don't show what's new with updates")
        .on_click(|checked, _, cx| {
            let show = !*checked;
            crate::settings::change(cx, move |s| s.frontend.update_show_notes = show);
        })
}

/// What the update just installed brought: `releases`, those new to this profile.
pub(crate) fn open_after_update(releases: Vec<Release>, window: &mut Window, cx: &mut App) {
    crate::widgets::open_dialog(window, cx, move |dialog, window, cx| {
        let palette = *cx.global::<Palette>();
        let (width, room) = room(window, px(240.));
        let footer = h_flex()
            .w_full()
            .gap(space::S)
            .child(skip_box(cx))
            .child(div().flex_1())
            .child(
                Button::new("whats-new-close")
                    .primary()
                    .small()
                    .label("Close")
                    .on_click(|_, window, cx| window.close_dialog(cx)),
            );
        dialog
            .title("What's new")
            .w(width)
            .child(list(&releases, &palette, room))
            .footer(footer)
    });
}

/// What the update `version` brings, `releases` newest first (its own and those it skips), with
/// what restarting would cost now (`cost`): Restart and install marks them read and puts it in
/// place (`install`), Cancel leaves it for later, and the box turns the notes off for later
/// updates (`updateShowNotes`).
pub(crate) fn open_before_update(
    version: String,
    releases: Vec<Release>,
    cost: Option<&'static str>,
    install: impl Fn(&mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) {
    let install = std::rc::Rc::new(install);
    crate::widgets::open_dialog(window, cx, move |dialog, window, cx| {
        let palette = *cx.global::<Palette>();
        let (width, room) = room(window, px(240.));
        let (install, version) = (install.clone(), version.clone());
        let footer = h_flex()
            .w_full()
            .gap(space::S)
            .child(skip_box(cx))
            .child(div().flex_1())
            .child(
                Button::new("whats-new-cancel")
                    .outline()
                    .small()
                    .label("Cancel")
                    .on_click(|_, window, cx| window.close_dialog(cx)),
            )
            .child(
                Button::new("whats-new-install")
                    .small()
                    .when(cost.is_some(), |button| button.danger())
                    .when(cost.is_none(), |button| button.primary())
                    .label("Restart and install")
                    .on_click(move |_, window, cx| {
                        window.close_dialog(cx);
                        crate::prefs::set(cx, ViewPreference::WhatsNewSeen(Some(version.clone())));
                        install(cx);
                    }),
            );
        dialog
            .title("What's new")
            .w(width)
            .child(
                v_flex()
                    .gap(space::M)
                    .child(list(&releases, &palette, room))
                    .children(cost.map(|cost| {
                        div()
                            .id("whats-new-cost")
                            .test_support()
                            .aria_label(cost)
                            .text_size(font::BODY)
                            .text_color(palette.warning)
                            .child(cost)
                    })),
            )
            .footer(footer)
    });
}

/// The dialog's width, and the height its notes may take before they scroll: a short window
/// scrolls them rather than cut them off, leaving `chrome` for the title and buttons.
fn room(window: &Window, chrome: Pixels) -> (Pixels, Pixels) {
    let viewport = window.viewport_size();
    // Wide enough that most notes take a line or two, inside a narrow window's margins.
    let width = (viewport.width - px(64.)).clamp(px(320.), px(640.));
    (width, (viewport.height - chrome).max(px(160.)))
}

/// `Nov 4, 2026` from `2026-11-04`.
fn date_label(date: &str) -> Option<String> {
    jiff::civil::Date::strptime("%Y-%m-%d", date)
        .ok()
        .map(|date| date.strftime("%b %-d, %Y").to_string())
}

/// A group's icon and its colour.
fn look(kind: Kind, palette: &Palette) -> (&'static str, Hsla) {
    match kind {
        Kind::Added => ("circle-plus", palette.success),
        Kind::Changed => ("sliders-horizontal", palette.primary),
        Kind::Fixed => ("circle-check", palette.info),
    }
}

/// An item's text, its title (in a release from before the groups) leading in bold.
fn item_text(item: &Item) -> StyledText {
    let lead = item.title.as_ref().map_or(0, |title| title.len() + 2);
    let line = match &item.title {
        Some(title) => format!("{title}. {}", item.text),
        None => item.text.clone(),
    };
    let bold = HighlightStyle {
        font_weight: Some(FontWeight::MEDIUM),
        ..HighlightStyle::default()
    };
    StyledText::new(line).with_highlights((lead > 0).then_some((0..lead, bold)))
}

fn release_block(index: usize, release: &Release, palette: &Palette) -> impl IntoElement + use<> {
    let text = |child: AnyElement| {
        div()
            .text_size(font::BODY)
            .line_height(relative(1.5))
            .text_color(palette.text)
            .child(child)
    };
    let groups = Kind::ALL.into_iter().filter_map(|kind| {
        let items: Vec<&Item> = release
            .items
            .iter()
            .filter(|item| item.kind == Some(kind))
            .collect();
        (!items.is_empty()).then(|| {
            let (name, color) = look(kind, palette);
            v_flex()
                .gap(space::S)
                .child(
                    div()
                        .text_size(font::SMALL)
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(palette.text_muted)
                        .child(kind.heading()),
                )
                .children(items.into_iter().map(move |item| {
                    h_flex()
                        .items_start()
                        .gap(space::M_NUDGE)
                        .child(
                            div()
                                .flex_none()
                                .pt(space::XXS)
                                .child(icon(name).size(icon_size::MEDIUM).text_color(color)),
                        )
                        .child(text(item_text(item).into_any_element()).flex_1().min_w_0())
                }))
        })
    });
    let untitled = release.items.iter().filter(|item| item.kind.is_none());
    // "KChess 2026.11.9"; the unreleased notes a development build shows are "Unreleased".
    let name = match kchess_delta::Version::parse(&release.version) {
        Some(_) => format!("KChess {}", release.version),
        None => release.version.clone(),
    };
    v_flex()
        .id(("whats-new-release", index))
        .test_support()
        .aria_label(name.clone())
        .gap(space::M)
        .when(index > 0, |block| {
            block
                .pt(space::XL)
                .border_t_1()
                .border_color(palette.border)
        })
        .child(
            h_flex()
                .items_baseline()
                .gap(space::S)
                .child(
                    div()
                        .text_size(font::TITLE)
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(palette.highlighted)
                        .child(name),
                )
                .children(
                    release
                        .date
                        .as_deref()
                        .and_then(date_label)
                        .map(|date| crate::widgets::caption(date, palette)),
                ),
        )
        .children(release.summary.clone().map(|summary| {
            text(summary.clone().into_any_element())
                .id(("whats-new-summary", index))
                .test_support()
                .aria_label(summary)
        }))
        .children(groups)
        .children(untitled.map(|item| text(item_text(item).into_any_element())))
}

fn list(releases: &[Release], palette: &Palette, height: Pixels) -> impl IntoElement {
    v_flex()
        .id("whats-new")
        .max_h(height)
        .overflow_y_scroll()
        .gap(space::XL)
        .when(releases.is_empty(), |list| {
            list.child(
                div()
                    .text_size(font::BODY)
                    .text_color(palette.text_muted)
                    .child("No release notes in this build"),
            )
        })
        .children(
            releases
                .iter()
                .enumerate()
                .map(|(index, release)| release_block(index, release, palette)),
        )
        .test_support()
}

#[cfg(test)]
mod tests {
    use super::{Item, Kind, NEXT, NOTES, date_label, parse, releases_up_to, to_show};

    const SAMPLE: &str = "# What's new\n\nIntro text.\n\n## Unreleased\n\n- **Next**: not yet.\n\n\
        ## 2026.11.4 (2026-11-20)\n\n- **Guess the move**: a drill, see [Practice](https://x).\n  \
        It carries on.\n- A plain `fix`.\n\n## 2026.11.3 (2026-11-04)\n\n- **Older**: before.\n";

    #[test]
    fn the_notes_read_their_releases_and_items() {
        let releases = parse(SAMPLE);
        assert_eq!(releases.len(), 2, "Unreleased is left out");
        assert_eq!(releases[0].version, "2026.11.4");
        assert_eq!(releases[0].date.as_deref(), Some("2026-11-20"));
        assert_eq!(
            releases[0].items,
            [
                Item {
                    kind: None,
                    title: Some("Guess the move".into()),
                    text: "a drill, see Practice. It carries on.".into(),
                },
                Item {
                    kind: None,
                    title: None,
                    text: "A plain fix.".into(),
                },
            ]
        );
        assert_eq!(date_label("2026-11-04").as_deref(), Some("Nov 4, 2026"));
    }

    /// A release written with its summary and groups reads them; one from its GitHub release's
    /// text reads the same.
    #[test]
    fn a_release_reads_its_summary_and_groups() {
        let notes = "## 2026.11.10 (2026-11-25)\n\nKChess is a database.\n\n### Added\n\n\
            - You can import games.\n\n### Fixed\n\n- Clocks no longer skip.\n";
        let release = &parse(notes)[0];
        assert_eq!(release.summary.as_deref(), Some("KChess is a database."));
        let kinds: Vec<_> = release.items.iter().map(|item| item.kind).collect();
        assert_eq!(kinds, [Some(Kind::Added), Some(Kind::Fixed)]);
        let body = notes.split_once('\n').unwrap().1;
        assert_eq!(
            &super::Release::from_body("2026.11.10", Some("2026-11-25"), body),
            release
        );
        assert!(super::Release::from_body("2026.11.10", None, "").is_empty());
        let next = super::unreleased(SAMPLE).expect("the unreleased notes");
        assert_eq!(next.version, "Unreleased");
        assert_eq!(super::unreleased(notes), None);
    }

    /// Only releases this build has reached are listed: a newer section is a later build's.
    #[test]
    fn a_build_lists_the_releases_up_to_its_own() {
        let versions = |current| {
            releases_up_to(SAMPLE, current)
                .into_iter()
                .map(|release| release.version)
                .collect::<Vec<_>>()
        };
        assert_eq!(versions("2026.11.4"), ["2026.11.4", "2026.11.3"]);
        assert_eq!(versions("2026.11.3"), ["2026.11.3"]);
    }

    #[test]
    fn an_update_shows_what_it_brought_once() {
        let shown = |current, seen, used| {
            to_show(SAMPLE, current, seen, used)
                .into_iter()
                .map(|release| release.version)
                .collect::<Vec<_>>()
        };
        // Updated from 11.3: the releases since.
        assert_eq!(shown("2026.11.4", Some("2026.11.3"), true), ["2026.11.4"]);
        // Several releases skipped: every one of them.
        assert_eq!(
            shown("2026.11.4", Some("2026.11.1"), true),
            ["2026.11.4", "2026.11.3"]
        );
        // Already seen, or moved back to an older release: nothing.
        assert!(shown("2026.11.4", Some("2026.11.4"), true).is_empty());
        assert!(shown("2026.11.3", Some("2026.11.4"), true).is_empty());
        // A profile from before the mark existed: the running release's notes.
        assert_eq!(shown("2026.11.4", None, true), ["2026.11.4"]);
        // A fresh profile: nothing to catch up on.
        assert!(shown("2026.11.4", None, false).is_empty());
    }

    /// The notes built into the app read (`kchess_delta::notes::problems`, which
    /// `cargo xtask release-verify` also runs), with the next release's items as `release-version`
    /// will write them, and the running release has its section.
    #[test]
    fn the_shipped_notes_are_well_formed() {
        assert_eq!(kchess_delta::notes::problems(NOTES), Vec::<String>::new());
        let next = kchess_delta::notes::with_next(NOTES, NEXT);
        assert_eq!(
            next.as_ref()
                .map(|notes| kchess_delta::notes::problems(notes)),
            Ok(Vec::new())
        );
        let all = parse(NOTES);
        for release in &all {
            assert!(
                release.date.as_deref().and_then(date_label).is_some(),
                "{} has a date",
                release.version
            );
        }
        let current = crate::updates::current_version();
        assert!(
            all.iter().any(|release| release.version == current),
            "WHATS_NEW.md has a section for {current}"
        );
    }

    /// Each pull request adds its items as files of their own in `whats-new/`: a line added to
    /// the `## Unreleased` list instead is what made every two open pull requests conflict.
    #[test]
    fn the_next_releases_items_are_files_of_their_own() {
        let written = kchess_delta::notes::section(NOTES, kchess_delta::notes::UNRELEASED)
            .map(|section| section.items())
            .unwrap_or_default();
        assert!(
            written.is_empty(),
            "WHATS_NEW.md lists items under Unreleased: move each to a file of its own in \
             apps/gpui/whats-new/, named <name>.added.md, .changed.md or .fixed.md. {written:?}"
        );
        // The list the build writes holds them.
        assert!(
            NEXT.iter()
                .all(|(name, _)| name.ends_with(".md") && *name != "README.md")
        );
    }
}

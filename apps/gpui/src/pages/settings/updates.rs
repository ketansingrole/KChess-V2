//! Settings → Updates: this version, whether a newer one is out, its
//! download and installation, and the update preferences.

use gpui_kit::component::button::{Button, ButtonVariant, ButtonVariants as _};
use gpui_kit::component::dialog::AlertDialog;
use gpui_kit::component::{Disableable as _, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use kchess_contracts::types::Settings;

use super::SettingsPage;
use crate::assets::icon;
use crate::log::ResultExt as _;
use crate::theme::Palette;
use crate::updates::{Phase, Updates, UpdatesHandle};
use crate::widgets::Pressable as _;
use crate::widgets::{self, KeyboardFocus as _, Look};

/// What a restart now would cost: a real-time Lichess game's clock keeps running, and a timed
/// puzzle run ends. Games against the computer and over the board are saved and resumed.
pub fn restart_cost(cx: &App) -> Option<&'static str> {
    let live = cx
        .try_global::<crate::online::OnlineHandle>()
        .is_some_and(|_| crate::online::handle(cx).read(cx).live_game_on());
    if live {
        return Some(
            "Your Lichess game is still on, and its clock keeps running while KChess restarts",
        );
    }
    let run = crate::shell::view::<crate::pages::puzzles::PuzzlesPage>(cx)
        .is_some_and(|puzzles| puzzles.read(cx).run_going(cx));
    run.then_some("Your puzzle run ends")
}

/// Ask, then restart into the downloaded update (the Updates section and the top bar's button).
/// The question names what a restart would cost now; unfinished games here are resumed.
/// With `updateShowNotes` on and any notes known, the question is the notes of what it brings,
/// the releases it skips included (`whats_new::open_before_update`).
pub fn ask_restart(window: &mut Window, cx: &mut App) {
    let handle = cx.global::<UpdatesHandle>().0.clone();
    let version = handle.read(cx).version.clone().unwrap_or_default();
    let cost = restart_cost(cx);
    let notes = if crate::settings::frontend(cx).update_show_notes {
        handle.read(cx).notes()
    } else {
        Vec::new()
    };
    if !notes.is_empty() {
        let handle = handle.downgrade();
        crate::whats_new::open_before_update(
            version,
            notes,
            cost,
            move |cx| {
                // Unsaved work reaches the profile first, as on any quit (`Updates::install`).
                handle.update(cx, |updates, cx| updates.install(cx)).ok();
            },
            window,
            cx,
        );
        return;
    }
    crate::widgets::open_alert_dialog(window, cx, move |dialog: AlertDialog, _, _| {
        let handle = handle.clone();
        dialog
            .title(format!("Restart and install KChess {version}?"))
            .description(cost.unwrap_or("KChess closes and reopens"))
            .ok_text("Restart and install")
            .ok_variant(if cost.is_some() {
                ButtonVariant::Danger
            } else {
                ButtonVariant::Primary
            })
            .cancel_text("Cancel")
            .show_cancel(true)
            .on_ok(move |_, _, cx| {
                // Unsaved work reaches the profile first, as on any quit (`Updates::install`).
                handle.update(cx, |updates, cx| updates.install(cx));
                true
            })
    });
}

/// What the title bar's update button shows: the top bar is drawn again when one of these
/// changes.
#[derive(PartialEq)]
pub struct ButtonInputs {
    phase: Phase,
    /// A real-time game is on: the button waits until it ends.
    live_game: bool,
    version: Option<String>,
    current: String,
    progress: Option<(u64, u64)>,
    error: Option<String>,
}

impl ButtonInputs {
    pub fn of(cx: &App) -> ButtonInputs {
        let updates = cx.global::<UpdatesHandle>().0.read(cx);
        ButtonInputs {
            phase: updates.phase,
            live_game: crate::online::handle(cx).read(cx).live_game_on(),
            version: updates.version.clone(),
            current: updates.current.clone(),
            progress: updates.progress,
            error: updates.error.clone(),
        }
    }
}

/// The title bar's button for a newer KChess: its download, or the restart that installs it.
pub fn title_bar_button(cx: &App) -> Option<impl IntoElement + use<>> {
    // Not during a real-time game: the update waits in Settings → Updates until it ends.
    if crate::online::handle(cx).read(cx).live_game_on() {
        return None;
    }
    let handle = cx.global::<UpdatesHandle>().0.clone();
    let updates = handle.read(cx);
    let version = updates.version.clone()?;
    let from = updates.current.clone();
    let (label, tooltip) = match updates.phase {
        Phase::Available => (
            format!("Update to {version}"),
            format!("Download KChess {version} (you have {from})"),
        ),
        Phase::Downloading => (
            match updates.progress {
                Some((received, total)) if total > 0 => {
                    format!("Updating {}%", (100 * received / total).min(100))
                }
                _ => "Updating…".into(),
            },
            format!("Downloading KChess {version} (you have {from})"),
        ),
        Phase::Downloaded => (
            "Restart to update".into(),
            format!("KChess {version} is ready. Restart now, or it installs when you quit."),
        ),
        Phase::Error => (
            "Retry update".into(),
            updates
                .error
                .clone()
                .unwrap_or_else(|| "The update could not finish".into()),
        ),
        _ => return None,
    };
    let phase = updates.phase;
    let installs = phase == Phase::Downloaded || updates.retries_install();
    let target = handle.downgrade();
    Some(
        crate::shell::over_title_bar(
            Button::new("update-button")
                .small()
                .when(phase == Phase::Downloaded, |button| button.primary())
                .when(phase == Phase::Error, |button| button.danger())
                .when(
                    !matches!(phase, Phase::Downloaded | Phase::Error),
                    |button| button.outline(),
                )
                .icon(icon(badge(phase).map_or("download", |(_, _, glyph)| glyph)))
                .label(label)
                .tooltip(tooltip)
                .disabled(phase == Phase::Downloading)
                .on_click(move |_, window, cx| {
                    if installs {
                        ask_restart(window, cx);
                    } else {
                        target.update(cx, |updates, cx| updates.download(cx)).ok();
                    }
                }),
        )
        // Its right edge is anchored, so a proportional "Updating N%" moves it with every percent.
        .font_features(crate::widgets::tabular()),
    )
}

/// The landing page, the source and the issue tracker, under the version.
pub use kchess_delta::{ISSUES, SOURCE, WEBSITE};

fn bytes(count: u64) -> String {
    widgets::format_bytes(count as f64)
}

/// The badge beside the version (`badge`).
fn badge(phase: Phase) -> Option<(&'static str, Look, &'static str)> {
    Some(match phase {
        Phase::UpToDate => ("Up to date", Look::Success, "circle-check"),
        Phase::Available => ("Update available", Look::Primary, "download"),
        Phase::Downloading => ("Downloading", Look::Primary, "download"),
        Phase::Downloaded => ("Ready to install", Look::Primary, "rotate-cw"),
        Phase::Installing => ("Installing", Look::Primary, "rotate-cw"),
        Phase::Error => ("Update failed", Look::Error, "circle-alert"),
        Phase::Disabled => ("Manual updates", Look::NeutralSoft, "hand"),
        Phase::Store => (
            "Updated by the App Store",
            Look::NeutralSoft,
            "circle-check",
        ),
        Phase::Idle | Phase::Checking => return None,
    })
}

/// One line under the version: what is happening, or what can be done next (`summary`).
fn summary(updates: &Updates, settings: &Settings) -> String {
    match updates.phase {
        Phase::Checking => "Checking for updates…".into(),
        Phase::Downloading => match updates.progress {
            Some((received, total)) if total > 0 => format!(
                "{}% · {} of {}",
                (100 * received / total).min(100),
                bytes(received),
                bytes(total)
            ),
            _ => "Preparing download…".into(),
        },
        Phase::Downloaded if settings.frontend.update_install_on_quit => {
            "Installs when you quit KChess, or restart now".into()
        }
        Phase::Downloaded => "Restart KChess to install".into(),
        Phase::Installing => "Installing the update…".into(),
        Phase::Disabled => {
            "This installation cannot update itself. Download and install the latest release."
                .into()
        }
        Phase::Idle => "Not checked yet".into(),
        _ => String::new(),
    }
}

impl SettingsPage {
    pub(super) fn updates(
        &self,
        settings: &Settings,
        cx: &mut Context<Self>,
        palette: &Palette,
    ) -> Div {
        let handle = cx.global::<UpdatesHandle>().0.clone();
        let updates = handle.read(cx);
        let phase = updates.phase;
        let target = updates.version.clone().filter(|_| {
            matches!(
                phase,
                Phase::Available
                    | Phase::Downloading
                    | Phase::Downloaded
                    | Phase::Installing
                    | Phase::Error
            )
        });
        let mut line = summary(updates, settings);
        if let Some(checked) = updates.checked_at.filter(|_| target.is_none()) {
            if !line.is_empty() {
                line.push_str(" · ");
            }
            line.push_str(&format!(
                "Checked {}",
                widgets::time_ago(checked as f64, kchess_games::now_ms())
            ));
        }
        let primary = primary_button(updates, target.is_some(), &handle);
        let check = (updates.can_check()
            && !matches!(
                phase,
                Phase::Downloaded | Phase::Downloading | Phase::Installing
            ))
        .then(|| {
            Button::new("update-check")
                .when(primary.is_some(), |button| button.ghost())
                .when(primary.is_none(), |button| button.outline())
                .icon(icon("refresh-cw"))
                .label("Check for updates")
                .loading(phase == Phase::Checking)
                .disabled(phase == Phase::Checking)
                .on_click(act(&handle, |updates, cx| updates.check(cx)))
        });
        let head = update_head(updates, &line, target.is_some(), (primary, check), palette);
        let target_block = target.map(|version| target_block(updates, version, palette));
        let about = self.about_row(palette);
        let status = widgets::card(palette)
            .gap(px(14.))
            .child(head)
            .children(target_block)
            .children(updates.error.clone().map(|error| {
                h_flex()
                    .gap(px(8.))
                    .text_size(px(13.))
                    .text_color(palette.error)
                    .child(icon("circle-alert").size(px(14.)))
                    .child(error)
            }))
            .child(about);
        let mut rows = self.rows();
        if updates.can_check() {
            rows = rows
                .switch("update-auto-check", settings, true, palette)
                .switch("update-auto-download", settings, true, palette)
                .switch("update-install-on-quit", settings, true, palette);
        }
        // Every installation shows what an update brought, however it was updated, so the
        // switch stays where the updater's own are hidden.
        let rows = rows.switch("update-show-notes", settings, true, palette);
        v_flex()
            .gap(px(16.))
            .child(status)
            .child(rows.card(palette))
    }

    /// The links About gives: the website, the source, reporting a problem, and the Lichess
    /// server running now.
    fn about_row(&self, palette: &Palette) -> Div {
        h_flex()
            .gap(px(16.))
            .flex_wrap()
            .pt(px(14.))
            .border_t_1()
            .border_color(palette.border)
            .child(external_link(
                "about-website",
                "Website",
                WEBSITE.into(),
                palette,
            ))
            .child(external_link(
                "about-source",
                "Source code",
                SOURCE.into(),
                palette,
            ))
            .child(external_link(
                "about-issues",
                "Report a problem",
                ISSUES.into(),
                palette,
            ))
            .children(self.lichess_server.as_ref().map(|server| {
                let line = lichess_server_line(server);
                div()
                    .id("about-lichess-server")
                    .test_support()
                    .aria_label(line.clone())
                    .text_size(px(13.))
                    .text_color(palette.text_muted)
                    .child(line)
            }))
    }
}

/// What a click asks of the updater.
fn act(
    handle: &Entity<Updates>,
    run: fn(&mut Updates, &mut Context<Updates>),
) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
    let handle = handle.downgrade();
    move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
        handle.update(cx, run).ok();
    }
}

/// The update's next step: download it, install it, retry, or get the latest release.
fn primary_button(updates: &Updates, target: bool, handle: &Entity<Updates>) -> Option<Button> {
    match updates.phase {
        Phase::Available => Some(
            Button::new("update-download")
                .primary()
                .icon(icon("download"))
                .label("Download update")
                .on_click(act(handle, |updates, cx| updates.download(cx))),
        ),
        Phase::Downloaded => Some(
            Button::new("update-install")
                .primary()
                .icon(icon("rotate-cw"))
                .label("Restart and install")
                .on_click(|_, window, cx| ask_restart(window, cx)),
        ),
        // The download is kept when its install failed: retrying installs it again.
        Phase::Error if updates.retries_install() => Some(
            Button::new("update-retry")
                .primary()
                .icon(icon("rotate-ccw"))
                .label("Retry install")
                .on_click(|_, window, cx| ask_restart(window, cx)),
        ),
        Phase::Error if target => Some(
            Button::new("update-retry")
                .primary()
                .icon(icon("rotate-ccw"))
                .label("Retry download")
                .on_click(act(handle, |updates, cx| updates.download(cx))),
        ),
        Phase::Disabled => Some({
            let page = updates.release_page();
            Button::new("update-releases")
                .primary()
                .icon(icon("external-link"))
                .label("Get latest release")
                .on_click(move |_, _, cx| cx.open_url(&page))
        }),
        _ => None,
    }
}

/// A small link under the version.
fn update_link(id: &'static str, label: &'static str, palette: &Palette) -> Stateful<Div> {
    div()
        .id(id)
        .role(Role::Link)
        .keyboard_focus(palette.primary)
        .aria_label(label)
        .flex()
        .items_center()
        // A 24 px target, as every control's.
        .min_h(px(24.))
        .gap(px(2.))
        .text_size(px(12.))
        .text_color(palette.text_muted)
        .cursor_pointer()
        .pressable_text(palette.text)
        .child(label)
}

/// This build's own notes, in the app; a newer release's are on its page until installed.
fn whats_new(palette: &Palette) -> impl IntoElement {
    update_link("whats-new-open", "What's new", palette)
        .on_click(|_, window, cx| crate::whats_new::open(window, cx))
        .test_support()
}

/// A page outside KChess, marked with an arrow.
fn external_link(
    id: &'static str,
    label: &'static str,
    url: String,
    palette: &Palette,
) -> impl IntoElement {
    update_link(id, label, palette)
        .on_click(move |_, _, cx| cx.open_url(&url))
        .child(icon("arrow-up-right").size(px(12.)))
        .test_support()
}

/// The newer release's notes, on its page.
fn release_notes(updates: &Updates, palette: &Palette) -> Stateful<Div> {
    let page = updates.release_page();
    update_link("update-notes", "Release notes", palette)
        .on_click(move |_, _, cx| cx.open_url(&page))
        .child(icon("arrow-up-right").size(px(12.)))
}

/// KChess's icon and version, its update's state, and the buttons for its next step.
fn update_head(
    updates: &Updates,
    line: &str,
    has_target: bool,
    (primary, check): (Option<Button>, Option<Button>),
    palette: &Palette,
) -> Div {
    h_flex()
        .gap(px(16.))
        .flex_wrap()
        .child(img("icon.png").size(px(52.)).flex_none())
        .child(
            // As wide as its title and badge, so the buttons wrap below them rather than
            // over them; it still grows into the space left.
            v_flex()
                .flex_auto()
                .min_w(px(200.))
                .gap(px(4.))
                .child(
                    // On a narrow window the badge goes under the version.
                    h_flex()
                        .flex_wrap()
                        .gap(px(8.))
                        .gap_y(px(4.))
                        .child(
                            div()
                                .text_size(px(18.))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(palette.highlighted)
                                .child(format!(
                                    "KChess {}",
                                    crate::updates::client_version(&updates.current)
                                )),
                        )
                        .children(badge(updates.phase).map(|(label, look, glyph)| {
                            widgets::icon_badge(icon(glyph), label, look, palette)
                                .id("update-badge")
                                .test_support()
                                .role(Role::Status)
                                .aria_label(label)
                        })),
                )
                .child(
                    h_flex()
                        .gap(px(8.))
                        .flex_wrap()
                        .text_size(px(13.))
                        .text_color(palette.text_muted)
                        .when(!line.is_empty(), |row| row.child(line.to_string()))
                        .when(!has_target, |row| row.child(whats_new(palette))),
                ),
        )
        .child(h_flex().gap(px(8.)).children(primary).children(check))
}

/// The version an update brings, when it was released, and its download's progress.
fn target_block(updates: &Updates, version: String, palette: &Palette) -> Div {
    let percent = updates
        .progress
        .filter(|(_, total)| *total > 0)
        .map(|(received, total)| (received as f32 / total as f32).min(1.));
    v_flex()
        .gap(px(8.))
        .pt(px(14.))
        .border_t_1()
        .border_color(palette.border)
        .child(
            h_flex()
                .gap(px(8.))
                .text_size(px(13.))
                .child(widgets::badge(
                    updates.current.clone(),
                    Look::NeutralSoft,
                    palette,
                ))
                .child(icon("arrow-right").size(px(14.)))
                .child(widgets::badge(version, Look::Primary, palette)),
        )
        .child(
            h_flex()
                .gap(px(8.))
                .text_size(px(12.))
                .text_color(palette.text_muted)
                .children(updates.released.as_ref().and_then(|date| {
                    crate::dates::written_date(date)
                        .map(|date| format!("Released {}", date.strftime("%b %-d, %Y")))
                }))
                .child(release_notes(updates, palette)),
        )
        .when(updates.phase == Phase::Downloading, |block| {
            block.child(widgets::progress_bar("update-progress", percent, palette))
        })
}

/// The Lichess server running now, as About shows it: "Lichess server Nov 30, 2026 · 090c812".
fn lichess_server_line(server: &kchess_contracts::types::LichessServer) -> String {
    let commit: String = server.commit.chars().take(7).collect();
    match crate::dates::written_date(&server.date) {
        Some(built) => format!("Lichess server {} · {commit}", built.strftime("%b %-d, %Y")),
        None => format!("Lichess server {commit}"),
    }
}

impl SettingsPage {
    /// Reads the Lichess server version for About; a failure leaves the line out and is logged.
    pub(super) fn read_lichess_server(&mut self, cx: &mut Context<Self>) {
        let server = cx
            .global::<crate::core::AppCore>()
            .request(kchess_contracts::calls::LichessServer {});
        cx.spawn(async move |this, cx| {
            let Some(server) = server.await.warn_on_err() else {
                return;
            };
            this.update(cx, |this, cx| {
                this.lichess_server = Some(server);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}

#[cfg(test)]
mod lichess_server_tests {
    use super::lichess_server_line;
    use kchess_contracts::types::LichessServer;

    #[test]
    fn the_server_line_names_its_build_and_commit() {
        let server = LichessServer {
            date: "2026-11-30T16:36:04Z".into(),
            commit: "090c812efcf2f14104c60b7655ce7140c32ede25".into(),
        };
        assert_eq!(
            lichess_server_line(&server),
            "Lichess server Nov 30, 2026 · 090c812"
        );
    }
}

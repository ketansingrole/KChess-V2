//! Settings → Updates: this version, whether a newer one is out, its download and installation
//! (the app's updater draws them, `host::Updater`), the update preferences, and About's links.

use gpui_kit::component::v_flex;
use gpui_kit::*;
use kchess_contracts::types::SettingsFields;
use kchess_ui::direction::h_flex;
use kchess_ui::space;
use kchess_ui::text;
use kchess_ui::theme::font;
use kchess_ui::theme::icon_size;

use super::SettingsPage;
use crate::log::ResultExt as _;
use crate::theme::Palette;
use crate::widgets::Pressable as _;
use crate::widgets::{self, KeyboardFocus as _};
use kchess_ui::icon;

/// The landing page, the source and the issue tracker, under the version.
pub use kchess_delta::{SOURCE, WEBSITE};

impl SettingsPage {
    pub(super) fn updates(
        &self,
        settings: &SettingsFields,
        cx: &mut Context<Self>,
        palette: &Palette,
    ) -> Div {
        let updater = crate::host::updater(cx);
        let about = self.about_row(crate::host::privacy_policy(cx), palette);
        let status = match updater {
            Some(updater) => (updater.card)(about, settings, palette, cx),
            None => widgets::card(palette).gap(space::M).child(about),
        };
        let mut rows = self.rows();
        if updater.is_some_and(|updater| (updater.can_check)(cx)) {
            rows = rows
                .switch("update-auto-check", settings, true, palette)
                .switch("update-auto-download", settings, true, palette)
                .switch("update-install-on-quit", settings, true, palette);
        }
        // Every installation shows what an update brought, however it was updated, so the
        // switch stays where the updater's own are hidden.
        let rows = rows.switch("update-show-notes", settings, true, palette);
        v_flex()
            .gap(space::L)
            .child(status)
            .child(rows.card(palette))
    }

    /// The links About gives: the website, the source, reporting a problem, and the Lichess
    /// server running now.
    fn about_row(&self, open_privacy: Option<fn(&mut Window, &mut App)>, palette: &Palette) -> Div {
        h_flex()
            .gap(space::L)
            .flex_wrap()
            .pt(space::M)
            .border_t_1()
            .border_color(palette.border)
            .children(open_privacy.map(|open| {
                link("about-privacy", text::settings::PRIVACY.as_str(), palette)
                    .on_click(move |_, window, cx| open(window, cx))
                    .test_support()
            }))
            .child(external_link(
                "about-website",
                text::settings::WEBSITE.as_str(),
                WEBSITE.into(),
                palette,
            ))
            .child(external_link(
                "about-source",
                text::settings::SOURCE_CODE.as_str(),
                SOURCE.into(),
                palette,
            ))
            .child(
                link(
                    "about-issues",
                    text::settings::REPORT_A_PROBLEM_2.as_str(),
                    palette,
                )
                .on_click(|_, window, cx| {
                    window.dispatch_action(Box::new(kchess_ui_nav::page::ReportProblem), cx)
                })
                .test_support(),
            )
            .children(self.lichess_server.as_ref().map(|server| {
                let line = lichess_server_line(server);
                div()
                    .id("about-lichess-server")
                    .test_support()
                    .aria_label(line.clone())
                    .text_size(font::BODY)
                    .text_color(palette.text_muted)
                    .child(line)
            }))
    }
}

/// A small link under the version: About's, and the updater's What's new and Release notes.
pub fn link(id: &'static str, label: &'static str, palette: &Palette) -> Stateful<Div> {
    div()
        .id(id)
        .role(Role::Link)
        .keyboard_focus(palette.primary)
        .aria_label(label)
        .flex()
        .items_center()
        // A 24 px target, as every control's.
        .min_h(px(24.))
        .gap(space::XXS)
        .text_size(font::SMALL)
        .text_color(palette.text_muted)
        .cursor_pointer()
        .pressable_text(palette.text)
        .child(label)
}

/// A page outside KChess, marked with an arrow.
fn external_link(
    id: &'static str,
    label: &'static str,
    url: String,
    palette: &Palette,
) -> impl IntoElement {
    link(id, label, palette)
        .on_click(move |_, _, cx| cx.open_url(&url))
        .child(icon("arrow-up-right").size(icon_size::TINY))
        .test_support()
}

/// The Lichess server running now, as About shows it: "Lichess server Nov 30, 2026 · 090c812".
fn lichess_server_line(server: &kchess_contracts::types::LichessServer) -> String {
    let commit: String = server.commit.chars().take(7).collect();
    match crate::dates::written_date(&server.date) {
        Some(built) => text::settings::lichess_server(
            crate::dates::date_format(built, kchess_ui::locale::Form::Date),
            &commit,
        ),
        None => text::settings::lichess_server_2(&commit),
    }
}

impl SettingsPage {
    /// Reads the Lichess server version for About; a failure leaves the line out and is logged.
    pub(super) fn read_lichess_server(&mut self, cx: &mut Context<Self>) {
        let server = cx
            .global::<crate::core::AppCore>()
            .request(kchess_contracts::calls::LichessServer {});
        // gpui-lints: allow(unguarded_answer) the server's version does not change, so any answer is as good as the latest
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

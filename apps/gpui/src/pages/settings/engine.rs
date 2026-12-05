//! Settings → Chess engine: which
//! Stockfish is in use (the bundled one, the one KChess downloaded, or a file chosen), downloading
//! and deleting it, and the background game review.

use crate::log::ResultExt as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::notification::Notification;
use gpui_kit::component::{Disableable as _, Sizable as _, WindowExt as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use kchess_contracts::calls;
use kchess_contracts::types::{EngineStatus, ReviewAuto, ReviewPause, ReviewStatus, Settings};

use super::{SettingsPage, choice, info};
use crate::assets::icon;
use crate::core::AppCore;
use crate::reviews::ReviewHandle;
use crate::theme::Palette;
use crate::widgets::{self, Look};

/// Which games are reviewed automatically.
/// What a Stockfish download takes: an archive of about 50 MB and the program it unpacks.
const ENGINE_TAKES: u64 = 200 * 1024 * 1024;

const REVIEW_AUTO: [(ReviewAuto, &str); 3] = [
    (ReviewAuto::Off, "Off"),
    (ReviewAuto::Recent, "Last 30 days"),
    (ReviewAuto::All, "All"),
];

/// Which Stockfish is in use.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Source {
    Bundled,
    Downloaded,
    Custom,
}

/// The bundled one (no path), the one KChess downloaded, or a chosen file.
fn source(settings: &Settings, status: Option<&EngineStatus>) -> Source {
    let path = &settings.core.engine_path;
    if path.is_empty() {
        Source::Bundled
    } else if status.is_some_and(|status| *path == status.managed.path) {
        Source::Downloaded
    } else {
        Source::Custom
    }
}

/// Which Stockfish is in use, in words; empty until it is found ready.
pub fn engine_name(status: Option<&EngineStatus>) -> String {
    let Some(status) = status.filter(|status| status.ready) else {
        return String::new();
    };
    if status.bundled {
        "Bundled Stockfish".into()
    } else if status.path == status.managed.path {
        match &status.managed.version {
            Some(version) => format!("Downloaded Stockfish {version}"),
            None => "Downloaded Stockfish".into(),
        }
    } else {
        "Your Stockfish".into()
    }
}

/// What the background review is doing.
fn review_text(status: &ReviewStatus, auto: ReviewAuto) -> String {
    let waiting = status.waiting;
    if let Some(current) = &status.current {
        let more = if waiting > 0 {
            format!(" · {waiting} more waiting")
        } else {
            String::new()
        };
        return format!(
            "Reviewing a game: {} of {} positions{more}.",
            current.done, current.total
        );
    }
    match status.paused {
        Some(ReviewPause::Battery) => "Paused while on battery power".into(),
        Some(ReviewPause::Engine) => "Paused while the engine is in use".into(),
        Some(ReviewPause::Online) => "Paused during your online game".into(),
        Some(ReviewPause::Off) => "Games are reviewed when you ask for it".into(),
        _ if auto == ReviewAuto::Off => "Games are reviewed when you ask for it".into(),
        _ if waiting > 0 => format!(
            "{} waiting",
            crate::widgets::format_counted(waiting as f64, "game", "games")
        ),
        _ => "All caught up".into(),
    }
}

impl SettingsPage {
    /// Ask the core which engine it finds.
    pub(super) fn refresh_engine(&mut self, cx: &mut Context<Self>) {
        let read = self.engine_reads.start();
        let status = cx
            .global::<AppCore>()
            .request(calls::EngineStatus { variant: None });
        cx.spawn(async move |this, cx| {
            let status = status.await;
            this.update(cx, |this, cx| {
                if !this.engine_reads.is_current(read) {
                    return;
                }
                this.engine = status.warn_on_err();
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Set the engine path, then check the engine once the core has it; `chosen` says when a
    /// chosen file did not start as an engine.
    fn set_engine_path(
        &mut self,
        path: String,
        chosen: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        crate::settings::change(cx, move |settings| settings.core.engine_path = path);
        let saved = crate::settings::flush(cx);
        cx.spawn_in(window, async move |this, cx| {
            let _ = saved.await;
            let status = this
                .update(cx, |this, cx| {
                    let read = this.engine_reads.start();
                    let status = cx
                        .global::<AppCore>()
                        .request(calls::EngineStatus { variant: None });
                    (read, status)
                })
                .ok();
            let Some((read, status)) = status else { return };
            let status: Option<EngineStatus> = status.await.warn_on_err();
            this.update_in(cx, |this, window, cx| {
                if !this.engine_reads.is_current(read) {
                    return;
                }
                let ready = status.as_ref().is_some_and(|status| status.ready);
                this.engine = status;
                if chosen && !ready {
                    window.push_notification(
                        "That file did not start as a chess engine. Choose a UCI engine such as \
                         Stockfish.",
                        cx,
                    );
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Use the engine at `path`, as a Use button does.
    #[cfg(test)]
    pub(crate) fn use_engine(&mut self, path: String, window: &mut Window, cx: &mut Context<Self>) {
        self.set_engine_path(path, false, window, cx);
    }

    /// Any file may be picked; the core trusts it as an engine path.
    fn choose_engine(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let chosen = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Choose".into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = chosen.await else {
                return;
            };
            let Some(path) = paths.first().map(|path| path.to_string_lossy().to_string()) else {
                return;
            };
            let trusted = this
                .update(cx, |_, cx| {
                    cx.global::<AppCore>()
                        .request(calls::TrustEnginePath { path: path.clone() })
                })
                .ok();
            if let Some(trusted) = trusted {
                trusted.await.log_err();
            }
            this.update_in(cx, |this, window, cx| {
                this.set_engine_path(path, true, window, cx)
            })
            .ok();
        })
        .detach();
    }

    /// Download Stockfish (`install_engine`) once the disk has room for it.
    pub(super) fn install_engine_with_room(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.engine_busy {
            return;
        }
        let this = cx.entity().downgrade();
        crate::room::with_room(
            Some(ENGINE_TAKES),
            "Download anyway",
            window,
            cx,
            move |window, cx| {
                this.update(cx, |this, cx| this.install_engine(window, cx))
                    .ok();
            },
        );
    }

    /// Check for the latest native Stockfish and download it if needed. A first download becomes
    /// the engine in use; updating an existing copy leaves the current choice alone.
    fn install_engine(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.engine_busy {
            return;
        }
        let had_download = self
            .engine
            .as_ref()
            .is_some_and(|status| status.managed.installed);
        self.engine_busy = true;
        cx.notify();
        let install = cx.global::<AppCore>().request(calls::InstallEngine {});
        cx.spawn_in(window, async move |this, cx| {
            let result = install.await;
            this.update_in(cx, |this, window, cx| {
                this.engine_busy = false;
                let result = match result {
                    Ok(result) => result,
                    Err(cause) => {
                        window.push_notification(
                            Notification::error(kchess_ui_app::loading::failure("engine", &cause))
                                .title("Could not download Stockfish"),
                            cx,
                        );
                        cx.notify();
                        return;
                    }
                };
                let version = result.version;
                if !result.updated {
                    window.push_notification(
                        SharedString::from(format!(
                            "You already have the latest Stockfish ({version})"
                        )),
                        cx,
                    );
                    this.refresh_engine(cx);
                } else if had_download {
                    window.push_notification(
                        SharedString::from(format!("Stockfish updated to {version}")),
                        cx,
                    );
                    this.refresh_engine(cx);
                } else {
                    window.push_notification(
                        SharedString::from(format!("Stockfish {version} downloaded")),
                        cx,
                    );
                    this.set_engine_path(result.path, false, window, cx);
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    pub(super) fn ask_delete_engine(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let page = cx.entity().downgrade();
        crate::widgets::confirm_danger(
            window,
            cx,
            "Delete downloaded Stockfish?",
            "This removes the copy KChess downloaded. The bundled engine and any executable you \
             chose yourself are not touched, and you can download it again later.",
            "Delete",
            move |window, cx| {
                page.update(cx, |page, cx| page.delete_engine(window, cx))
                    .ok();
            },
        );
    }

    /// Delete the downloaded engine; when it was in use, the bundled one takes over.
    fn delete_engine(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let managed = self
            .engine
            .as_ref()
            .map(|status| status.managed.path.clone())
            .unwrap_or_default();
        self.engine_busy = true;
        cx.notify();
        let delete = cx.global::<AppCore>().request(calls::DeleteEngine {});
        cx.spawn_in(window, async move |this, cx| {
            let result = delete.await;
            this.update_in(cx, |this, window, cx| {
                this.engine_busy = false;
                if let Err(cause) = result {
                    window.push_notification(
                        Notification::error(kchess_ui_app::loading::failure("engine", &cause))
                            .title("Could not delete Stockfish"),
                        cx,
                    );
                    cx.notify();
                    return;
                }
                let in_use = cx
                    .global::<crate::settings::SettingsHandle>()
                    .0
                    .read(cx)
                    .settings
                    .core
                    .engine_path
                    == managed;
                if in_use {
                    this.set_engine_path(String::new(), false, window, cx);
                } else {
                    this.refresh_engine(cx);
                }
                window.push_notification("Downloaded Stockfish deleted", cx);
            })
            .ok();
        })
        .detach();
    }

    /// One engine, its badge ("In use"), and its buttons.
    pub(super) fn engine_option(
        &self,
        title: impl Into<SharedString>,
        description: String,
        badge: Option<&'static str>,
        buttons: Vec<AnyElement>,
        palette: &Palette,
    ) -> AnyElement {
        let head = v_flex()
            .min_w_0()
            .gap(px(4.))
            .child(
                h_flex()
                    .gap(px(8.))
                    .child(
                        div()
                            .text_size(px(14.))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(palette.highlighted)
                            .truncate()
                            .child(title.into()),
                    )
                    .when_some(badge, |head, badge| {
                        head.child(widgets::badge(badge, Look::Primary, palette))
                    }),
            )
            .child(
                div()
                    .text_size(px(12.))
                    .text_color(palette.text_muted)
                    .child(description),
            );
        // The buttons wrap rather than run past a narrow window.
        let controls = h_flex().flex_wrap().gap(px(8.)).children(buttons);
        if self.narrow() {
            v_flex()
                .gap(px(8.))
                .child(head)
                .child(controls)
                .into_any_element()
        } else {
            crate::widgets::resettable_row(head.min_w(px(200.)), controls, None).into_any_element()
        }
    }

    /// Using an engine found at `path`; the bundled one's is empty.
    fn use_button(&self, id: &'static str, path: String, cx: &Context<Self>) -> AnyElement {
        let busy = self.engine_busy;
        Button::new(id)
            .outline()
            .small()
            .label("Use")
            .disabled(busy)
            .on_click(cx.listener(move |this, _, window, cx| {
                this.set_engine_path(path.clone(), false, window, cx)
            }))
            .into_any_element()
    }

    /// The downloaded Stockfish's buttons: use it, download or update it, delete it.
    fn downloaded_buttons(
        &self,
        managed: Option<&kchess_contracts::types::EngineManaged>,
        source: Source,
        can_download: bool,
        palette: &Palette,
        cx: &Context<Self>,
    ) -> Vec<AnyElement> {
        let busy = self.engine_busy;
        let installed = managed.is_some_and(|managed| managed.installed);
        let mut downloaded_buttons = Vec::new();
        if installed && source != Source::Downloaded {
            let path = managed
                .map(|managed| managed.path.clone())
                .unwrap_or_default();
            downloaded_buttons.push(self.use_button("engine-use-downloaded", path, cx));
        }
        if can_download {
            downloaded_buttons.push(
                Button::new("engine-download")
                    .outline()
                    .small()
                    .icon(icon("download"))
                    .label(if installed {
                        "Check for update"
                    } else {
                        "Download"
                    })
                    .loading(busy)
                    .disabled(busy)
                    .on_click(
                        cx.listener(|this, _, window, cx| {
                            this.install_engine_with_room(window, cx)
                        }),
                    )
                    .into_any_element(),
            );
        }
        if installed {
            downloaded_buttons.push(
                Button::new("engine-delete")
                    .ghost()
                    .small()
                    .icon(icon("trash-2"))
                    .label("Delete")
                    .text_color(palette.error)
                    .disabled(busy)
                    .on_click(cx.listener(|this, _, window, cx| this.ask_delete_engine(window, cx)))
                    .into_any_element(),
            );
        }
        downloaded_buttons
    }

    /// `#settings-review`: game review's title and status above its rows.
    fn review_card(
        &self,
        settings: &Settings,
        palette: &Palette,
        cx: &Context<Self>,
    ) -> AnyElement {
        let review = cx.global::<ReviewHandle>().0.read(cx).status.clone();
        let auto = settings.core.review_auto;
        let review_rows = self
            .rows()
            .row(
                "Review my games automatically",
                Some("Runs in the background after syncing".into()),
                choice(
                    "review-auto",
                    &super::items(&REVIEW_AUTO),
                    auto,
                    |s, value| s.core.review_auto = value,
                    palette,
                ),
                Some(super::defaults::Reset::new(
                    kchess_ui_app::settings::SettingKey::ReviewAuto,
                    settings,
                    |d| super::name_of(&REVIEW_AUTO, d.core.review_auto),
                )),
                palette,
            )
            .switch("review-battery", settings, auto != ReviewAuto::Off, palette);
        review_rows
            .card_under(
                Some(
                    info(
                        "Game review",
                        Some(review_text(&review, auto).into()),
                        palette,
                    )
                    .into_any_element(),
                ),
                palette,
            )
            .into_any_element()
    }

    pub(super) fn engine(
        &self,
        settings: &Settings,
        cx: &mut Context<Self>,
        palette: &Palette,
    ) -> Div {
        let status = self.engine.as_ref();
        let ready = status.is_some_and(|status| status.ready);
        let name = engine_name(status);
        let source = source(settings, status);
        let busy = self.engine_busy;
        let managed = status.map(|status| status.managed.clone());
        let can_download = status.is_some_and(|status| status.can_download);
        let downloaded = match &managed {
            Some(managed) if managed.installed => managed.version.as_ref().map_or_else(
                || "Installed".to_string(),
                |version| format!("Version {version}"),
            ),
            _ if status.is_some() && !can_download => {
                "No official download is available for this platform".into()
            }
            _ => "Official native build".into(),
        };
        let custom = if source == Source::Custom {
            settings.core.engine_path.clone()
        } else {
            "Stockfish executable".into()
        };
        let mut bundled_buttons = Vec::new();
        if source != Source::Bundled {
            bundled_buttons.push(self.use_button("engine-use-bundled", String::new(), cx));
        }
        let downloaded_buttons =
            self.downloaded_buttons(managed.as_ref(), source, can_download, palette, cx);
        let custom_buttons = vec![
            Button::new("engine-choose")
                .outline()
                .small()
                .icon(icon("folder-open"))
                .label("Choose file…")
                .disabled(busy)
                .on_click(cx.listener(|this, _, window, cx| this.choose_engine(window, cx)))
                .into_any_element(),
        ];
        let status_badge = if ready {
            widgets::badge("Ready", Look::Success, palette)
                .child(icon("circle-check").size(px(14.)))
        } else {
            widgets::badge("Not found", Look::Warning, palette)
                .child(icon("triangle-alert").size(px(14.)))
        };
        let mut rows = self.rows().row(
            "Status",
            Some(if ready && !name.is_empty() {
                name.into()
            } else {
                "Choose an available engine below".into()
            }),
            h_flex().child(status_badge),
            None,
            palette,
        );
        rows.rows.push(self.engine_option(
            "Bundled Stockfish 19 lite",
            "Included".into(),
            (source == Source::Bundled).then_some("In use"),
            bundled_buttons,
            palette,
        ));
        // The App Store's KChess runs only the Stockfish it comes with: the store forbids
        // downloading programs, and the sandbox cannot keep a chosen executable across launches.
        if !kchess_host::app_store() {
            rows.rows.push(self.engine_option(
                "Downloaded Stockfish",
                downloaded,
                (source == Source::Downloaded).then_some("In use"),
                downloaded_buttons,
                palette,
            ));
            rows.rows.push(self.engine_option(
                "Your own executable",
                custom,
                (source == Source::Custom).then_some("In use"),
                custom_buttons,
                palette,
            ));
        }
        // `#settings-review`: one card, its title and status above the rows.
        v_flex()
            .gap(px(16.))
            .child(rows.card(palette))
            .children(self.lichess_engines(cx, palette))
            .child(self.review_card(settings, palette, cx))
    }
}

#[cfg(test)]
mod tests {
    use super::{engine_name, review_text};
    use kchess_contracts::types::{EngineManaged, EngineStatus, ReviewAuto};
    use serde_json::json;

    fn queue(status: serde_json::Value) -> kchess_contracts::types::ReviewStatus {
        serde_json::from_value(status).expect("a review status")
    }

    fn status(path: &str, bundled: bool) -> EngineStatus {
        EngineStatus {
            identity: None,
            ready: true,
            path: path.into(),
            bundled,
            managed: EngineManaged {
                installed: true,
                path: "/managed/stockfish".into(),
                version: Some("17.1".into()),
                bytes: 0,
            },
            can_download: true,
        }
    }

    #[test]
    fn the_engine_in_use_is_named() {
        assert_eq!(engine_name(Some(&status("", true))), "Bundled Stockfish");
        assert_eq!(
            engine_name(Some(&status("/managed/stockfish", false))),
            "Downloaded Stockfish 17.1"
        );
        assert_eq!(engine_name(Some(&status("/mine", false))), "Your Stockfish");
        assert_eq!(engine_name(None), "");
    }

    #[test]
    fn the_review_queue_is_described() {
        assert_eq!(
            review_text(
                &queue(json!({
                    "current": { "key": "k", "done": 3, "total": 40, "background": true },
                    "waiting": 2
                })),
                ReviewAuto::All
            ),
            "Reviewing a game: 3 of 40 positions · 2 more waiting."
        );
        assert_eq!(
            review_text(
                &queue(json!({ "paused": "battery", "waiting": 0 })),
                ReviewAuto::All
            ),
            "Paused while on battery power"
        );
        assert_eq!(
            review_text(&queue(json!({ "waiting": 0 })), ReviewAuto::Off),
            "Games are reviewed when you ask for it"
        );
        assert_eq!(
            review_text(&queue(json!({ "waiting": 4 })), ReviewAuto::Recent),
            "4 games waiting"
        );
        assert_eq!(
            review_text(&queue(json!({ "waiting": 1 })), ReviewAuto::Recent),
            "1 game waiting"
        );
        assert_eq!(
            review_text(&queue(json!({ "waiting": 0 })), ReviewAuto::Recent),
            "All caught up"
        );
    }
}

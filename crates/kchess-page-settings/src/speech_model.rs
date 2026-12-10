//! The speech model offline voice input listens with, as Settings → Storage lists it: its
//! size, or its download's progress, with Download and Delete.

use futures::StreamExt as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{Disableable as _, Sizable as _};
use gpui_kit::*;
use kchess_contracts::voice::{Phase, Progress, Status};
use kchess_ui::text;

use super::{Section, SettingsPage};
use crate::widgets::{self, DownloadRow};
use kchess_ui::icon;

/// How often the row looks again while the model is being prepared elsewhere.
const BUSY_POLL: std::time::Duration = std::time::Duration::from_secs(2);
/// What the model takes: a 50 MB download unpacked to at most 200 MB.
const MODEL_TAKES: u64 = 250 * 1024 * 1024;

impl SettingsPage {
    /// Whether the speech model is installed (`voiceModelStatus`); checked again while busy.
    pub(super) fn refresh_voice_model(&mut self, cx: &mut Context<Self>) {
        let status = kchess_ui_board::voice::model_status(cx);
        cx.spawn(async move |this, cx| {
            let status = status.await;
            let busy = status.as_ref().is_some_and(|status| status.busy);
            this.update(cx, |this, cx| {
                if !this.voice_downloading {
                    match status {
                        Some(status) => this.voice_model = Some(status),
                        None => {
                            this.voice_model_error =
                                Some(text::settings::COULD_NOT_CHECK_THE_VOICE_MODEL.into())
                        }
                    }
                }
                cx.notify();
            })
            .ok();
            if busy {
                cx.background_executor().timer(BUSY_POLL).await;
                this.update(cx, |this, cx| {
                    if this.section == Section::Storage {
                        this.refresh_voice_model(cx);
                    }
                })
                .ok();
            }
        })
        .detach();
    }

    /// Download and prepare the model, once the disk has room for it.
    fn download_voice_model_with_room(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let this = cx.entity().downgrade();
        crate::room::with_room(
            Some(MODEL_TAKES),
            text::settings::DOWNLOAD_ANYWAY.as_str(),
            window,
            cx,
            move |_, cx| {
                this.update(cx, |this, cx| this.download_voice_model(cx))
                    .ok();
            },
        );
    }

    /// Download and prepare the model now.
    fn download_voice_model(&mut self, cx: &mut Context<Self>) {
        if self.voice_downloading || self.voice_model.as_ref().is_some_and(|status| status.busy) {
            return;
        }
        self.voice_downloading = true;
        self.voice_model_error = None;
        let (sender, mut updates) = futures::channel::mpsc::unbounded::<Progress>();
        let listener: kchess_ui_board::voice::Listener =
            std::sync::Arc::new(move |progress: &Progress| {
                let _ = sender.unbounded_send(progress.clone());
            });
        let download = kchess_ui_board::voice::download_model(listener, cx);
        cx.spawn(async move |this, cx| {
            let watch = {
                let this = this.clone();
                let mut cx = cx.clone();
                async move {
                    while let Some(progress) = updates.next().await {
                        this.update(&mut cx, |this, cx| {
                            this.voice_model = Some(Status {
                                installed: false,
                                bytes: 0,
                                busy: true,
                                progress: Some(progress),
                            });
                            cx.notify();
                        })
                        .ok();
                    }
                }
            };
            let (outcome, ()) = futures::join!(download, watch);
            this.update(cx, |this, cx| {
                this.voice_downloading = false;
                let failed = match outcome {
                    Some(Ok(())) => None,
                    Some(Err(cause)) => Some(cause),
                    None => Some(text::settings::COULD_NOT_DOWNLOAD_THE_VOICE_MODEL.to_string()),
                };
                if let Some(cause) = failed {
                    crate::log::write(
                        kchess_contracts::Level::Warn,
                        "speech-model",
                        &format!("Could not download the voice model: {cause}"),
                    );
                    this.voice_model_error = Some(cause.into());
                }
                this.refresh_voice_model(cx);
                this.refresh_free_space(cx);
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    fn ask_delete_voice_model(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let this = cx.entity().downgrade();
        widgets::confirm_danger(
            window,
            cx,
            text::settings::DELETE_THE_SPEECH_MODEL,
            text::settings::VOICE_INPUT_STOPS_WORKING_UNTIL_YOU,
            text::settings::DELETE,
            move |_, cx| {
                this.update(cx, |this, cx| this.delete_voice_model(cx)).ok();
            },
        );
    }

    fn delete_voice_model(&mut self, cx: &mut Context<Self>) {
        self.voice_model_error = None;
        let delete = kchess_ui_board::voice::delete_model(cx);
        cx.spawn(async move |this, cx| {
            let deleted = delete.await;
            this.update(cx, |this, cx| {
                if let Err(cause) = deleted {
                    this.voice_model_error =
                        Some(kchess_ui_app::loading::failure("speech-model", &cause).into());
                }
                this.refresh_voice_model(cx);
                this.refresh_free_space(cx);
            })
            .ok();
        })
        .detach();
    }

    /// The speech model's row: its size, or how far its download has come.
    pub(super) fn voice_model_row(&self, cx: &mut Context<Self>) -> DownloadRow {
        let status = self.voice_model.as_ref();
        let busy = self.voice_downloading || status.is_some_and(|status| status.busy);
        let row = |detail: String| {
            DownloadRow::new(
                "storage-voice",
                icon("mic"),
                text::settings::VOICE_INPUT,
                detail,
            )
            .error("storage-voice-error", self.voice_model_error.clone())
        };
        if busy {
            let progress = status.and_then(|status| status.progress.as_ref());
            let share = progress.and_then(|progress| {
                let total = progress.total.filter(|total| *total > 0)?;
                Some((progress.received as f64 / total as f64).min(1.) as f32)
            });
            return row(progress_text(progress)).progress(share);
        }
        match status {
            None => row(text::settings::CHECKING_THE_SPEECH_MODEL.into()),
            Some(status) if status.installed => row(text::settings::english_speech_model(
                widgets::format_bytes(status.bytes as f64),
            ))
            .action(
                Button::new("storage-voice-delete")
                    .ghost()
                    .small()
                    .icon(icon("trash-2"))
                    .accessibility_label(text::settings::DELETE_THE_SPEECH_MODEL_2)
                    .on_click(
                        cx.listener(|this, _, window, cx| this.ask_delete_voice_model(window, cx)),
                    ),
            ),
            Some(_) => row(text::settings::ENGLISH_SPEECH_MODEL_ABOUT_50_MB.into()).action(
                Button::new("storage-voice-download")
                    .outline()
                    .small()
                    .icon(icon("download"))
                    .label(text::settings::DOWNLOAD)
                    .disabled(!crate::network::online(cx))
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.download_voice_model_with_room(window, cx)
                    })),
            ),
        }
    }
}

/// How far the model's download has come, in words.
fn progress_text(progress: Option<&Progress>) -> String {
    match progress {
        None => text::settings::CHECKING_THE_SPEECH_MODEL.to_string(),
        Some(progress) => match progress.phase {
            Phase::Checking => text::settings::CHECKING_THE_SPEECH_MODEL.to_string(),
            Phase::Preparing => text::settings::PREPARING_OFFLINE_SPEECH_RECOGNITION.to_string(),
            Phase::Downloading => {
                let received = widgets::format_bytes(progress.received as f64);
                match progress.total {
                    Some(total) => text::settings::downloading_of(
                        &received,
                        widgets::format_bytes(total as f64),
                    ),
                    None => text::settings::downloading(&received),
                }
            }
        },
    }
}

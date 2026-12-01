//! Private notes about a player: the account's own, which only it sees on Lichess.

use super::*;
use kchess_contracts::check::NoteText;
use kchess_contracts::types::PlayerNote;

impl PlayersPage {
    /// The active account's notes about the open player.
    pub(super) fn load_notes(&mut self, account: String, username: &str, cx: &mut Context<Self>) {
        self.notes = None;
        self.notes_reconnect = false;
        let notes = cx.global::<AppCore>().request(calls::PlayerNotes {
            account: Username(account),
            username: Username(username.to_string()),
        });
        self.notes_loading.load(
            cx,
            "players",
            |this: &mut Self| &mut this.notes_loading,
            notes,
            |this, answer, _| match answer {
                Ok(Reply::Done(notes)) => this.notes = Some(notes),
                Ok(Reply::NeedsReconnect) => this.notes_reconnect = true,
                Err(_) => {}
            },
        );
    }

    fn open_note(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(account), Some(username)) = (self.extras_account.clone(), self.username()) else {
            return;
        };
        let page = cx.entity().downgrade();
        let dialog = cx.new(|cx| NoteDialog::new(page, account, username, window, cx));
        let field = dialog.read(cx).text.clone();
        widgets::open_dialog(window, cx, move |modal, _, _| {
            modal.title("Add note").w(px(480.)).child(dialog.clone())
        });
        window.defer(cx, move |window, cx| {
            field.update(cx, |field, cx| field.focus(window, cx));
        });
    }

    /// Notes, for a connected account looking at someone else.
    pub(super) fn notes_card(&self, palette: &Palette, cx: &mut Context<Self>) -> Option<Div> {
        let account = self.extras_account.clone()?;
        let username = self.username()?;
        // Kid mode on Lichess keeps no notes.
        if account.eq_ignore_ascii_case(&username)
            || crate::accounts::handle(cx).read(cx).kid_mode(cx)
        {
            return None;
        }
        let card = widgets::card(palette).gap(px(8.)).child(
            h_flex()
                .justify_between()
                .items_center()
                .child(widgets::heading("Notes", palette))
                .child(
                    Button::new("players-note-add")
                        .small()
                        .ghost()
                        .icon(icon("plus"))
                        .label("Add note")
                        .disabled(self.notes.is_none())
                        .on_click(cx.listener(|this, _, window, cx| this.open_note(window, cx))),
                ),
        );
        if self.notes_reconnect {
            return Some(card.child(widgets::reconnect_banner(
                "players-notes-reconnect",
                format!("Connect @{account} again to allow notes"),
                false,
            )));
        }
        if let Some(error) = self.notes_loading.error() {
            return Some(card.child(widgets::retry_line(
                "players-notes-retry",
                error.clone(),
                palette.error,
                cx.listener(move |this, _, _, cx| this.load_notes(account.clone(), &username, cx)),
            )));
        }
        let Some(notes) = &self.notes else {
            return Some(card.child(widgets::loading_rows(
                "players-notes-loading",
                "Loading…",
                2,
                palette,
            )));
        };
        if notes.is_empty() {
            return Some(card.child(widgets::hint("Only you see notes", palette)));
        }
        let now = js_now();
        Some(card.children(notes.iter().enumerate().map(|(index, note)| {
            v_flex()
                .id(("players-note", index))
                .test_support()
                .aria_label(SharedString::from(note.text.clone()))
                .gap(px(2.))
                .py(px(4.))
                .border_t_1()
                .border_color(palette.border)
                .child(div().text_size(px(13.)).child(note.text.clone()))
                .child(
                    div()
                        .text_size(px(12.))
                        .text_color(palette.text_muted)
                        .child(widgets::time_ago(note.date as f64, now)),
                )
        })))
    }

    /// Whether the open player's notes were read, for tests.
    #[cfg(test)]
    pub(crate) fn notes_read(&self) -> bool {
        self.notes.is_some()
    }

    /// A note added: shown first, as Lichess lists them.
    fn note_added(&mut self, text: String) {
        if let Some(notes) = &mut self.notes {
            notes.insert(
                0,
                PlayerNote {
                    text,
                    date: js_now() as i64,
                },
            );
        }
    }
}

/// Milliseconds since 1970, as Lichess dates notes.
fn js_now() -> f64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0., |since| since.as_millis() as f64)
}

/// The dialog that writes a note.
pub struct NoteDialog {
    page: WeakEntity<PlayersPage>,
    account: String,
    username: String,
    pub(super) text: Entity<TextareaState>,
    saving: Loading,
    reconnect: bool,
    _subscriptions: Vec<Subscription>,
}

impl NoteDialog {
    fn new(
        page: WeakEntity<PlayersPage>,
        account: String,
        username: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> NoteDialog {
        let text = cx.new(|cx| {
            TextareaState::new(window, cx)
                .rows(4)
                .placeholder(format!("A note about @{username}"))
        });
        let subscriptions = vec![cx.observe(&text, |_, _, cx| cx.notify())];
        NoteDialog {
            page,
            account,
            username,
            text,
            saving: Loading::default(),
            reconnect: false,
            _subscriptions: subscriptions,
        }
    }

    fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.text.read(cx).value().trim().to_string();
        if text.is_empty() || self.saving.busy() {
            return;
        }
        let turn = self.saving.start();
        self.reconnect = false;
        cx.notify();
        let save = cx.global::<AppCore>().request(calls::AddPlayerNote {
            account: Username(self.account.clone()),
            username: Username(self.username.clone()),
            text: NoteText(text.clone()),
        });
        cx.spawn_in(window, async move |this, cx| {
            let answer = save.await;
            this.update_in(cx, |this, window, cx| {
                if !this.saving.settle(turn, "players", &answer) {
                    return;
                }
                match answer {
                    Ok(Reply::NeedsReconnect) => this.reconnect = true,
                    Ok(Reply::Done(_)) => {
                        this.page
                            .update(cx, |page, cx| {
                                page.note_added(text);
                                cx.notify();
                            })
                            .ok();
                        window.close_dialog(cx);
                    }
                    Err(_) => {}
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}

impl Render for NoteDialog {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = *cx.global::<Palette>();
        let empty = self.text.read(cx).value().trim().is_empty();
        v_flex()
            .gap(px(12.))
            .when(self.reconnect, |dialog| {
                dialog.child(widgets::reconnect_banner(
                    "players-note-reconnect",
                    format!("Connect @{} again to allow notes", self.account),
                    true,
                ))
            })
            .child(Textarea::new(&self.text).aria_label("Note"))
            .child(widgets::dialog_footer(
                self.saving
                    .error()
                    .cloned()
                    .map(|error| ("players-note-error", error)),
                None,
                [
                    Button::new("players-note-cancel")
                        .ghost()
                        .label("Cancel")
                        .on_click(|_, window, cx| window.close_dialog(cx))
                        .into_any_element(),
                    Button::new("players-note-save")
                        .primary()
                        .icon(icon("check"))
                        .label("Save")
                        .loading(self.saving.busy())
                        .disabled(empty)
                        .on_click(cx.listener(|this, _, window, cx| this.save(window, cx)))
                        .into_any_element(),
                ],
                &palette,
            ))
    }
}

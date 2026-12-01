//! A game link: Lichess pairs the first two players who open it, or seats whoever opens a colour
//! link as that colour. It takes the form's clock, variant and rating, and can be withdrawn.

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{Sizable as _, WindowExt as _, h_flex, v_flex};
use gpui_kit::*;
use kchess_app::loading::Loading;
use kchess_contracts::calls;
use kchess_contracts::check::{GameId, Username};
use kchess_contracts::types::{ChallengeColor, GameLinks, OnlineOptions, Reply};

use super::OnlinePage;
use crate::assets::icon;
use crate::core::AppCore;
use crate::theme::{Palette, radii};
use crate::widgets;

/// The game link made on the page, and its requests.
#[derive(Default)]
pub(super) struct GameLink {
    /// The link while it is open, and the account that made it.
    links: Option<(String, GameLinks)>,
    /// Making the link, or withdrawing it.
    request: Loading,
    /// Lichess refused the account's login: it must connect again.
    reconnect: Option<String>,
}

/// The form's game as a game link asks for it: its clock or days a move, variant and rating,
/// made by the active account.
fn link_options(form: &crate::online::Form, account: String) -> OnlineOptions {
    OnlineOptions {
        minutes: form.minutes as u32,
        increment: form.increment as u32,
        days: form.correspondence.then_some(form.days as u32),
        variant: Some(form.variant)
            .filter(|variant| *variant != kchess_domain::variant::Variant::Standard),
        fen: None,
        color: ChallengeColor::Random,
        rated: form.rated && !form.computer,
        target: None,
        account: Some(account),
        ai_level: None,
    }
}

impl OnlinePage {
    /// Make a game link from the form, as the active account.
    fn create_game_link(&mut self, cx: &mut Context<Self>) {
        let account = crate::accounts::handle(cx)
            .read(cx)
            .active(cx)
            .unwrap_or_default();
        if account.is_empty() || self.game_link.request.busy() {
            return;
        }
        let options = link_options(&crate::online::handle(cx).read(cx).form, account.clone());
        self.game_link.reconnect = None;
        let request = cx
            .global::<AppCore>()
            .request(calls::CreateGameLink { options });
        self.game_link.request.load(
            cx,
            "online-game",
            |page| &mut page.game_link.request,
            request,
            move |page, answer, _| match answer {
                Ok(Reply::Done(links)) => page.game_link.links = Some((account, links)),
                Ok(Reply::NeedsReconnect) => page.game_link.reconnect = Some(account),
                Err(_) => {}
            },
        );
        cx.notify();
    }

    /// Withdraw the game link: nobody can join through it any more.
    fn cancel_game_link(&mut self, cx: &mut Context<Self>) {
        let Some((account, links)) = self.game_link.links.clone() else {
            return;
        };
        self.game_link.reconnect = None;
        let request = cx.global::<AppCore>().request(calls::CancelGameLink {
            account: Username(account.clone()),
            id: GameId(links.id),
        });
        self.game_link.request.load(
            cx,
            "online-game",
            |page| &mut page.game_link.request,
            request,
            move |page, answer, _| match answer {
                Ok(Reply::Done(_)) => page.game_link.links = None,
                Ok(Reply::NeedsReconnect) => page.game_link.reconnect = Some(account),
                Err(_) => {}
            },
        );
        cx.notify();
    }

    pub(super) fn game_link_card(&self, cx: &mut Context<Self>, palette: &Palette) -> Div {
        let link = &self.game_link;
        let busy = link.request.busy();
        // Without a link, its button alone, as Tournaments' is.
        let mut card = if link.links.is_none() {
            v_flex().gap(px(8.))
        } else {
            widgets::card(palette)
                .gap(px(8.))
                .child(widgets::heading("Game link", palette))
        };
        match &link.links {
            None => {
                card = card.child(
                    Button::new("online-game-link")
                        .outline()
                        .w_full()
                        .icon(icon("link"))
                        .label("Create a game link")
                        .loading(busy)
                        .on_click(cx.listener(|page, _, _, cx| page.create_game_link(cx))),
                );
            }
            Some((_, links)) => {
                let rows = [
                    ("Anyone", links.url.clone(), "Copy the game link"),
                    ("White", links.url_white.clone(), "Copy White's link"),
                    ("Black", links.url_black.clone(), "Copy Black's link"),
                ];
                for (index, (label, url, copy)) in rows.into_iter().enumerate() {
                    let copied = url.clone();
                    card = card.child(
                        h_flex()
                            .gap(px(8.))
                            .text_size(px(13.))
                            .child(
                                div()
                                    .w(px(56.))
                                    .flex_none()
                                    .text_color(palette.text_muted)
                                    .child(label),
                            )
                            .child(div().flex_1().min_w_0().truncate().child(url))
                            .child(
                                Button::new(("online-link-copy", index))
                                    .small()
                                    .ghost()
                                    .icon(icon("copy"))
                                    .accessibility_label(copy)
                                    .on_click(move |_, window, cx| {
                                        cx.write_to_clipboard(ClipboardItem::new_string(
                                            copied.clone(),
                                        ));
                                        window.push_notification("Link copied", cx);
                                    }),
                            ),
                    );
                }
                card = card.child(
                    Button::new("online-link-cancel")
                        .small()
                        .outline()
                        .danger()
                        .icon(icon("x"))
                        .label("Cancel link")
                        .loading(busy)
                        .on_click(cx.listener(|_, _, window, cx| {
                            let page = cx.entity().downgrade();
                            widgets::confirm_danger(
                                window,
                                cx,
                                "Cancel this game link?",
                                "Nobody can join the game through it after this",
                                "Cancel link",
                                move |_, cx| {
                                    page.update(cx, |page, cx| page.cancel_game_link(cx)).ok();
                                },
                            );
                        })),
                );
            }
        }
        if let Some(account) = &link.reconnect {
            card = card.child(reconnect_banner("online-link-reconnect", account, palette));
        }
        card.children(link.request.error().cloned().map(|error| {
            div()
                .text_size(px(12.))
                .text_color(palette.error)
                .child(error)
        }))
    }
}

/// Lichess refused `account`'s login: connect it again, as a message's dialog asks.
pub(super) fn reconnect_banner(id: &'static str, account: &str, palette: &Palette) -> Div {
    h_flex()
        .gap(px(8.))
        .p(px(12.))
        .rounded(radii::BOX)
        .bg(crate::theme::tint(palette.warning, 10.))
        .text_size(px(13.))
        .child(icon("key-round").size(px(16.)).text_color(palette.warning))
        .child(v_flex().flex_1().child(format!(
            "Lichess needs a new permission. Connect @{account} again."
        )))
        .child(
            Button::new(id)
                .small()
                .outline()
                .icon(icon("log-in"))
                .label("Reconnect")
                .on_click(|_, window, cx| {
                    crate::accounts::handle(cx)
                        .update(cx, |accounts, cx| accounts.connect(window, cx));
                }),
        )
}

#[cfg(test)]
mod tests {
    use super::link_options;
    use crate::online::Form;
    use kchess_domain::variant::Variant;

    /// A game link takes the form's game, never rated against the computer, and names no
    /// opponent.
    #[test]
    fn a_game_link_takes_the_forms_game() {
        let mut form = Form {
            minutes: 5.,
            increment: 3.,
            rated: true,
            variant: Variant::Atomic,
            ..Form::default()
        };
        let options = link_options(&form, "Alice".into());
        assert_eq!((options.minutes, options.increment), (5, 3));
        assert_eq!(
            (options.days, options.variant),
            (None, Some(Variant::Atomic))
        );
        assert!(options.rated);
        assert_eq!((options.target, options.ai_level), (None, None));
        form.correspondence = true;
        form.computer = true;
        let options = link_options(&form, "Alice".into());
        assert_eq!(options.days, Some(3));
        assert!(!options.rated);
    }
}

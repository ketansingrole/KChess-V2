//! What waits on a player above the moves: offers, a move to confirm and a rematch.

use super::*;
use kchess_ui::space;
use kchess_ui::theme::font;
use kchess_ui::theme::icon_size;

/// An offer or a notice above the moves.
fn offer(glyph: &'static str, text: String, buttons: Vec<AnyElement>, palette: &Palette) -> Div {
    h_flex()
        .gap(space::S)
        .flex_wrap()
        .px(space::M)
        .py(space::S)
        .rounded(radii::BOX)
        .border_1()
        .border_color(palette.border)
        .bg(palette.elevated)
        .text_size(font::BODY)
        .child(icon(glyph).size(icon_size::MEDIUM).flex_none())
        .child(div().flex_1().min_w(px(120.)).child(text))
        .children(buttons)
}

impl OnlinePage {
    /// A move waiting to be confirmed, with Confirm and Cancel.
    fn pending_notice(
        &self,
        online: &OnlineState,
        page: WeakEntity<OnlinePage>,
        palette: &Palette,
    ) -> Option<AnyElement> {
        let pending = self.pending()?;
        let moves = online.moves();
        let setup = online.setup();
        let mut shown = moves.clone();
        shown.push(pending.uci.clone());
        let san = view::sans(setup, &shown).pop().unwrap_or_default();
        let (confirm, cancel) = (page.clone(), page);
        Some(
            offer(
                "check",
                format!("Play {san}?"),
                vec![
                    Button::new("move-confirm")
                        .small()
                        .primary()
                        .label("Confirm")
                        .tooltip("Return")
                        .on_click(move |_, _, cx| {
                            confirm.update(cx, |page, cx| page.confirm_move(cx)).ok();
                        })
                        .into_any_element(),
                    Button::new("move-cancel")
                        .small()
                        .outline()
                        .label("Cancel")
                        .tooltip("Esc")
                        .on_click(move |_, _, cx| {
                            cancel.update(cx, |page, cx| page.cancel_move(cx)).ok();
                        })
                        .into_any_element(),
                ],
                palette,
            )
            .into_any_element(),
        )
    }

    /// What waits on a player above the moves: a move to confirm, the first move's deadline, a
    /// draw or takeback offered either way, a gone opponent's claim and a rematch offered.
    pub(super) fn notices(
        &self,
        online: &OnlineState,
        model: &Model,
        page: WeakEntity<OnlinePage>,
        palette: &Palette,
    ) -> Vec<AnyElement> {
        let playing = online.phase == Phase::Playing;
        let opponent = model.online_opponent.clone();
        let now = crate::state::now();
        let seconds_until = |at: Option<f64>| at.map(|at| ((at - now) / 1000.).ceil().max(0.));
        let first_move_in = seconds_until(model.first_move_by).filter(|_| playing);
        let claim_in = (playing && model.opponent_gone)
            .then(|| seconds_until(model.claim_at))
            .flatten();
        let mut notices: Vec<AnyElement> = Vec::new();
        notices.extend(self.pending_notice(online, page, palette));
        if let Some(seconds) = first_move_in {
            notices.push(
                offer(
                    "timer",
                    format!("Move within {seconds}s or the game is aborted"),
                    Vec::new(),
                    palette,
                )
                .into_any_element(),
            );
        }
        if playing {
            notices.extend(offer_notices(model, palette));
        }
        if let Some(seconds) = claim_in {
            notices.push(
                offer(
                    "wifi-off",
                    if seconds > 0. {
                        format!("{opponent} left the game. You can claim the win in {seconds}s.")
                    } else {
                        format!("{opponent} left the game")
                    },
                    if seconds > 0. {
                        Vec::new()
                    } else {
                        vec![
                            small(
                                "claim-win",
                                "Claim victory",
                                true,
                                OnlineAction::ClaimVictory,
                            ),
                            small(
                                "claim-draw",
                                "Call it a draw",
                                false,
                                OnlineAction::ClaimDraw,
                            ),
                        ]
                    },
                    palette,
                )
                .into_any_element(),
            );
        }
        if !playing {
            notices.extend(rematch_notice(online, palette));
        }
        notices
    }
}

/// A small offer button.
fn small(id: &'static str, label: &'static str, primary: bool, run: OnlineAction) -> AnyElement {
    Button::new(id)
        .small()
        .when(primary, |button| button.primary())
        .when(!primary, |button| button.outline())
        .label(label)
        .on_click(action(run))
        .into_any_element()
}

/// A draw or takeback offered, either way.
fn offer_notices(model: &Model, palette: &Palette) -> Vec<AnyElement> {
    let opponent = model.online_opponent.clone();
    let mut notices = Vec::new();
    match model.draw_offer {
        Offer::Theirs => notices.push(
            offer(
                "handshake",
                format!("{opponent} offers a draw"),
                vec![
                    small("draw-accept", "Accept", true, OnlineAction::AcceptDraw),
                    small("draw-decline", "Decline", false, OnlineAction::DeclineDraw),
                ],
                palette,
            )
            .into_any_element(),
        ),
        Offer::Mine => notices.push(
            offer(
                "handshake",
                "You offered a draw".into(),
                vec![small(
                    "draw-cancel",
                    "Cancel offer",
                    false,
                    OnlineAction::DeclineDraw,
                )],
                palette,
            )
            .into_any_element(),
        ),
        Offer::None => {}
    }
    match model.takeback_offer {
        Offer::Theirs => notices.push(
            offer(
                "undo-2",
                format!("{opponent} asks to take back a move"),
                vec![
                    small("takeback-accept", "Accept", true, OnlineAction::Takeback),
                    small(
                        "takeback-decline",
                        "Decline",
                        false,
                        OnlineAction::DeclineTakeback,
                    ),
                ],
                palette,
            )
            .into_any_element(),
        ),
        Offer::Mine => notices.push(
            offer(
                "undo-2",
                "Takeback requested".into(),
                vec![small(
                    "takeback-cancel",
                    "Cancel",
                    false,
                    OnlineAction::DeclineTakeback,
                )],
                palette,
            )
            .into_any_element(),
        ),
        Offer::None => {}
    }
    notices
}

/// A rematch the opponent offers, to accept or decline.
fn rematch_notice(online: &OnlineState, palette: &Palette) -> Option<AnyElement> {
    let rematch = online.rematch_offer()?;
    let (accept, decline) = (rematch.clone(), rematch.clone());
    Some(
        offer(
            "repeat",
            format!("{} wants a rematch", rematch.opponent.name),
            vec![
                Button::new("rematch-accept")
                    .small()
                    .primary()
                    .label("Accept")
                    .on_click(move |_, _, cx| {
                        let challenge = accept.clone();
                        crate::state::handle(cx)
                            .update(cx, |online, cx| online.accept(&challenge, cx).detach())
                    })
                    .into_any_element(),
                Button::new("rematch-decline")
                    .small()
                    .outline()
                    .label("Decline")
                    .on_click(move |_, _, cx| {
                        let challenge = decline.clone();
                        crate::state::handle(cx).update(cx, |online, cx| {
                            online.decline(&challenge, DeclineReason::Generic, cx)
                        })
                    })
                    .into_any_element(),
            ],
            palette,
        )
        .into_any_element(),
    )
}

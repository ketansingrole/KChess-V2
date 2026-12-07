//! Insights: an account's synced games (Lichess or Chess.com) broken down by colour,
//! speed, opponent, length, clock, day, time of day, ending and opening, with time use from the
//! games' clocks and the endgames the tablebases decide, filtered by speed, period and rated or
//! casual. A player whose games were downloaded (Database → Player's games) is offered beside
//! the accounts, and their report is worked out from that database (`gameDbInsights`).

// A failure is an answer, never a panic: no `unwrap` or `expect` outside tests (`check`).
#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::expect_used))]
#![cfg_attr(not(test), warn(clippy::too_many_lines))]
#![warn(unreachable_pub)]

// Only for its features (`crates/kchess-hack`); naming it tells Cargo the dependency is used.
use kchess_hack as _;

use futures::FutureExt as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::select::{Select, SelectEvent, SelectState};
use gpui_kit::component::{Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use kchess_contracts::calls;
use kchess_contracts::check::DatabaseId;
use kchess_contracts::types::{
    Blunders, DatabaseSource, EndgameRecord, EndgameReport, GameRecord, InsightsFilters,
    InsightsQuery, InsightsReport, OpeningRecord, Speed, StructureRecord, StructureReport,
    TacticsReport, TimeUseReport,
};
use kchess_domain::time_use::Phase;
use kchess_domain::variant::Variant;
use kchess_ui::icon;
use kchess_ui::theme::{self, Palette};
use kchess_ui_app::accounts;
use kchess_ui_app::core::AppCore;
use kchess_ui_app::loading::Loading;
use kchess_ui_board::game::variant_label;
use kchess_ui_board::widgets::{self, Choice, KeyboardFocus as _, Pressable as _};
use kchess_ui_data::game_db::GameDbHandle;
use kchess_ui_nav::link::{Link, follow};
use kchess_ui_nav::page::{NavGroup, Page, PageInfo, PageView};
use kchess_ui_nav::play_layout::{Measured, PAGE_BOTTOM, PAGE_TOP, side_padding};

mod draw;
mod figures;
mod page;
mod sections;

#[cfg(test)]
mod tests;

type Choices = Entity<SelectState<Vec<Choice>>>;

pub struct InsightsPage {
    /// The breakdowns' width at the last layout.
    area: Measured,
    /// The account, or the downloaded player (`PLAYER` and their database's id), reported on.
    account: String,
    /// The accounts and players the choice offers, with their labels.
    offered: Vec<(String, String)>,
    account_select: Choices,
    speed: Choices,
    period: Choices,
    rated: Choices,
    /// Standard chess, or one of the variants the account has played.
    variant: Choices,
    /// The variant keys the select lists now; refilled when a report names others, on the next
    /// frame, where there is a window.
    variant_keys: Vec<String>,
    report: Option<InsightsReport>,
    loading: Loading,
    /// A game sync ran when the accounts last changed: its end brings new games.
    syncing: bool,
    focus: FocusHandle,
    _subscriptions: Vec<Subscription>,
}

impl Focusable for InsightsPage {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl PageView for InsightsPage {
    const INFO: PageInfo = PageInfo {
        page: Page::Insights,
        label: "Insights",
        short: "Insights",
        icon: "chart-pie",
        group: Some(NavGroup::Lichess),
        keywords: "stats openings performance",
    };

    type Action = std::convert::Infallible;

    fn create(window: &mut Window, cx: &mut Context<Self>) -> Self {
        InsightsPage::new(window, cx)
    }

    fn shown(this: &Entity<Self>, again: bool, _window: &mut Window, cx: &mut App) {
        if !again {
            this.update(cx, |insights, cx| insights.shown(cx));
        }
    }
}

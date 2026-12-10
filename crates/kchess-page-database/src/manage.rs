//! The game databases on this computer at a glance: each one's source, games, size on disk and
//! last update, with its Update, Rename and Delete, and their total, so what the downloads take is never
//! a surprise.

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{Sizable as _, WindowExt as _, v_flex};
use gpui_kit::*;
use kchess_contracts::types::{DatabaseInfo, DatabaseSource};
use kchess_ui::dialog_size::DialogSize;
use kchess_ui::direction::h_flex;
use kchess_ui::icon;
use kchess_ui::name_dialog::NameDialog;
use kchess_ui::space;
use kchess_ui::text;
use kchess_ui::theme::font;
use kchess_ui::theme::font::TextRole as _;
use kchess_ui_board::widgets;
use kchess_ui_data::game_db::{GameDbHandle, total_bytes};

use crate::theme::Palette;

/// Where a database's games came from, as the page's buttons name it.
fn source_label(source: DatabaseSource) -> kchess_ui::text::Message {
    match source {
        DatabaseSource::Imported => text::database::IMPORTED,
        DatabaseSource::Own => text::PAGE_HISTORY,
        DatabaseSource::Master => text::database::BROADCAST_GAMES,
        DatabaseSource::Player => text::database::PLAYERS_GAMES_2,
        DatabaseSource::Lichess => text::database::LICHESS_GAMES_2,
        DatabaseSource::Tcec => text::database::ENGINE_GAMES,
    }
}

/// "Player's games · 1,204 games · 3.1 MB · updated Nov 24, 2026".
fn detail(info: &DatabaseInfo) -> String {
    let mut line = format!(
        "{} · {} · {}",
        source_label(info.source),
        text::games_count(text::Count::of(info.games as f64)),
        widgets::format_bytes(info.bytes as f64)
    );
    if info.updated_at > 0 {
        let date =
            kchess_ui::dates::local_format(info.updated_at as f64, kchess_ui::locale::Form::Date);
        if !date.is_empty() {
            line.push_str(&text::database::updated(&date));
        }
    }
    line
}

/// Asks, then deletes `info`'s database.
pub(crate) fn ask_delete(info: DatabaseInfo, window: &mut Window, cx: &mut App) {
    let games = text::games_count(text::Count::of(info.games as f64));
    let size = widgets::format_bytes(info.bytes as f64);
    widgets::confirm_danger(
        window,
        cx,
        text::database::delete_3(&info.name),
        text::database::its_are_removed_from_this_computer(&games, &size),
        text::database::DELETE_2,
        move |_, cx| {
            let db = cx.global::<GameDbHandle>().0.clone();
            db.update(cx, |db, cx| db.delete(info.id.clone(), cx));
        },
    );
}

/// Asks for a new name for `info`'s database, then renames it; a refused name keeps the dialog
/// open with the reason.
pub(crate) fn ask_rename(info: DatabaseInfo, window: &mut Window, cx: &mut App) {
    NameDialog::open(
        text::database::RENAME_DATABASE,
        &info.name,
        text::database::RENAME,
        window,
        cx,
        move |name, dialog, window, cx| {
            let db = cx.global::<GameDbHandle>().0.clone();
            let rename = db.update(cx, |db, cx| db.rename(info.id.clone(), name, cx));
            window
                .spawn(cx, async move |cx| {
                    let result = rename.await;
                    cx.update(|window, cx| match result {
                        Ok(()) => window.close_dialog(cx),
                        Err(cause) => dialog.update(cx, |dialog, cx| {
                            dialog.fail(kchess_ui_app::loading::failure("game-db", &cause), cx)
                        }),
                    })
                    .ok();
                })
                .detach();
        },
    );
}

/// Whether `info`'s database may be renamed: "Your games" keeps its name.
pub(crate) fn renamable(info: &DatabaseInfo) -> bool {
    info.source != DatabaseSource::Own
}

/// What a database's Update button runs.
type Run = Box<dyn Fn(&mut Window, &mut App)>;

/// What brings `info`'s database up to date, when it has one, with its button's label: the same
/// download again, or the next month or season.
fn update(info: &DatabaseInfo) -> Option<(&'static str, Run)> {
    match info.source {
        DatabaseSource::Player => {
            let earlier = info.player.clone()?;
            Some((
                text::database::UPDATE_GAMES.as_str(),
                Box::new(move |window, cx| crate::player::open(Some(earlier.clone()), window, cx)),
            ))
        }
        DatabaseSource::Lichess => {
            let rating = info.lichess_rating?;
            Some((
                text::database::ADD_A_MONTH.as_str(),
                Box::new(move |window, cx| crate::lichess::open(Some(rating), window, cx)),
            ))
        }
        DatabaseSource::Master => Some((
            text::database::UPDATE.as_str(),
            Box::new(crate::install_masters),
        )),
        DatabaseSource::Tcec => Some((
            text::database::UPDATE.as_str(),
            Box::new(crate::install_tcec),
        )),
        // Your games keep themselves up to date; an imported file has nothing to fetch.
        DatabaseSource::Own | DatabaseSource::Imported => None,
    }
}

/// Opens the list of game databases.
pub(crate) fn open(window: &mut Window, cx: &mut App) {
    let view = cx.new(ManageDatabases::new);
    widgets::open_dialog(window, cx, move |dialog_box, _, _| {
        dialog_box
            .title(text::database::GAME_DATABASES)
            .w(DialogSize::Medium)
            .child(view.clone())
    });
}

pub(crate) struct ManageDatabases {
    _subscriptions: Vec<Subscription>,
}

impl ManageDatabases {
    fn new(cx: &mut Context<Self>) -> Self {
        let db = cx.global::<GameDbHandle>().0.clone();
        // A database deleted or grown shows at once.
        ManageDatabases {
            _subscriptions: vec![cx.observe(&db, |_, _, cx| cx.notify())],
        }
    }
}

impl Render for ManageDatabases {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = *cx.global::<Palette>();
        let db = cx.global::<GameDbHandle>().0.read(cx);
        let busy = db.busy(cx);
        let databases = db.databases(cx).to_vec();
        if databases.is_empty() {
            return v_flex().child(widgets::empty_state(
                icon("database"),
                text::database::NO_GAME_DATABASES,
                text::database::A_DATABASE_KEEPS_GAMES_ON_THIS,
                &palette,
            ));
        }
        let total = total_bytes(&databases);
        let rows = databases
            .into_iter()
            .enumerate()
            .map(|(index, info)| row(index, info, busy, &palette));
        v_flex()
            .gap(space::XS)
            .child(v_flex().children(rows))
            .child(
                h_flex()
                    .id("manage-total")
                    .test_support()
                    .aria_label(text::database::total(widgets::format_bytes(total as f64)))
                    .pt(space::S)
                    .justify_between()
                    .text_size(font::BODY)
                    .child(
                        div()
                            .text_color(palette.text_muted)
                            .child(text::database::TOTAL_2),
                    )
                    .child(
                        div()
                            .font_weight(FontWeight::MEDIUM)
                            .child(widgets::format_bytes(total as f64)),
                    ),
            )
    }
}

/// One database: its name and what it holds, then its Update, Rename and Delete (not while a download
/// or import runs, as on the page).
fn row(index: usize, info: DatabaseInfo, busy: bool, palette: &Palette) -> impl IntoElement {
    let update = update(&info).filter(|_| !busy).map(|(label, run)| {
        Button::new(("manage-update", index))
            .ghost()
            .small()
            .icon(icon("refresh-cw"))
            .label(label)
            .on_click(move |_, window, cx| {
                window.close_dialog(cx);
                run(window, cx);
            })
    });
    let rename = (!busy && renamable(&info)).then(|| {
        let info = info.clone();
        Button::new(("manage-rename", index))
            .ghost()
            .small()
            .size(kchess_ui::widgets::ICON_TARGET)
            .icon(icon("pencil"))
            .accessibility_label(text::database::rename_2(&info.name))
            .tooltip(text::database::RENAME)
            .on_click(move |_, window, cx| ask_rename(info.clone(), window, cx))
    });
    let delete = (!busy).then(|| {
        let info = info.clone();
        Button::new(("manage-delete", index))
            .ghost()
            .small()
            .size(kchess_ui::widgets::ICON_TARGET)
            .icon(icon("trash-2"))
            .accessibility_label(text::database::delete_4(&info.name))
            .tooltip(text::database::DELETE_2)
            .on_click(move |_, window, cx| ask_delete(info.clone(), window, cx))
    });
    h_flex()
        .id(("manage-database", index))
        .test_support()
        .aria_label(format!("{}, {}", info.name, detail(&info)))
        .gap(space::M)
        .py(space::S)
        .border_b_1()
        .border_color(palette.border)
        .child(
            v_flex()
                .flex_1()
                .min_w_0()
                .child(div().truncate().text_label().child(info.name.clone()))
                .child(
                    div()
                        .truncate()
                        .text_size(font::SMALL)
                        .text_color(palette.text_muted)
                        .child(detail(&info)),
                ),
        )
        .children(update)
        .children(rename)
        .children(delete)
}

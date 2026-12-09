//! The game databases on this computer at a glance: each one's source, games, size on disk and
//! last update, with its Update, Rename and Delete, and their total, so what the downloads take is never
//! a surprise.

use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{Sizable as _, WindowExt as _, h_flex, v_flex};
use gpui_kit::*;
use kchess_contracts::types::{DatabaseInfo, DatabaseSource};
use kchess_ui::icon;
use kchess_ui::name_dialog::NameDialog;
use kchess_ui::space;
use kchess_ui::theme::font;
use kchess_ui_board::widgets;
use kchess_ui_data::game_db::{GameDbHandle, total_bytes};

use crate::theme::Palette;

/// Where a database's games came from, as the page's buttons name it.
fn source_label(source: DatabaseSource) -> &'static str {
    match source {
        DatabaseSource::Imported => "Imported",
        DatabaseSource::Own => "Your games",
        DatabaseSource::Master => "Broadcast games",
        DatabaseSource::Player => "Player's games",
        DatabaseSource::Lichess => "Lichess games",
        DatabaseSource::Tcec => "Engine games",
    }
}

/// "Player's games · 1,204 games · 3.1 MB · updated Nov 24, 2026".
fn detail(info: &DatabaseInfo) -> String {
    let mut line = format!(
        "{} · {} · {}",
        source_label(info.source),
        widgets::format_counted(info.games as f64, "game", "games"),
        widgets::format_bytes(info.bytes as f64)
    );
    if info.updated_at > 0 {
        let date = kchess_ui::dates::local_format(info.updated_at as f64, "%b %-d, %Y");
        if !date.is_empty() {
            line.push_str(&format!(" · updated {date}"));
        }
    }
    line
}

/// Asks, then deletes `info`'s database.
pub(crate) fn ask_delete(info: DatabaseInfo, window: &mut Window, cx: &mut App) {
    let games = widgets::format_counted(info.games as f64, "game", "games");
    let size = widgets::format_bytes(info.bytes as f64);
    widgets::confirm_danger(
        window,
        cx,
        format!("Delete {}?", info.name),
        format!("Its {games} are removed from this computer, freeing {size}."),
        "Delete",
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
        "Rename database",
        &info.name,
        "Rename",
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
                "Update games",
                Box::new(move |window, cx| crate::player::open(Some(earlier.clone()), window, cx)),
            ))
        }
        DatabaseSource::Lichess => {
            let rating = info.lichess_rating?;
            Some((
                "Add a month",
                Box::new(move |window, cx| crate::lichess::open(Some(rating), window, cx)),
            ))
        }
        DatabaseSource::Master => Some(("Update", Box::new(crate::install_masters))),
        DatabaseSource::Tcec => Some(("Update", Box::new(crate::install_tcec))),
        // Your games keep themselves up to date; an imported file has nothing to fetch.
        DatabaseSource::Own | DatabaseSource::Imported => None,
    }
}

/// Opens the list of game databases.
pub(crate) fn open(window: &mut Window, cx: &mut App) {
    let view = cx.new(ManageDatabases::new);
    widgets::open_dialog(window, cx, move |dialog_box, _, _| {
        dialog_box
            .title("Game databases")
            .w(px(560.))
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
                "No game databases",
                "A database keeps games on this computer to search and to use in the opening explorer.",
                &palette));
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
                    .aria_label(format!("Total {}", widgets::format_bytes(total as f64)))
                    .pt(space::S)
                    .justify_between()
                    .text_size(font::BODY)
                    .child(div().text_color(palette.text_muted).child("Total"))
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
            .icon(icon("pencil"))
            .accessibility_label(format!("Rename {}", info.name))
            .tooltip("Rename")
            .on_click(move |_, window, cx| ask_rename(info.clone(), window, cx))
    });
    let delete = (!busy).then(|| {
        let info = info.clone();
        Button::new(("manage-delete", index))
            .ghost()
            .small()
            .icon(icon("trash-2"))
            .accessibility_label(format!("Delete {}", info.name))
            .tooltip("Delete")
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
                .child(
                    div()
                        .truncate()
                        .text_size(font::LARGE)
                        .font_weight(FontWeight::MEDIUM)
                        .child(info.name.clone()),
                )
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

#[cfg(test)]
mod tests {
    use super::{detail, renamable, total_bytes, update};
    use kchess_contracts::types::{DatabaseInfo, DatabaseSource};

    fn info(source: DatabaseSource, games: u64, bytes: u64) -> DatabaseInfo {
        DatabaseInfo {
            id: "d".into(),
            name: "D".into(),
            source,
            games,
            bytes,
            updated_at: 0,
            index_depth: 0,
            attribution: None,
            player: None,
            lichess_rating: None,
        }
    }

    #[test]
    fn a_database_reads_as_its_source_games_and_size() {
        let line = detail(&info(DatabaseSource::Tcec, 1204, 3 * 1024 * 1024));
        assert!(line.starts_with("Engine games · 1,204 games · "), "{line}");
        assert!(!line.contains("updated"), "never updated: {line}");
    }

    #[test]
    fn the_total_is_every_database_s_size() {
        let all = [
            info(DatabaseSource::Own, 1, 100),
            info(DatabaseSource::Master, 1, 900),
        ];
        assert_eq!(total_bytes(&all), 1000);
        assert_eq!(total_bytes(&[]), 0);
    }

    #[test]
    fn your_games_keep_their_name_and_every_other_database_can_be_renamed() {
        assert!(!renamable(&info(DatabaseSource::Own, 1, 1)));
        for source in [
            DatabaseSource::Imported,
            DatabaseSource::Master,
            DatabaseSource::Player,
            DatabaseSource::Lichess,
            DatabaseSource::Tcec,
        ] {
            assert!(renamable(&info(source, 1, 1)), "{source:?}");
        }
    }

    #[test]
    fn only_a_database_that_can_fetch_more_offers_an_update() {
        assert!(update(&info(DatabaseSource::Own, 1, 1)).is_none());
        assert!(update(&info(DatabaseSource::Imported, 1, 1)).is_none());
        // A player's database made before downloads were kept has nothing to repeat.
        assert!(update(&info(DatabaseSource::Player, 1, 1)).is_none());
        assert!(update(&info(DatabaseSource::Master, 1, 1)).is_some());
    }
}

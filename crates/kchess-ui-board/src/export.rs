//! Exporting a game: the Export menu under a game's moves, for an animated GIF
//! of the game, a PNG of the position shown, a PGN file, or the PGN or position's FEN copied; and
//! saving an export, where the person picks the place, starting in Downloads.

use kchess_contracts::calls;
use kchess_contracts::check::{OptionalAccount, PgnText};
use kchess_ui::notice::PushNotice as _;
use kchess_ui::space;
use kchess_ui::theme::font;
use std::future::Future;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use futures::StreamExt as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::menu::{DropdownMenu as _, PopupMenuItem};
use gpui_kit::component::{Disableable as _, Sizable as _, h_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use kchess_ui::notice::Notice;

use crate::game_image::{self, ImageOptions};
use kchess_ui::icon;

/// Ask where to save `text` as `name`, then write it; the outcome, or `None` when cancelled.
pub fn save_text(
    name: &str,
    text: String,
    cx: &mut App,
) -> impl Future<Output = Option<Result<PathBuf, String>>> + 'static + use<> {
    save_bytes(name, text.into_bytes(), cx)
}

/// Ask where to save `data` as `name`, then write it; the outcome, or `None` when cancelled.
pub(crate) fn save_bytes(
    name: &str,
    data: Vec<u8>,
    cx: &mut App,
) -> impl Future<Output = Option<Result<PathBuf, String>>> + 'static + use<> {
    let chosen = choose_new_path(name, cx);
    let executor = cx.background_executor().clone();
    async move {
        match chosen.await? {
            Ok(path) => Some(write_file(&executor, path, data).await),
            Err(cause) => Some(Err(cause)),
        }
    }
}

pub fn write_file(
    executor: &BackgroundExecutor,
    path: PathBuf,
    data: Vec<u8>,
) -> Task<Result<PathBuf, String>> {
    write_with(executor, path, data, |path, data| {
        std::fs::write(path, data)
    })
}

fn write_with(
    executor: &BackgroundExecutor,
    path: PathBuf,
    data: Vec<u8>,
    write: impl FnOnce(&std::path::Path, Vec<u8>) -> std::io::Result<()> + Send + 'static,
) -> Task<Result<PathBuf, String>> {
    executor.spawn(async move {
        write(&path, data)
            .map(|()| path)
            .map_err(|cause| cause.to_string())
    })
}

pub fn saved_notice(title: impl Into<SharedString>, path: PathBuf) -> Notice {
    crate::widgets::action_notification(
        Notice::new().title(title),
        "show-in-folder",
        "Show in folder",
        move |_, cx| cx.reveal_path(&path),
    )
}

/// Ask where to save a file named `name`, starting in Downloads; the place, with the name's
/// extension when the one typed has none, or `None` when cancelled.
pub fn choose_new_path(
    name: &str,
    cx: &mut App,
) -> impl Future<Output = Option<Result<PathBuf, String>>> + 'static + use<> {
    let folder = dirs::download_dir()
        .or_else(dirs::home_dir)
        .unwrap_or_else(|| PathBuf::from("."));
    let chosen = cx.prompt_for_new_path(&folder, Some(name));
    let extension = std::path::Path::new(name)
        .extension()
        .map(|extension| extension.to_os_string());
    async move {
        match chosen.await {
            Ok(Ok(Some(path))) => Some(Ok(with_extension(path, extension.as_deref()))),
            Ok(Ok(None)) | Err(_) => None,
            Ok(Err(cause)) => Some(Err(cause.to_string())),
        }
    }
}

/// `path` with the export's extension when the name typed has none: Windows' save dialog filters
/// on All files and hides known extensions, so a retyped name easily loses it. An existing file
/// the dialog did not confirm replacing is left alone, and `path` kept as chosen.
fn with_extension(path: PathBuf, extension: Option<&std::ffi::OsStr>) -> PathBuf {
    match extension {
        Some(extension) if path.extension().is_none() => {
            let mut name = path.clone().into_os_string();
            name.push(".");
            name.push(extension);
            let added = PathBuf::from(name);
            if added.exists() { path } else { added }
        }
        _ => path,
    }
}

/// A file name from the players and today's date (`ExportGame`'s): safe characters only.
pub fn game_file_name(white: &str, black: &str) -> String {
    let today = crate::dates::today("%Y-%m-%d");
    file_name(&format!("{white} vs {black} {today}"))
}

/// `text` as a file name: safe characters only, at most 80.
pub fn file_name(text: &str) -> String {
    text.chars()
        .filter(|c| c.is_alphanumeric() || " _.()+-".contains(*c))
        .take(80)
        .collect()
}

use crate::game::played::PlayedGame;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Gif,
    Png,
    Pgn,
}

impl Kind {
    fn name(self) -> &'static str {
        match self {
            Kind::Gif => "gif",
            Kind::Png => "png",
            Kind::Pgn => "pgn",
        }
    }
}

/// The game as a PGN file: its own document, else one written from its moves, dated today.
fn game_pgn(game: &PlayedGame) -> Option<String> {
    if let Some(pgn) = &game.pgn {
        return Some(pgn.clone());
    }
    let result = kchess_domain::result::GameResult::from(game.result).as_str();
    let date = crate::dates::today("%Y.%m.%d");
    kchess_domain::pgn::setup_pgn(
        game.setup.variant,
        &game.setup.fen,
        &game.moves,
        &[
            ("Black", &game.black),
            ("Date", &date),
            ("Result", result),
            ("White", &game.white),
        ],
    )
    .ok()
}

/// The FEN of the position shown: a variation's end when it is off the moves, else the move
/// at `ply` (the last by default), with a Crazyhouse game's pockets.
fn shown_fen(game: &PlayedGame) -> Option<String> {
    let moves = match &game.shown {
        Some(shown) => shown.clone(),
        None => game.moves[..game.ply.unwrap_or(game.moves.len()).min(game.moves.len())].to_vec(),
    };
    let position = crate::game::view::position_at(&game.setup, &moves, moves.len())?;
    Some(shakmaty::fen::Fen::from_position(&position, shakmaty::EnPassantMode::Legal).to_string())
}

/// Copy `text` and say so, or say what could not be copied.
pub(crate) fn copy(text: Option<String>, what: &str, window: &mut Window, cx: &mut App) {
    match text {
        Some(text) => {
            cx.write_to_clipboard(ClipboardItem::new_string(text));
            window.push_notice(SharedString::from(format!("{what} copied")), cx);
        }
        None => kchess_ui_app::notifications::error(
            None,
            format!("Could not copy the {what}"),
            window,
            cx,
        ),
    }
}

/// Copy the game as its PGN file has it.
pub fn copy_pgn(game: &PlayedGame, window: &mut Window, cx: &mut App) {
    copy(game_pgn(game), "PGN", window, cx);
}

/// Copy the position shown as a FEN.
pub(crate) fn copy_fen(game: &PlayedGame, window: &mut Window, cx: &mut App) {
    copy(shown_fen(game), "FEN", window, cx);
}

/// An export under way: its progress, and how to stop it.
#[derive(Default)]
pub struct Exporter {
    busy: bool,
    uploading: bool,
    progress: String,
    cancel: Option<Arc<AtomicBool>>,
}

impl Drop for Exporter {
    fn drop(&mut self) {
        self.stop();
    }
}

impl Exporter {
    fn stop(&mut self) {
        if let Some(cancel) = &self.cancel {
            cancel.store(true, Ordering::Relaxed);
        }
    }

    /// Whether `cancel` is the token of the export running now.
    fn runs(&self, cancel: &Arc<AtomicBool>) -> bool {
        self.cancel
            .as_ref()
            .is_some_and(|current| Arc::ptr_eq(current, cancel))
    }

    fn finish(&mut self, cx: &mut Context<Self>) {
        self.busy = false;
        self.progress.clear();
        self.cancel = None;
        cx.notify();
    }

    /// Upload the game to Lichess (as the online account, if any) and copy its page's link.
    fn upload(&mut self, game: PlayedGame, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy || self.uploading {
            return;
        }
        let link = if let Some(id) = &game.lichess_id {
            Ok(format!("https://lichess.org/{id}"))
        } else {
            let account = crate::accounts::handle(cx)
                .read(cx)
                .active(cx)
                .unwrap_or_default();
            let Some(pgn) = game_pgn(&game) else {
                kchess_ui_app::notifications::error(
                    Some("Could not upload the game"),
                    "That game cannot be replayed",
                    window,
                    cx,
                );
                return;
            };
            Err(cx
                .global::<crate::core::AppCore>()
                .request(calls::ImportGame {
                    account: OptionalAccount(account),
                    pgn: PgnText(pgn),
                }))
        };
        self.uploading = true;
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let url = match link {
                Ok(url) => Ok(url),
                Err(upload) => upload.await.map(|game| game.url),
            };
            this.update_in(cx, |this, window, cx| {
                this.uploading = false;
                cx.notify();
                match url {
                    Ok(url) => {
                        cx.write_to_clipboard(ClipboardItem::new_string(url.clone()));
                        window.push_notice(
                            Notice::new().title("Copied the Lichess link").message(url),
                            cx,
                        );
                    }
                    Err(cause) => kchess_ui_app::notifications::error(
                        Some("Could not upload the game"),
                        kchess_ui_app::loading::failure("export", &cause),
                        window,
                        cx,
                    ),
                }
            })
            .ok();
        })
        .detach();
    }

    fn save(&mut self, kind: Kind, game: PlayedGame, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let cancel = Arc::new(AtomicBool::new(false));
        // This export's own token: a cancelled export may still be finishing when the next starts.
        let own = Arc::clone(&cancel);
        self.busy = true;
        self.progress.clear();
        self.cancel = Some(cancel.clone());
        cx.notify();
        let name = format!(
            "{}.{}",
            game_file_name(&game.white, &game.black),
            kind.name()
        );
        let frontend = &crate::settings::frontend(cx);
        let options = ImageOptions {
            setup: game.setup.clone(),
            moves: game.moves.clone(),
            orientation: game.orientation,
            board_theme: frontend.board_theme.clone(),
            piece_set: frontend.piece_set.clone(),
            white: game.white.clone(),
            black: game.black.clone(),
            size: 360,
        };
        let (sender, mut heard) = futures::channel::mpsc::unbounded::<(usize, usize)>();
        let work = cx.background_spawn(async move {
            match kind {
                // Drawing a GIF takes a moment for long games.
                Kind::Gif => game_image::game_gif(&options, 80, &cancel, |done, total| {
                    let _ = sender.unbounded_send((done, total));
                }),
                Kind::Png => match &game.shown {
                    Some(shown) => game_image::position_png(
                        &ImageOptions {
                            moves: shown.clone(),
                            ..options
                        },
                        shown.len(),
                    ),
                    None => {
                        game_image::position_png(&options, game.ply.unwrap_or(game.moves.len()))
                    }
                },
                Kind::Pgn => game_pgn(&game)
                    .map(String::into_bytes)
                    .ok_or_else(|| "That game cannot be replayed".to_string()),
            }
        });
        cx.spawn_in(window, async move |this, cx| {
            while let Some((done, total)) = heard.next().await {
                this.update(cx, |this, cx| {
                    if this.runs(&own) {
                        this.progress = format!("{done}/{total}");
                        cx.notify();
                    }
                })
                .ok();
            }
            let data = work.await;
            let stopped = own.load(Ordering::Relaxed) || this.upgrade().is_none();
            let outcome = match data {
                _ if stopped => None,
                Err(cause) => Some(Err(cause)),
                Ok(data) => match cx.update(|_, cx| save_bytes(&name, data, cx)) {
                    Ok(saving) => saving.await,
                    Err(_) => None,
                },
            };
            this.update_in(cx, |this, window, cx| {
                if this.runs(&own) {
                    this.finish(cx);
                }
                match outcome {
                    Some(Ok(path)) => window.push_notice(
                        saved_notice(format!("Saved the {}", kind.name().to_uppercase()), path),
                        cx,
                    ),
                    Some(Err(cause)) => kchess_ui_app::notifications::error(
                        Some("Could not export the game"),
                        cause,
                        window,
                        cx,
                    ),
                    None => {}
                }
            })
            .ok();
        })
        .detach();
    }
}

/// An export's progress and a way to cancel it, after what `row` holds.
fn cancelling(row: Div, id: &'static str, progress: String, cancel: WeakEntity<Exporter>) -> Div {
    row.child(
        div()
            .w(px(112.))
            .flex_none()
            .text_size(font::SMALL)
            .child(progress),
    )
    .child(
        Button::new((id, 1usize))
            .ghost()
            .small()
            .label("Cancel export")
            .on_click(move |_, _, cx| {
                cancel
                    .update(cx, |exporter, cx| {
                        exporter.stop();
                        exporter.finish(cx);
                    })
                    .ok();
            }),
    )
}

/// The Export menu, opening towards `anchor`, and while an export runs, its progress and a way
/// to cancel it. `copy` adds Copy PGN and Copy FEN, for a page that has no copy of its own.
pub fn export_menu(
    id: &'static str,
    exporter: &Entity<Exporter>,
    game: PlayedGame,
    anchor: Anchor,
    copy: bool,
    cx: &App,
) -> impl IntoElement {
    let state = exporter.read(cx);
    let busy = state.busy;
    let progress = if state.progress.is_empty() {
        "Preparing export…".to_string()
    } else {
        state.progress.clone()
    };
    let uploading = state.uploading;
    let disabled = busy || uploading || (game.moves.is_empty() && game.ply.is_none());
    let can_upload =
        game.lichess_id.is_some() || (crate::network::online(cx) && !game.moves.is_empty());
    let target = exporter.downgrade();
    // A game from the board goes to a broadcast round the account runs.
    let broadcaster = crate::accounts::handle(cx)
        .read(cx)
        .active(cx)
        .filter(|_| crate::network::online(cx) && !game.moves.is_empty());
    h_flex()
        .gap(space::XS)
        .when(busy, |row| cancelling(row, id, progress, target.clone()))
        .child(
            Button::new(id)
                .ghost()
                .small()
                .icon(icon("download"))
                .label("Export")
                .loading(busy || uploading)
                .disabled(disabled)
                .dropdown_menu_with_anchor(anchor, move |menu, _, _| {
                    let item = |label: &'static str, glyph, kind: Kind| {
                        let (target, game) = (target.clone(), game.clone());
                        PopupMenuItem::new(label)
                            .icon(glyph)
                            .on_click(move |_, window, cx| {
                                target
                                    .update(cx, |exporter, cx| {
                                        exporter.save(kind, game.clone(), window, cx)
                                    })
                                    .ok();
                            })
                    };
                    let (upload_target, upload_game) = (target.clone(), game.clone());
                    let (pgn_game, fen_game) = (game.clone(), game.clone());
                    let (broadcaster, push_game) = (broadcaster.clone(), game.clone());
                    menu.item(item("Animated GIF of the game", icon("film"), Kind::Gif))
                        .item(item("PNG of this position", icon("image"), Kind::Png))
                        .item(item("PGN file", icon("file-text"), Kind::Pgn))
                        .when(copy, |menu| {
                            menu.separator()
                                .item(
                                    PopupMenuItem::new("Copy PGN").icon(icon("copy")).on_click(
                                        move |_, window, cx| copy_pgn(&pgn_game, window, cx),
                                    ),
                                )
                                .item(
                                    PopupMenuItem::new("Copy FEN").icon(icon("copy")).on_click(
                                        move |_, window, cx| copy_fen(&fen_game, window, cx),
                                    ),
                                )
                        })
                        .separator()
                        .item(
                            PopupMenuItem::new("Lichess link")
                                .icon(icon("link"))
                                .disabled(!can_upload)
                                .on_click(move |_, window, cx| {
                                    upload_target
                                        .update(cx, |exporter, cx| {
                                            exporter.upload(upload_game.clone(), window, cx)
                                        })
                                        .ok();
                                }),
                        )
                        .when_some(broadcaster, |menu, account| {
                            menu.item(
                                PopupMenuItem::new("Send to a broadcast")
                                    .icon(icon("radio"))
                                    .on_click(move |_, window, cx| {
                                        crate::broadcast_push::open(
                                            account.clone(),
                                            None,
                                            game_pgn(&push_game),
                                            window,
                                            cx,
                                        )
                                    }),
                            )
                        })
                }),
        )
}

/// The largest game file read (opened or dropped): the import's own limit for a PGN.
pub(crate) const DROPPED_MAX: u64 = 2 * 1024 * 1024;

/// Ask for a game file, then hand `read` its text (`read_game_file`), or `None` when it cannot be
/// read as one. Nothing happens when the dialog is cancelled.
pub fn choose_game_file<V: 'static>(
    window: &mut Window,
    cx: &mut Context<V>,
    read: impl FnOnce(&mut V, Option<String>, &mut Window, &mut Context<V>) + 'static,
) {
    let chosen = cx.prompt_for_paths(PathPromptOptions {
        files: true,
        directories: false,
        multiple: false,
        prompt: Some("Open".into()),
    });
    cx.spawn_in(window, async move |this, cx| {
        let Ok(Ok(Some(paths))) = chosen.await else {
            return;
        };
        let Some(path) = paths.first() else {
            return;
        };
        // Read off the main thread: a file on a stalled network folder froze every window.
        let path = path.clone();
        let text = cx
            .background_spawn(async move { read_game_file(&path) })
            .await;
        this.update_in(cx, |this, window, cx| read(this, text, window, cx))
            .ok();
    })
    .detach();
}

/// A PGN or FEN file's text (`.pgn`, `.fen` or `.txt`, up to 2 MB), or `None`.
pub fn read_game_file(path: &std::path::Path) -> Option<String> {
    let readable = path
        .extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| {
            ["pgn", "fen", "txt"].contains(&extension.to_ascii_lowercase().as_str())
        });
    if !readable {
        return None;
    }
    // A FIFO named `.pgn` is refused before it is opened: opening one waits for a writer.
    if !std::fs::metadata(path).ok()?.is_file() {
        return None;
    }
    // The opened file itself must be a regular file (a symlink to `/dev/zero` or a FIFO named
    // `.pgn` reports a length of 0), and the read stops past the limit whatever it reported.
    use std::io::Read as _;
    let file = std::fs::File::open(path).ok()?;
    let meta = file.metadata().ok()?;
    if !meta.is_file() || meta.len() > DROPPED_MAX {
        return None;
    }
    let mut text = String::new();
    file.take(DROPPED_MAX + 1).read_to_string(&mut text).ok()?;
    (text.len() as u64 <= DROPPED_MAX).then_some(text)
}

#[cfg(test)]
mod tests {
    use super::{
        DROPPED_MAX, PlayedGame, game_file_name, game_pgn, read_game_file, shown_fen,
        with_extension,
    };
    use gpui_kit::AppContext as _;
    use kchess_domain::variant::{Setup, Variant};
    use shakmaty::Color;
    use std::ffi::OsStr;

    /// A name retyped without its extension in Windows' save dialog still saves as a GIF; one
    /// typed with any extension, or without one when that file already exists, is kept.
    #[test]
    fn a_name_without_an_extension_gets_the_exports() {
        let gif = Some(OsStr::new("gif"));
        let folder = tempfile::tempdir().unwrap();
        let typed = folder.path().join("My game");
        assert_eq!(
            with_extension(typed.clone(), gif),
            folder.path().join("My game.gif")
        );
        let named = folder.path().join("My game.png");
        assert_eq!(with_extension(named.clone(), gif), named);
        assert_eq!(with_extension(typed.clone(), None), typed);
        std::fs::write(folder.path().join("My game.gif"), b"").unwrap();
        assert_eq!(with_extension(typed.clone(), gif), typed);
    }

    fn game(variant: Variant, fen: &str, moves: &[&str], ply: Option<usize>) -> PlayedGame {
        let mut game = PlayedGame::new(
            Setup {
                variant,
                fen: fen.into(),
            },
            moves.iter().map(|uci| uci.to_string()).collect(),
            Color::White,
            "White",
            "Black",
        );
        game.ply = ply;
        game
    }

    /// Copy FEN copies the position shown: the last by default, an earlier move's, a variation's,
    /// and a Crazyhouse position with its pockets.
    #[test]
    fn the_fen_is_the_position_shown() {
        let standard = crate::game::STANDARD_FEN;
        let moves = ["e2e4", "e7e5"];
        assert_eq!(
            shown_fen(&game(Variant::Standard, standard, &moves, None)).as_deref(),
            Some("rnbqkbnr/pppp1ppp/8/4p3/4P3/8/PPPP1PPP/RNBQKBNR w KQkq - 0 2")
        );
        assert_eq!(
            shown_fen(&game(Variant::Standard, standard, &moves, Some(0))).as_deref(),
            Some(standard)
        );
        let mut variation = game(Variant::Standard, standard, &moves, None);
        variation.shown = Some(vec!["d2d4".into()]);
        assert_eq!(
            shown_fen(&variation).as_deref(),
            Some("rnbqkbnr/pppppppp/8/8/3P4/8/PPP1PPPP/RNBQKBNR b KQkq - 0 1")
        );
        let pocket = "rnb1kbnr/ppp1pppp/8/3q4/8/8/PPPP1PPP/RNBQKBNR[Pp] w KQkq - 0 3";
        let fen = shown_fen(&game(Variant::Crazyhouse, pocket, &["P@e3"], None)).expect("a FEN");
        assert!(fen.contains("[p]"), "{fen}");
    }

    #[test]
    fn a_pgn_names_its_players_and_result() {
        let mut played = game(
            Variant::Standard,
            crate::game::STANDARD_FEN,
            &["e2e4", "e7e5"],
            None,
        );
        (played.white, played.black) = ("You".into(), "Stockfish".into());
        let pgn = game_pgn(&played).unwrap();
        assert!(pgn.contains("[White \"You\"]"));
        assert!(pgn.contains("[Result \"*\"]"));
        assert!(pgn.contains("1. e4 e5"));
    }

    #[test]
    fn file_names_keep_safe_characters() {
        let name = game_file_name("You", "Stockfish (Club Player)/x");
        assert!(name.starts_with("You vs Stockfish (Club Player)x "));
        assert!(!name.contains('/'));
    }

    #[test]
    fn a_game_file_of_2_mb_is_the_largest_read() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("game.pgn");
        std::fs::write(&path, vec![b' '; 2 * 1024 * 1024]).unwrap();
        assert!(read_game_file(&path).is_some());
        std::fs::write(&path, vec![b' '; 2 * 1024 * 1024 + 1]).unwrap();
        assert_eq!(read_game_file(&path), None);
    }

    #[test]
    fn a_game_file_under_the_limit_reads() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("game.pgn");
        std::fs::write(&path, "1. e4 e5 *").unwrap();
        assert_eq!(read_game_file(&path).as_deref(), Some("1. e4 e5 *"));
        std::fs::write(&path, vec![b'a'; DROPPED_MAX as usize + 1]).unwrap();
        assert_eq!(read_game_file(&path), None);
    }

    /// A FIFO named `.pgn` is refused at once: opening it waited for a writer that never came.
    #[cfg(unix)]
    #[test]
    #[expect(
        clippy::disallowed_methods,
        reason = "the test's own thread waits for mkfifo, which ends at once"
    )]
    fn a_fifo_named_like_a_game_is_refused_without_waiting() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("game.pgn");
        let made = std::process::Command::new("mkfifo")
            .arg(&path)
            .status()
            .expect("mkfifo runs");
        assert!(made.success());
        let (answer, answered) = std::sync::mpsc::channel();
        std::thread::spawn(move || answer.send(read_game_file(&path)).ok());
        let read = answered
            .recv_timeout(std::time::Duration::from_secs(5))
            .expect("the read answers without waiting for a writer");
        assert_eq!(read, None);
    }

    /// A `.pgn` symlink to `/dev/zero` reported a length of 0 and was read until memory ran out.
    #[cfg(unix)]
    #[test]
    fn a_device_behind_a_game_name_is_refused() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("game.pgn");
        std::os::unix::fs::symlink("/dev/zero", &path).unwrap();
        assert_eq!(read_game_file(&path), None);
    }

    #[gpui_kit::test]
    fn an_export_is_written_off_the_main_thread(cx: &mut gpui_kit::TestAppContext) {
        let folder = tempfile::tempdir().unwrap();
        let executor = cx.executor();
        let watched = executor.clone();
        let on_main = std::sync::Arc::new(std::sync::Mutex::new(None));
        let seen = on_main.clone();
        let written = super::write_with(
            &executor,
            folder.path().join("game.pgn"),
            b"1. e4 *".to_vec(),
            move |path, data| {
                *seen.lock().unwrap() = Some(watched.is_main_thread());
                std::fs::write(path, data)
            },
        );
        cx.run_until_parked();
        assert_eq!(*on_main.lock().unwrap(), Some(false));
        let path = cx.foreground_executor().block_test(written).unwrap();
        assert_eq!(std::fs::read_to_string(path).unwrap(), "1. e4 *");
    }

    #[gpui_kit::test]
    fn a_saved_export_reaches_its_file(cx: &mut gpui_kit::TestAppContext) {
        let folder = tempfile::tempdir().unwrap();
        let chosen = folder.path().join("game.pgn");
        let saving = cx.update(|cx| super::save_text("game.pgn", "1. d4 *".into(), cx));
        let saved = cx.foreground_executor().spawn(saving);
        cx.run_until_parked();
        let place = chosen.clone();
        cx.simulate_new_path_selection(move |_| Some(place));
        cx.run_until_parked();
        let saved = cx.foreground_executor().block_test(saved);
        assert_eq!(saved, Some(Ok(chosen.clone())));
        assert_eq!(std::fs::read_to_string(chosen).unwrap(), "1. d4 *");
    }

    /// An upload Lichess refuses ends with the failure shown and logged, and the exporter free
    /// to upload again.
    #[gpui_kit::test]
    fn a_refused_upload_is_logged_and_ends(cx: &mut gpui_kit::TestAppContext) {
        let server = kchess_testkit::Server::start(|_, out| {
            kchess_testkit::respond(out, 500, "text/plain", b"")
        })
        .expect("a stand-in Lichess");
        let mut app = crate::testing::Started::with_lichess(cx, Some(server.base().to_string()));
        let played = game(
            Variant::Standard,
            crate::game::STANDARD_FEN,
            &["e2e4", "e7e5"],
            None,
        );
        let before = kchess_ui_app::tests::logged_in("export");
        let exporter = app.with_window(|window, cx| {
            let exporter = cx.new(|_| super::Exporter::default());
            exporter.update(cx, |exporter, cx| exporter.upload(played, window, cx));
            assert!(exporter.read(cx).uploading);
            exporter
        });
        app.wait_for("the failure logged", |_, _| {
            kchess_ui_app::tests::logged_in("export") > before
        });
        app.wait_for("the upload to end", |_, cx| !exporter.read(cx).uploading);
    }
}

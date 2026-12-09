use gpui_kit::KeyBinding;
use gpui_kit::component::input::{Redo, Undo};
use gpui_kit::test::{TestQueryExt as _, TestWindowExt as _};
use kchess_domain::variant::{Setup, Variant};
use kchess_ui_board::testing::{Opened, PageWindow, RecordingBoard, Started};
use kchess_ui_nav::link::Link;
use kchess_ui_nav::page::PageView as _;
use shakmaty::{Color, Square};

use super::{Action, EditorPage};

const START_FEN: &str = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";
const EMPTY_FEN: &str = "8/8/8/8/8/8/8/8 w - - 0 1";

struct Editor {
    driver: PageWindow<EditorPage>,
    board: RecordingBoard,
}

impl std::ops::Deref for Editor {
    type Target = PageWindow<EditorPage>;

    fn deref(&self) -> &Self::Target {
        &self.driver
    }
}

impl std::ops::DerefMut for Editor {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.driver
    }
}

fn open(cx: &mut gpui_kit::TestAppContext) -> Editor {
    let (mut app, script) = Started::scripted(cx);
    let board = app.with_window(|_, cx| {
        let board = RecordingBoard::install(cx);
        let bind = |keys: &str, action: Box<dyn gpui_kit::Action>, cx: &gpui_kit::App| {
            KeyBinding::load(keys, action, None, false, None, cx).expect("a binding")
        };
        let bindings = [
            bind("secondary-z", Box::new(Undo), cx),
            bind("shift-secondary-z", Box::new(Redo), cx),
        ];
        cx.bind_keys(bindings);
        board
    });
    let size = gpui_kit::size(gpui_kit::px(1400.), gpui_kit::px(1100.));
    let driver = PageWindow::open(app, script, size, EditorPage::new);
    let mut editor = Editor { driver, board };
    editor.wait_for_fen(START_FEN);
    editor
}

impl Editor {
    fn status(&mut self) -> Option<String> {
        self.label("status-banner")
    }

    fn wait_for_fen(&mut self, expected: &str) {
        let shown = self.drawn(|window, _| {
            window
                .try_find_by_label("FEN")
                .and_then(|fen| fen.value().map(str::to_string))
        });
        assert_eq!(shown.as_deref(), Some(expected));
        assert_eq!(self.read(|page| page.fen()), expected);
    }

    fn type_fen(&mut self, fen: &str) {
        self.click_label("FEN");
        self.press("secondary-a");
        self.type_text(fen);
        self.press("enter");
    }

    fn set_board(&mut self, name: &str) {
        self.click_label("Set the board");
        self.type_text(name);
        self.press("enter");
    }

    fn act(&mut self, action: Action) {
        self.on_page(|page, window, cx| page.act(action, window, cx));
    }
}

const ALL_ACTIONS: [Action; 7] = [
    Action::StartPosition,
    Action::ClearBoard,
    Action::Flip,
    Action::CopyFen,
    Action::Analyse,
    Action::PlayStockfish,
    Action::PlayFriend,
];


use super::{Board, GAME, open};

#[gpui_kit::test]
fn the_copies_reach_the_clipboard(cx: &mut gpui_kit::TestAppContext) {
    let mut board: Board = open(cx);
    board.load(GAME);
    board.click("analysis-forward");
    let clipboard = |board: &mut Board| {
        board.read_with(|_, cx| {
            cx.read_from_clipboard()
                .and_then(|item| item.text())
                .unwrap_or_default()
        })
    };
    board.more("Copy FEN");
    assert_eq!(clipboard(&mut board), super::AFTER_E4);
    board.more("Copy PGN");
    assert!(clipboard(&mut board).contains("Develops"));
    board.click("analysis-end");
    board.more("Copy line");
    let line = clipboard(&mut board);
    assert!(line.contains("Nc6") && !line.contains("c5"), "{line}");
}

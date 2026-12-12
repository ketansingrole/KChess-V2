//! TV: the channels, the game on each, and the watched game's board, moves and buttons.

use super::{from, open_with};
use serde_json::json;

#[gpui_kit::test]
fn tv_keeps_other_boards_folded_until_requested(cx: &mut gpui_kit::TestAppContext) {
    let mut watch = open_with(cx, &[], |_| {});
    watch.show();
    watch.on_page(|page, _, cx| {
        let game = json!({
            "gameId": "game0001", "white": {"name": "White"}, "black": {"name": "Black"},
            "orientation": "white", "fen": kchess_domain::rules::INITIAL_FEN
        });
        let mut frame = game.clone();
        frame["session"] = json!(1);
        frame["source"] = json!("tv");
        frame["variant"] = json!("standard");
        frame["finished"] = json!(false);
        frame["previous"] = json!([game]);
        page.games.more = from(json!([{
            "id": "game0002", "white": {"name": "Alice"}, "black": {"name": "Bob"},
            "variant": "standard", "finished": false, "fen": kchess_domain::rules::INITIAL_FEN
        }]));
        page.live.set_frame(from(frame), cx);
        cx.notify();
    });
    watch.drawn(|window, _| {
        use gpui_kit::test::TestWindowExt as _;
        let bottom = window.find(("watch-player", 1usize)).bounds().bottom();
        assert!(bottom <= window.viewport_size().height);
    });
    let live = ("watch-more-board", 0usize);
    let past = ("watch-past-board", 0usize);
    assert!(!watch.shows(live));
    assert!(!watch.shows(past));
    watch.click("watch-more-toggle");
    assert!(watch.shows(live));
    assert!(watch.shows(past));
    watch.click("watch-more-toggle");
    assert!(!watch.shows(live));
    assert!(!watch.shows(past));
}

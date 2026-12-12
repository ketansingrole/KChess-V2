use gpui_kit::base::TestSupportExt as _;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::*;
use kchess_ui::text;

use super::ChessBoard;

struct Resize;

struct NoDragPreview;

impl Render for NoDragPreview {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        Empty
    }
}

const HANDLE_SIDE: Pixels = px(18.);

pub fn resizable(board: &Entity<ChessBoard>) -> AnyElement {
    let measured = board.downgrade();
    let corner_bracket = div()
        .absolute()
        .right(px(4.))
        .bottom(px(4.))
        .size(px(8.))
        .border_r_2()
        .border_b_2()
        .rounded_br(crate::theme::radii::SMALL)
        .border_color(kchess_ui::theme::chess::resize_grip());
    let handle = div()
        .id("board-resize")
        .test_support()
        .aria_label(text::board::BOARD_SIZE)
        .absolute()
        .right_0()
        .bottom_0()
        .size(HANDLE_SIDE)
        .occlude()
        .cursor(CursorStyle::ResizeUpLeftDownRight)
        .opacity(kchess_ui::theme::chess::fade::RESIZE_GRIP)
        .hover(|handle| handle.opacity(1.))
        .tooltip(|window, cx| {
            Tooltip::new(text::board::DRAG_TO_RESIZE_THE_BOARD_DOUBLE.text()).build(window, cx)
        })
        .child(corner_bracket)
        .on_mouse_down(MouseButton::Left, move |event, window, cx| {
            let side = measured
                .upgrade()
                .map_or(px(0.), |board| board.read(cx).bounds.get().size.width);
            kchess_ui_app::board_size::start_drag(event.position, side, window, cx);
        })
        .on_drag(Resize, |_, _, _, cx| cx.new(|_| NoDragPreview))
        .on_drag_move::<Resize>(|event, window, cx| {
            if kchess_ui_app::board_size::drag_to(event.event.position, window, cx) {
                window.refresh();
            }
        })
        .on_mouse_up(MouseButton::Left, |_, window, cx| {
            kchess_ui_app::board_size::finish(window, cx)
        })
        .on_mouse_up_out(MouseButton::Left, |_, window, cx| {
            kchess_ui_app::board_size::finish(window, cx)
        })
        .on_click(|event, window, cx| {
            if event.click_count() == 2 {
                kchess_ui_app::board_size::fit_again(window, cx);
            }
        });
    div()
        .relative()
        .w_full()
        .child(super::cached(board))
        .child(handle)
        .into_any_element()
}

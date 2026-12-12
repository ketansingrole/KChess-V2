use super::{Argument, Message, arguments, format};

labels! {
    PAUSED_DURING_YOUR_GAME = "books-paused-during-your-game";
    ENGINE_UNAVAILABLE = "books-engine-unavailable";
    OFF = "books-off";
    SET_UP_A_DIAGRAM = "books-set-up-a-diagram";
    STARTING = "books-starting";
    ENGINE_ANALYSIS = "books-engine-analysis";
    YOUR_BOOKS = "books-your-books";
    WHITE_TO_MOVE = "books-white-to-move";
    BLACK_TO_MOVE = "books-black-to-move";
    SWITCH_THE_SIDE_TO_MOVE = "books-switch-the-side-to-move";
    EDIT_POSITION = "books-edit-position";
    ANALYSE = "books-analyse";
    TAKE_BACK = "books-take-back";
    BACK_TO_THE_DIAGRAM = "books-back-to-the-diagram";
    NOTHING_TO_ANALYSE = "books-nothing-to-analyse";
    CHECK_THE_RINGED_SQUARES = "books-check-the-ringed-squares";
    CLICK_A_DIAGRAM_TO_SET_IT = "books-click-a-diagram-to-set-it";
    OPEN_BOOK = "books-open-book";
    OPENING = "books-opening";
    OPEN_A_CHESS_BOOK = "books-open-a-chess-book";
    OPEN_A_PDF_BOOK_ITS_DIAGRAMS = "books-open-a-pdf-book-its-diagrams";
    FILE_NOT_FOUND = "books-file-not-found";
    COULD_NOT_BE_READ = "books-could-not-be-read";
    LOCATE = "books-locate";
    REMOVE_FROM_LIST = "books-remove-from-list";
    THAT_DIAGRAM_COULD_NOT_BE_READ = "books-that-diagram-could-not-be-read";
    THAT_POSITION_IS_NOT_ONE_CHESS = "books-that-position-is-not-one-chess";
    THE_SIDE_TO_MOVE_CANNOT_BE = "books-the-side-to-move-cannot-be";
    CHECKMATE = "books-checkmate";
    STALEMATE = "books-stalemate";
    DRAW = "books-draw";
    PREVIOUS = "books-previous";
    PREVIOUS_DIAGRAM = "books-previous-diagram";
    NEXT = "books-next";
    NEXT_DIAGRAM = "books-next-diagram";
}

messages! {
    fn depth(depth: impl Argument) = "books-depth";
    fn page_could_not_be_drawn(page: impl Argument) = "books-page-could-not-be-drawn";
    fn page_of(page: impl Argument, value: impl Argument) = "books-page-of";
    fn diagram_on_page(index: impl Argument, page: impl Argument) = "books-diagram-on-page";
    fn page_of_2(page: impl Argument, pages: impl Argument) = "books-page-of-2";
    fn page(page: impl Argument) = "books-page";
    fn locate_2(name: impl Argument) = "books-locate-2";
    fn continue_text(name: impl Argument) = "books-continue";
    fn actions_for(name: impl Argument) = "books-actions-for";
    fn opened(now: impl Argument) = "books-opened";
}

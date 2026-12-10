use super::{Argument, Message, arguments, format};

labels! {
    MOVE_PIECES = "editor-move-pieces";
    REMOVE_PIECES = "editor-remove-pieces";
    SAY_WHITE_KNIGHT_F_THREE_REMOVE = "editor-say-white-knight-f-three-remove";
    SIDE_TO_MOVE = "editor-side-to-move";
    NEEDS_THE_KING_ON_ITS_BACK = "editor-needs-the-king-on-its-back";
    CASTLING = "editor-castling";
    COPY_FEN = "editor-copy-fen";
    ANALYSE_THIS_POSITION = "editor-analyse-this-position";
    PLAY_STOCKFISH = "editor-play-stockfish";
    PLAY_A_FRIEND_HERE = "editor-play-a-friend-here";
    SET_THE_BOARD = "editor-set-the-board";
    SEARCH_POSITIONS = "editor-search-positions";
    NOT_A_LEGAL_POSITION_YET = "editor-not-a-legal-position-yet";
    CHECK_THE_MARKED_SQUARES = "editor-check-the-marked-squares";
    PICTURE_WAS_FROM_BLACKS_SIDE = "editor-picture-was-from-blacks-side";
    PICTURE_WAS_FROM_WHITES_SIDE = "editor-picture-was-from-whites-side";
    VARIANT = "editor-variant";
    CHOOSE_A_VARIANT = "editor-choose-a-variant";
    EN_PASSANT = "editor-en-passant";
    WHITE_O_O = "editor-white-o-o";
    WHITE_O_O_O = "editor-white-o-o-o";
    BLACK_O_O = "editor-black-o-o";
    BLACK_O_O_O = "editor-black-o-o-o";
    STARTING_POSITION = "editor-starting-position";
    EMPTY_BOARD = "editor-empty-board";
    THAT_IS_NOT_A_VALID_FEN = "editor-that-is-not-a-valid-fen";
    NONE = "editor-none";
    FEN_COPIED = "editor-fen-copied";
    CLEAR_BOARD = "editor-clear-board";
    BOARD_CLEARED = "editor-board-cleared";
    BOARD_FLIPPED = "editor-board-flipped";
    DIDNT_CATCH_THAT_TRY_WHITE_KNIGHT = "editor-didnt-catch-that-try-white-knight";
}

messages! {
    fn not_a_legal_position(label: impl Argument) = "editor-not-a-legal-position";
    fn on(color: impl Argument, role: impl Argument, to_uppercase: impl Argument) = "editor-on";
    fn cleared(to_uppercase: impl Argument) = "editor-cleared";
    fn to_move(color: impl Argument) = "editor-to-move";
    fn cant_analyse_yet(problem: impl Argument) = "editor-cant-analyse-yet";
    fn heard_try_white_knight_f_three(text: impl Argument) = "editor-heard-try-white-knight-f-three";
}

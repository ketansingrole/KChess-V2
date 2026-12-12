use super::{Argument, Message, arguments, format};

labels! {
    THAT_FILE_IS_TOO_LARGE_TO = "reader-that-file-is-too-large-to";
}

messages! {
    fn that_file_could_not_be_read(error: impl Argument) = "reader-that-file-could-not-be-read";
}

use std::fmt;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    IllegalSetup,
    IllegalReviewStart,
    InvalidLessonPosition,
    InvalidDrillPosition,
    ClockOutOfRange,
    RepertoireNameLength,
    RepertoireLineNotUci,
    TooManyRepertoires,
    VariantNotPractised,
    PracticeLineUnplayable,
    SessionNotSavable,
    NoSuchBoardRow,
    UnknownPieceRole,
}

impl Refusal {
    pub fn message(self) -> &'static str {
        match self {
            Refusal::IllegalSetup => "the setup is not a legal position",
            Refusal::IllegalReviewStart => "the review's start is not a legal position",
            Refusal::InvalidLessonPosition => "Invalid lesson position.",
            Refusal::InvalidDrillPosition => "Invalid drill position.",
            Refusal::ClockOutOfRange => {
                "A clock is 0 to 180 minutes with an increment of 0 to 180 seconds."
            }
            Refusal::RepertoireNameLength => "A repertoire's name must be 1 to 200 characters.",
            Refusal::RepertoireLineNotUci => "A repertoire line must be its UCI moves.",
            Refusal::TooManyRepertoires => "Too many repertoires are scheduled.",
            Refusal::VariantNotPractised => "Only chess and Chess960 are practised",
            Refusal::PracticeLineUnplayable => "A move in this line can't be played",
            Refusal::SessionNotSavable => "This session cannot be saved.",
            Refusal::NoSuchBoardRow => "the board has no such row",
            Refusal::UnknownPieceRole => "unknown piece role",
        }
    }
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.message())
    }
}

impl std::error::Error for Refusal {}

impl From<Refusal> for String {
    fn from(refusal: Refusal) -> String {
        refusal.message().to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::Refusal;

    #[test]
    fn a_refusal_reads_as_its_message() {
        assert_eq!(
            Refusal::SessionNotSavable.to_string(),
            "This session cannot be saved."
        );
        assert_eq!(
            String::from(Refusal::IllegalSetup),
            Refusal::IllegalSetup.message()
        );
    }
}

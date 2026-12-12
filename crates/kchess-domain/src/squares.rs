use crate::js;

pub(crate) const FILES: [char; 8] = ['a', 'b', 'c', 'd', 'e', 'f', 'g', 'h'];

pub fn all_squares() -> Vec<String> {
    FILES
        .iter()
        .flat_map(|file| (1..=8).map(move |rank| format!("{file}{rank}")))
        .collect()
}

pub(crate) fn unit_number(unit: Option<&u16>) -> f64 {
    match unit {
        None => f64::NAN,
        Some(unit) => js::string_to_number(&String::from_utf16_lossy(&[*unit])),
    }
}

pub(crate) fn file_offset(square: &str) -> Option<i64> {
    square
        .encode_utf16()
        .next()
        .map(|unit| i64::from(unit) - 97)
}

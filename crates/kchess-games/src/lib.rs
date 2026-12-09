#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::expect_used))]
#![warn(unreachable_pub)]
#![cfg_attr(not(test), warn(clippy::too_many_lines))]
#![cfg_attr(
    test,
    allow(
        clippy::disallowed_types,
        reason = "tests write their fixtures as JSON"
    )
)]

use kchess_hack as _;

pub mod broadcast;
pub mod history;
pub mod puzzle;

use shakmaty::Color;

pub fn random_unit() -> Result<f64, String> {
    let mut bytes = [0u8; 8];
    getrandom::fill(&mut bytes).map_err(|error| format!("No random numbers: {error}"))?;
    Ok((u64::from_le_bytes(bytes) >> 11) as f64 / (1u64 << 53) as f64)
}

pub fn random_chess960() -> Result<i64, String> {
    Ok(((random_unit()? * 960.) as i64).min(959))
}

pub fn draw_color(choice: &str) -> Result<Color, String> {
    Ok(match choice {
        "random" if random_unit()? < 0.5 => Color::White,
        "random" | "black" => Color::Black,
        _ => Color::White,
    })
}

pub use kchess_host::now_ms;

#[cfg(test)]
mod tests {
    use super::*;

}

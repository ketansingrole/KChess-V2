//! Random ids and their text.

use kchess_contracts::error::{CoreError, Result};

/// A version 4 UUID over `bytes` (16 random bytes).
fn uuid_of(bytes: [u8; 16]) -> String {
    uuid::Builder::from_random_bytes(bytes)
        .into_uuid()
        .hyphenated()
        .to_string()
}

/// A new random version 4 UUID.
pub fn random_uuid() -> Result<String> {
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes)
        .map_err(|cause| CoreError::caused_by("Could not create an id.", cause))?;
    Ok(uuid_of(bytes))
}

#[cfg(test)]
mod tests {
    use super::*;

}

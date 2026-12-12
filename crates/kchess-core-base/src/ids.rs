use kchess_contracts::error::{CoreError, Result};

fn uuid_of(bytes: [u8; 16]) -> String {
    uuid::Builder::from_random_bytes(bytes)
        .into_uuid()
        .hyphenated()
        .to_string()
}

pub fn random_uuid() -> Result<String> {
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes).map_err(|cause| {
        CoreError::caused_by(kchess_contracts::said::COULD_NOT_CREATE_AN_ID, cause)
    })?;
    Ok(uuid_of(bytes))
}

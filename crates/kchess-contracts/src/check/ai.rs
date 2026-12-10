//! The arguments of the ChatGPT methods: the model and effort, and what to explain.

use serde::{Deserialize, Serialize};

use super::*;
use crate::types::{AI_EFFORTS, AiEffort, AiRequest};

const MODEL: crate::said::Said = crate::said::CHECK_INVALID_MODEL;
const UNEXPLAINABLE: crate::said::Said = crate::said::CHECK_THAT_POSITION_CANNOT_BE_EXPLAINED;

/// A model's slug: 1 to 100 bytes.
#[derive(
    Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Hash, Default, schemars::JsonSchema,
)]
#[serde(transparent)]
pub struct AiModelName(pub String);

impl Validate for AiModelName {
    fn validate(value: Value) -> Result<Self, Refusal> {
        let model: String = decode(value, |_| Some(MODEL))?;
        ensure(
            !model.is_empty() && model.len() <= 100,
            Some(MODEL),
            "",
            String::new,
        )?;
        Ok(AiModelName(model))
    }
}

impl Validate for AiEffort {
    fn validate(value: Value) -> Result<Self, Refusal> {
        picked(value, AI_EFFORTS, Some(crate::said::CHECK_INVALID_EFFORT))
    }
}

/// A position of at most 100 bytes, lines of at most 64 moves and a played move of at most 5.
impl Validate for AiRequest {
    fn validate(value: Value) -> Result<Self, Refusal> {
        let request: AiRequest = decode(value, |_| Some(UNEXPLAINABLE))?;
        let lines = [&request.moves, &request.best, &request.refutation];
        let usable = request.fen.len() <= 100
            && lines.iter().all(|line| line.len() <= 64)
            && request
                .played
                .as_ref()
                .is_none_or(|played| played.len() <= 5);
        ensure(usable, Some(UNEXPLAINABLE), "", String::new)?;
        Ok(request)
    }
}

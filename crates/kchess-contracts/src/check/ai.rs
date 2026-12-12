use serde::Serialize;

use super::*;
use crate::types::{AiRequest, AiRequestFields};

const MODEL: crate::said::Said = crate::said::CHECK_INVALID_MODEL;
const UNEXPLAINABLE: crate::said::Said = crate::said::CHECK_THAT_POSITION_CANNOT_BE_EXPLAINED;

#[derive(Serialize, Debug, Clone, PartialEq, Eq, Hash, schemars::JsonSchema)]
#[serde(transparent)]
pub struct AiModelName(String);

impl TryFrom<Value> for AiModelName {
    type Error = Refusal;

    fn try_from(value: Value) -> Result<Self, Refusal> {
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

impl TryFrom<Value> for AiRequest {
    type Error = Refusal;

    fn try_from(value: Value) -> Result<Self, Refusal> {
        let request: AiRequestFields = decode(value, |_| Some(UNEXPLAINABLE))?;
        let lines = [&request.moves, &request.best, &request.refutation];
        let usable = request.fen.len() <= 100
            && lines.iter().all(|line| line.len() <= 64)
            && request
                .played
                .as_ref()
                .is_none_or(|played| played.len() <= 5);
        ensure(usable, Some(UNEXPLAINABLE), "", String::new)?;
        Ok(AiRequest(request))
    }
}

parsed!(AiModelName, AiRequest);

text!(AiModelName);

value!(AiRequest: AiRequestFields);

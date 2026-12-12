use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::Value;

pub const REPLY_METHOD: &str = "host.reply";

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum Capability {
    Browser,
    Focus,
    Secrets,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HostRequest {
    OpenExternal(String),
    Focus,
    SecretsAvailable,
    SecretsEncrypt(String),
    SecretsDecrypt(String),
}

impl HostRequest {
    pub fn kind(&self) -> &'static str {
        match self {
            HostRequest::OpenExternal(_) => "openExternal",
            HostRequest::Focus => "focus",
            HostRequest::SecretsAvailable => "secrets.available",
            HostRequest::SecretsEncrypt(_) => "secrets.encrypt",
            HostRequest::SecretsDecrypt(_) => "secrets.decrypt",
        }
    }

    pub fn needs(&self) -> Capability {
        match self {
            HostRequest::OpenExternal(_) => Capability::Browser,
            HostRequest::Focus => Capability::Focus,
            HostRequest::SecretsAvailable
            | HostRequest::SecretsEncrypt(_)
            | HostRequest::SecretsDecrypt(_) => Capability::Secrets,
        }
    }

    fn payload(&self) -> Value {
        match self {
            HostRequest::OpenExternal(text)
            | HostRequest::SecretsEncrypt(text)
            | HostRequest::SecretsDecrypt(text) => Value::String(text.clone()),
            HostRequest::Focus | HostRequest::SecretsAvailable => Value::Null,
        }
    }

    fn from_parts(kind: &str, payload: Value) -> Option<HostRequest> {
        let text = || payload.as_str().map(str::to_string);
        Some(match kind {
            "openExternal" => HostRequest::OpenExternal(text()?),
            "focus" => HostRequest::Focus,
            "secrets.available" => HostRequest::SecretsAvailable,
            "secrets.encrypt" => HostRequest::SecretsEncrypt(text()?),
            "secrets.decrypt" => HostRequest::SecretsDecrypt(text()?),
            _ => return None,
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HostAsk {
    pub id: u64,
    pub request: HostRequest,
}

#[derive(Deserialize, schemars::JsonSchema)]
struct WireAsk {
    id: u64,
    kind: String,
    #[serde(default)]
    payload: Value,
}

impl schemars::JsonSchema for HostAsk {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        "HostAsk".into()
    }

    fn json_schema(generator: &mut schemars::SchemaGenerator) -> schemars::Schema {
        <WireAsk as schemars::JsonSchema>::json_schema(generator)
    }
}

impl Serialize for HostAsk {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.to_value().serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for HostAsk {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<HostAsk, D::Error> {
        let wire = WireAsk::deserialize(deserializer)?;
        let request = HostRequest::from_parts(&wire.kind, wire.payload).ok_or_else(|| {
            serde::de::Error::custom(format!("no host request {} of that shape", wire.kind))
        })?;
        Ok(HostAsk {
            id: wire.id,
            request,
        })
    }
}

impl HostAsk {
    pub(crate) fn to_value(&self) -> Value {
        serde_json::json!({
            "id": self.id,
            "kind": self.request.kind(),
            "payload": self.request.payload(),
        })
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub enum HostReply {
    Value(Value),
    Error(String),
}

impl HostReply {
    pub fn done() -> HostReply {
        HostReply::Value(Value::Null)
    }

    pub fn into_result(self) -> Result<Value, String> {
        match self {
            HostReply::Value(value) => Ok(value),
            HostReply::Error(message) => Err(message),
        }
    }
}

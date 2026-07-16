use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Named-pipe request envelope. The method router owns typed parameter decoding.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct RequestEnvelope {
    pub id: String,
    pub adh_version: String,
    pub runtime_id: String,
    pub method: String,
    #[serde(default = "empty_object")]
    pub params: Value,
}

fn empty_object() -> Value {
    Value::Object(serde_json::Map::new())
}

use serde::{Deserialize, Serialize}; // TODO Why do we use this?
use std::collections::HashMap;

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct JobId(pub String);

impl JobId {
    pub fn new(id: impl Into<String>) -> Self {
        Self(id.into())
    }
}

impl std::fmt::Display for JobId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum PrinterState {
    Idle,
    Processing,
    Stopped,
    Unknown,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PrinterInfo {
    pub name: String,
    pub is_default: bool,
    pub state: PrinterState,
    pub state_message: String,
    pub is_accepting_jobs: bool,
    pub make_and_model: String,
    pub device_uri: String,
    pub uuid: Option<String>,
    pub is_discovered: bool,
    pub is_temporary: bool,
    pub is_local: bool,
    pub options: HashMap<String, String>,
}

impl PrinterInfo {
    pub fn id(&self) -> String {
        self.uuid.clone().unwrap_or_else(|| self.name.clone())
    }

    pub fn matches(&self, other: &PrinterInfo) -> bool {
        match (&self.uuid, &other.uuid) {
            (Some(a), Some(b)) => a == b,
            _ => self.name == other.name,
        }
    }
}

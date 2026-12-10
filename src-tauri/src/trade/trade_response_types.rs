//! Serde mirrors of the GGG trade2 leagues JSON (lenient) + the outward `League` type.
use serde::{Deserialize, Serialize};

#[derive(Debug, Deserialize)]
pub struct LeaguesWire {
    #[serde(default)]
    pub result: Vec<LeagueWire>,
}

#[derive(Debug, Deserialize)]
pub struct LeagueWire {
    pub id: String,
    pub realm: Option<String>,
    pub text: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct League {
    pub id: String,
    pub text: String,
}

impl From<LeagueWire> for League {
    fn from(l: LeagueWire) -> Self {
        let text = l.text.unwrap_or_else(|| l.id.clone());
        League { id: l.id, text }
    }
}

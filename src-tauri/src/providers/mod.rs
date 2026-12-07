//! A provider turns one configured account into a `State` the UI can draw.
//! Adding an AI = adding a module here and one `match` arm below.

pub mod claude;
pub mod quota_file;

use crate::config::Account;
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Clone, Default)]
pub struct Bucket {
    pub label: String,
    /// Percentage already used (0-100); `None` when unknown.
    pub pct: Option<f64>,
    /// Unix seconds when the limit resets.
    pub resets_at: Option<i64>,
}

#[derive(Serialize, Clone, Default)]
pub struct Tokens {
    pub h5: u64,
    pub day: u64,
    pub d7: u64,
}

#[derive(Serialize, Clone, Default)]
pub struct State {
    pub id: String,
    pub kind: String,
    pub name: String,
    pub color: String,
    pub sub: String,
    pub buckets: Vec<Bucket>,
    pub tokens: Option<Tokens>,
    /// Problem or hint to show on the card (empty = all good).
    pub status: String,
    /// The status is a harmless note (grey), not a problem (orange).
    pub info: bool,
    /// Age of the data in minutes, for sources that are only refreshed by another tool.
    pub stale_min: Option<i64>,
}

impl State {
    pub fn new(a: &Account) -> State {
        State {
            id: a.id.clone(),
            kind: a.kind.clone(),
            name: a.name.clone(),
            color: a.color.clone(),
            ..Default::default()
        }
    }
}

pub fn fetch(acc: &Account, live_limits: bool) -> State {
    match acc.kind.as_str() {
        "claude" => claude::fetch(acc, live_limits),
        "quota-file" => quota_file::fetch(acc),
        other => {
            let mut s = State::new(acc);
            s.status = format!("Type de compte inconnu : {other}");
            s
        }
    }
}

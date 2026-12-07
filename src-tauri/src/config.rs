//! User settings, stored as JSON in the OS config folder (never contains secrets).

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// One tracked account. `kind` selects the provider ("claude" or "quota-file").
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Account {
    pub id: String,
    pub kind: String,
    pub name: String,
    pub color: String,
    /// claude: the Claude Code config folder. quota-file: the JSON file to read.
    pub path: String,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Config {
    /// Experimental: read each Claude Code login and ask Anthropic for the 5 h / 7 day limits.
    #[serde(default)]
    pub live_limits: bool,
    #[serde(default = "default_refresh")]
    pub refresh_secs: u64,
    #[serde(default)]
    pub accounts: Vec<Account>,
}

fn default_refresh() -> u64 {
    120
}

pub const PALETTE: [&str; 6] = ["#e8825c", "#34c4b0", "#9e7af2", "#f078aa", "#68a0fa", "#f6c344"];

pub fn dir() -> PathBuf {
    dirs::config_dir().unwrap_or_else(|| PathBuf::from(".")).join("quotaring")
}

fn file() -> PathBuf {
    dir().join("config.json")
}

/// Early builds were called "Jauge IA": carry their settings over once.
fn migrate_old_config() {
    let old = dirs::config_dir().unwrap_or_else(|| PathBuf::from(".")).join("jauge-ia").join("config.json");
    if !file().is_file() && old.is_file() {
        let _ = std::fs::create_dir_all(dir());
        let _ = std::fs::copy(old, file());
    }
}

pub fn load() -> Config {
    migrate_old_config();
    if let Ok(txt) = std::fs::read_to_string(file()) {
        if let Ok(cfg) = serde_json::from_str::<Config>(txt.trim_start_matches('\u{feff}')) {
            return cfg;
        }
    }
    first_run()
}

pub fn save(cfg: &Config) -> Result<(), String> {
    std::fs::create_dir_all(dir()).map_err(|e| e.to_string())?;
    let txt = serde_json::to_string_pretty(cfg).map_err(|e| e.to_string())?;
    std::fs::write(file(), txt).map_err(|e| e.to_string())
}

/// First launch: pick up the Claude Code folders that already exist on this machine.
fn first_run() -> Config {
    let mut accounts = Vec::new();
    for (i, d) in crate::providers::claude::detect().into_iter().enumerate() {
        if d.has_login || d.has_history {
            accounts.push(Account {
                id: format!("auto-{i}"),
                kind: "claude".into(),
                name: if i == 0 { "Claude Code".into() } else { d.label.clone() },
                color: PALETTE[i % PALETTE.len()].into(),
                path: d.path,
            });
        }
    }
    let cfg = Config { live_limits: false, refresh_secs: default_refresh(), accounts };
    let _ = save(&cfg);
    cfg
}

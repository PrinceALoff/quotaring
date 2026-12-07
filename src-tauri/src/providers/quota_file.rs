//! "Quota file" provider: any tool can drop a small JSON file and the app displays it.
//! Two shapes are understood:
//!
//! 1) Universal:
//!    { "ts": "2026-12-06T21:00:00Z", "plan": "Pro",
//!      "buckets": [ { "label": "Weekly", "used_pct": 20, "resets_at": "2026-12-13T09:56:55Z" } ] }
//!
//! 2) Antigravity CLI status line payload (copied as-is by a status line script):
//!    { "ts": "...", "plan_tier": "...",
//!      "quota": { "gemini-weekly": { "remaining_fraction": 0.8, "reset_time": "...", "reset_in_seconds": 564334 } } }

use super::{Bucket, State};
use crate::config::Account;
use chrono::{DateTime, Utc};
use serde_json::Value;

fn parse_time(v: &Value) -> Option<i64> {
    match v {
        Value::String(s) => DateTime::parse_from_rfc3339(s).ok().map(|d| d.timestamp()),
        Value::Number(n) => n.as_i64().map(|x| if x > 10_000_000_000 { x / 1000 } else { x }),
        _ => None,
    }
}

fn pretty(name: &str) -> String {
    let s = name.replace(['-', '_'], " ");
    let mut c = s.chars();
    c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or(s)
}

pub fn fetch(acc: &Account) -> State {
    let mut st = State::new(acc);
    st.sub = "Fichier de quota".into();
    let txt = match std::fs::read_to_string(&acc.path) {
        Ok(t) => t,
        Err(_) => {
            st.status = "Pas encore de relevé : lance l'outil une fois".into();
            return st;
        }
    };
    let v: Value = match serde_json::from_str(txt.trim_start_matches('\u{feff}')) {
        Ok(v) => v,
        Err(e) => {
            st.status = format!("Relevé illisible ({e})");
            return st;
        }
    };
    let now = Utc::now().timestamp();
    let ts = parse_time(&v["ts"]).unwrap_or(now);
    if let Some(p) = v["plan_tier"].as_str().or_else(|| v["plan"].as_str()) {
        st.sub = p.to_string();
    }

    if let Some(q) = v["quota"].as_object() {
        for (name, b) in q {
            let mut pct = b["remaining_fraction"].as_f64().map(|r| (100.0 - r * 100.0).clamp(0.0, 100.0));
            let resets_at = b["reset_in_seconds"].as_f64().map(|s| ts + s as i64).or_else(|| parse_time(&b["reset_time"]));
            if resets_at.is_some_and(|r| r < now) {
                pct = Some(0.0); // the limit has reset since the last reading
            }
            st.buckets.push(Bucket { label: pretty(name), pct, resets_at });
        }
    }
    if let Some(arr) = v["buckets"].as_array() {
        for b in arr {
            st.buckets.push(Bucket {
                label: b["label"].as_str().unwrap_or("Limite").to_string(),
                pct: b["used_pct"].as_f64(),
                resets_at: parse_time(&b["resets_at"]),
            });
        }
    }
    let age = (now - ts) / 60;
    if st.buckets.is_empty() {
        st.status = "Aucune limite reçue pour ce compte".into();
    } else if age > 10 {
        st.stale_min = Some(age);
        st.info = true;
    }
    st
}

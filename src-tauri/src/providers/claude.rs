//! Claude Code accounts.
//!  - Tokens: read from the local session logs (`<config dir>/projects/**/*.jsonl`), incrementally.
//!  - Limits (5 h / 7 days, in %): optional and EXPERIMENTAL. Uses an undocumented Anthropic
//!    endpoint with the login Claude Code already stored. Read-only, the token is never kept or logged.

use super::{Bucket, State, Tokens};
use crate::config::Account;
use chrono::{DateTime, Local, TimeZone, Utc};
use serde::Serialize;
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::io::{BufRead, BufReader, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

#[derive(Default)]
struct Scan {
    offsets: HashMap<PathBuf, u64>,
    /// (unix seconds, tokens)
    events: Vec<(i64, u64)>,
    seen: HashSet<String>,
}

static SCANS: LazyLock<Mutex<HashMap<String, Scan>>> = LazyLock::new(|| Mutex::new(HashMap::new()));

pub fn fetch(acc: &Account, live: bool) -> State {
    let dir = PathBuf::from(&acc.path);
    let mut st = State::new(acc);
    st.sub = "Claude Code".into();
    st.tokens = tokens(&format!("{}|{}", acc.id, acc.path), &dir);
    let mut error = None;
    if live {
        if let Err(e) = live_limits(&format!("{}|{}", acc.id, acc.path), &dir, &mut st) {
            error = Some(e);
        }
    }
    st.info = error.as_deref().is_some_and(|e| e.starts_with("Token expiré"));
    st.status = match error {
        Some(e) => e,
        None if st.tokens.is_none() && st.buckets.is_empty() => "Aucun historique trouvé".into(),
        None => String::new(),
    };
    st
}

// ---------- tokens from local logs ----------

fn tokens(key: &str, dir: &Path) -> Option<Tokens> {
    let projects = dir.join("projects");
    if !projects.is_dir() {
        return None;
    }
    let now = Utc::now().timestamp();
    let lim7 = now - 7 * 86400;
    let lim5 = now - 5 * 3600;
    let limd = Local::now()
        .date_naive()
        .and_hms_opt(0, 0, 0)
        .and_then(|d| Local.from_local_datetime(&d).single())
        .map(|d| d.timestamp())
        .unwrap_or(now - 86400);
    let prefix = DateTime::<Utc>::from_timestamp(lim7, 0)?.format("%Y-%m-%dT%H:%M").to_string();

    let mut guard = SCANS.lock().ok()?;
    let scan = guard.entry(key.to_string()).or_default();
    let mut files = Vec::new();
    walk(&projects, &mut files, lim7);
    for f in files {
        scan_file(scan, &f, &prefix);
    }
    scan.events.retain(|e| e.0 >= lim7);
    let mut t = Tokens::default();
    for (ts, n) in &scan.events {
        t.d7 += n;
        if *ts >= limd {
            t.day += n;
        }
        if *ts >= lim5 {
            t.h5 += n;
        }
    }
    Some(t)
}

fn walk(dir: &Path, out: &mut Vec<PathBuf>, min_mtime: i64) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let p = e.path();
        if p.is_dir() {
            walk(&p, out, min_mtime);
        } else if p.extension().is_some_and(|x| x == "jsonl") {
            let recent = e
                .metadata()
                .and_then(|m| m.modified())
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .is_some_and(|d| d.as_secs() as i64 >= min_mtime);
            if recent {
                out.push(p);
            }
        }
    }
}

fn scan_file(scan: &mut Scan, path: &Path, prefix: &str) {
    let Ok(mut f) = File::open(path) else { return };
    let len = f.metadata().map(|m| m.len()).unwrap_or(0);
    let mut off = scan.offsets.get(path).copied().unwrap_or(0);
    if len < off {
        off = 0;
    }
    if len == off || f.seek(SeekFrom::Start(off)).is_err() {
        return;
    }
    let mut r = BufReader::with_capacity(1 << 20, f);
    let mut buf = Vec::new();
    loop {
        buf.clear();
        match r.read_until(b'\n', &mut buf) {
            Ok(0) | Err(_) => break,
            Ok(n) => {
                if buf.last() != Some(&b'\n') {
                    break; // line still being written: read it next time
                }
                off += n as u64;
                if let Ok(line) = std::str::from_utf8(&buf) {
                    handle_line(scan, line, prefix);
                }
            }
        }
    }
    scan.offsets.insert(path.to_path_buf(), off);
}

fn handle_line(scan: &mut Scan, line: &str, prefix: &str) {
    if !line.contains("\"output_tokens\"") {
        return;
    }
    let Some(i) = line.find("\"timestamp\":\"") else { return };
    let Some(ts) = line.get(i + 13..i + 29) else { return };
    if ts < prefix {
        return; // older than 7 days: skip without parsing
    }
    let Ok(v) = serde_json::from_str::<Value>(line) else { return };
    let m = &v["message"];
    let u = &m["usage"];
    if !u.is_object() {
        return;
    }
    let id = m["id"].as_str().unwrap_or("");
    let rq = v["requestId"].as_str().unwrap_or("");
    if !id.is_empty() && !scan.seen.insert(format!("{id}|{rq}")) {
        return; // same answer written several times
    }
    let n = u["input_tokens"].as_u64().unwrap_or(0)
        + u["output_tokens"].as_u64().unwrap_or(0)
        + u["cache_creation_input_tokens"].as_u64().unwrap_or(0);
    let Some(t) = v["timestamp"].as_str().and_then(|s| DateTime::parse_from_rfc3339(s).ok()) else { return };
    scan.events.push((t.timestamp(), n));
}

// ---------- live limits (experimental) ----------

struct Live {
    next_ok: Instant,
    sub: String,
    buckets: Vec<Bucket>,
    note: Option<String>,
}

struct Fail {
    msg: String,
    retry_secs: u64,
}

static LIVE: LazyLock<Mutex<HashMap<String, Live>>> = LazyLock::new(|| Mutex::new(HashMap::new()));

/// Asks Anthropic at most every 4 minutes per account, keeps the last good values when the
/// service says "too many requests", and honours its Retry-After delay.
fn live_limits(key: &str, dir: &Path, st: &mut State) -> Result<(), String> {
    if let Ok(g) = LIVE.lock() {
        if let Some(c) = g.get(key) {
            if Instant::now() < c.next_ok {
                st.sub = c.sub.clone();
                st.buckets = c.buckets.clone();
                return c.note.clone().map_or(Ok(()), Err);
            }
        }
    }
    let result = request(dir);
    let mut g = LIVE.lock().map_err(|_| "Erreur interne".to_string())?;
    match result {
        Ok((sub, buckets)) => {
            st.sub = sub.clone();
            st.buckets = buckets.clone();
            save_disk(key, &sub, &buckets);
            g.insert(key.to_string(), Live { next_ok: Instant::now() + Duration::from_secs(240), sub, buckets, note: None });
            Ok(())
        }
        Err(f) => {
            let old = g.remove(key);
            let (sub, mut buckets) = old.map(|o| (o.sub, o.buckets)).unwrap_or_default();
            let mut sub = sub;
            if buckets.is_empty() {
                if let Some((s2, b2)) = load_disk(key) {
                    sub = s2;
                    buckets = b2;
                }
            }
            let msg = if buckets.is_empty() { f.msg.clone() } else { format!("{} Dernières valeurs affichées.", f.msg) };
            if !sub.is_empty() {
                st.sub = sub.clone();
            }
            st.buckets = buckets.clone();
            g.insert(key.to_string(), Live { next_ok: Instant::now() + Duration::from_secs(f.retry_secs), sub, buckets, note: Some(msg.clone()) });
            Err(msg)
        }
    }
}

fn cache_file() -> PathBuf {
    crate::config::dir().join("live-cache.json")
}

/// Keeps the last good limits on disk so they are still shown after a restart.
fn save_disk(key: &str, sub: &str, buckets: &[Bucket]) {
    let mut all: serde_json::Map<String, Value> = std::fs::read_to_string(cache_file())
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default();
    all.insert(key.to_string(), serde_json::json!({ "sub": sub, "buckets": buckets }));
    let _ = std::fs::create_dir_all(crate::config::dir());
    let _ = std::fs::write(cache_file(), serde_json::to_string(&all).unwrap_or_default());
}

fn load_disk(key: &str) -> Option<(String, Vec<Bucket>)> {
    let all: Value = serde_json::from_str(&std::fs::read_to_string(cache_file()).ok()?).ok()?;
    let e = all.get(key)?;
    let sub = e["sub"].as_str().unwrap_or("").to_string();
    let mut buckets: Vec<Bucket> = serde_json::from_value(e["buckets"].clone()).ok()?;
    let now = Utc::now().timestamp();
    for b in &mut buckets {
        if b.resets_at.is_some_and(|r| r < now) {
            b.pct = Some(0.0); // that window has reset since
        }
    }
    Some((sub, buckets))
}

fn fail(msg: impl Into<String>, retry_secs: u64) -> Fail {
    Fail { msg: msg.into(), retry_secs }
}

fn request(dir: &Path) -> Result<(String, Vec<Bucket>), Fail> {
    request_inner(dir, true)
}

/// Finds the `claude` command line tool, if Claude Code is installed.
fn claude_cli() -> Option<PathBuf> {
    let exe = if cfg!(windows) { "claude.exe" } else { "claude" };
    let mut cands: Vec<PathBuf> = Vec::new();
    if let Some(home) = dirs::home_dir() {
        cands.push(home.join(".local").join("bin").join(exe));
        cands.push(home.join(".claude").join("local").join(exe));
    }
    if let Ok(path) = std::env::var("PATH") {
        for d in std::env::split_paths(&path) {
            cands.push(d.join(exe));
            if cfg!(windows) {
                cands.push(d.join("claude.cmd"));
            }
        }
    }
    cands.into_iter().find(|p| p.is_file())
}

static LAST_REFRESH: LazyLock<Mutex<HashMap<PathBuf, Instant>>> = LazyLock::new(|| Mutex::new(HashMap::new()));

/// Asks Claude Code itself to renew its login (`claude auth status` renews an expired token, it sends no
/// message and uses no quota). The app never touches the token: Claude Code does the renewing.
/// At most once every 30 minutes per account.
fn ask_claude_to_renew(dir: &Path) {
    if let Ok(mut g) = LAST_REFRESH.lock() {
        if g.get(dir).is_some_and(|t| t.elapsed() < Duration::from_secs(1800)) {
            return;
        }
        g.insert(dir.to_path_buf(), Instant::now());
    }
    let Some(cli) = claude_cli() else { return };
    let mut cmd = std::process::Command::new(cli);
    cmd.args(["auth", "status"])
        .env("CLAUDE_CONFIG_DIR", dir)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // no console window
    }
    if let Ok(mut child) = cmd.spawn() {
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(25) {
            if matches!(child.try_wait(), Ok(Some(_))) {
                return;
            }
            std::thread::sleep(Duration::from_millis(200));
        }
        let _ = child.kill();
    }
}

fn request_inner(dir: &Path, allow_renew: bool) -> Result<(String, Vec<Bucket>), Fail> {
    let cred = dir.join(".credentials.json");
    if !cred.is_file() {
        return Err(fail(
            if cfg!(target_os = "macos") {
                "Mac : la lecture du Trousseau arrive bientôt (tokens seulement pour l'instant)."
            } else {
                "Non connecté : ouvre ce compte dans Claude Code."
            },
            30,
        ));
    }
    let txt = std::fs::read_to_string(&cred).map_err(|e| fail(e.to_string(), 60))?;
    let v: Value = serde_json::from_str(txt.trim_start_matches('\u{feff}')).map_err(|_| fail("Fichier de connexion illisible.", 60))?;
    let o = &v["claudeAiOauth"];
    let mut sub = String::new();
    if let Some(s) = o["subscriptionType"].as_str() {
        let mut c = s.chars();
        let cap = c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default();
        sub = format!("Abonnement {cap}");
    }
    if o["expiresAt"].as_i64().unwrap_or(0) < Utc::now().timestamp_millis() {
        if allow_renew {
            ask_claude_to_renew(dir);
            return request_inner(dir, false);
        }
        return Err(fail("Token expiré : l'appli a demandé à Claude Code de le renouveler. Si ça persiste, lance « claude » une fois dans un terminal sur ce compte. Rien à reconnecter.", 30));
    }
    let token = o["accessToken"].as_str().ok_or_else(|| fail("Connexion incomplète.", 60))?;
    let resp = match ureq::get("https://api.anthropic.com/api/oauth/usage")
        .set("Authorization", &format!("Bearer {token}"))
        .set("anthropic-beta", "oauth-2025-04-20")
        .set("User-Agent", "quotaring/0.1")
        .timeout(Duration::from_secs(15))
        .call()
    {
        Ok(r) => r,
        Err(ureq::Error::Status(429, r)) => {
            let wait = r.header("retry-after").and_then(|h| h.trim().parse::<u64>().ok()).unwrap_or(300).clamp(120, 1800);
            return Err(fail("Anthropic limite la fréquence des demandes.", wait));
        }
        Err(ureq::Error::Status(code, _)) => return Err(fail(format!("Limites indisponibles (erreur {code})."), 180)),
        Err(e) => return Err(fail(format!("Limites indisponibles ({}).", short(&e.to_string())), 60)),
    };
    let j: Value = resp.into_json().map_err(|e| fail(e.to_string(), 120))?;
    let mut buckets = Vec::new();
    for (key, label) in [("five_hour", "5 heures"), ("seven_day", "7 jours")] {
        let b = &j[key];
        if b.is_object() {
            buckets.push(Bucket {
                label: label.into(),
                pct: b["utilization"].as_f64(),
                resets_at: b["resets_at"].as_str().and_then(|s| DateTime::parse_from_rfc3339(s).ok()).map(|d| d.timestamp()),
            });
        }
    }
    Ok((sub, buckets))
}

fn short(s: &str) -> String {
    s.chars().take(80).collect()
}

// ---------- detection of existing Claude Code folders ----------

#[derive(Serialize)]
pub struct Detected {
    pub path: String,
    pub label: String,
    pub has_login: bool,
    pub has_history: bool,
}

pub fn detect() -> Vec<Detected> {
    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Ok(p) = std::env::var("CLAUDE_CONFIG_DIR") {
        candidates.push(PathBuf::from(p));
    }
    if let Some(home) = dirs::home_dir() {
        candidates.push(home.join(".claude"));
        if let Ok(rd) = std::fs::read_dir(&home) {
            for e in rd.flatten() {
                let n = e.file_name().to_string_lossy().to_string();
                if n.starts_with(".claude-") && e.path().is_dir() {
                    candidates.push(e.path());
                }
            }
        }
    }
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for p in candidates {
        let s = p.to_string_lossy().to_string();
        if !p.is_dir() || !seen.insert(s.clone()) {
            continue;
        }
        let has_login = p.join(".credentials.json").is_file();
        let has_history = p.join("projects").is_dir();
        if has_login || has_history {
            let label = p.file_name().map(|n| n.to_string_lossy().trim_start_matches('.').to_string()).unwrap_or_default();
            out.push(Detected { path: s, label, has_login, has_history });
        }
    }
    out
}

mod config;
mod providers;

use std::process::Command;
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tauri::image::Image;
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, LogicalSize, Manager, PhysicalPosition, WebviewWindow, WindowEvent};
use tauri_plugin_autostart::{MacosLauncher, ManagerExt};
use tauri_plugin_notification::NotificationExt;

const WIDTH: f64 = 432.0; // 404 of panel + 2 x 14 of transparent margin (drop shadow)

/// Where the window is anchored: x = horizontal center (physical px),
/// y = reference edge, `above` = window sits above the tray icon (taskbar at the bottom).
#[derive(Clone, Copy)]
struct Anchor {
    x: i32,
    y: i32,
    above: bool,
}

struct Shared {
    anchor: Mutex<Option<Anchor>>,
    last_hidden: Mutex<Instant>,
}

// ---------- commands called by the UI ----------

#[tauri::command]
fn get_config() -> config::Config {
    config::load()
}

#[tauri::command]
fn save_config(cfg: config::Config) -> Result<(), String> {
    config::save(&cfg)
}

#[tauri::command]
async fn refresh() -> Result<Vec<providers::State>, String> {
    tauri::async_runtime::spawn_blocking(|| {
        let cfg = config::load();
        cfg.accounts.iter().map(|a| providers::fetch(a, cfg.live_limits)).collect()
    })
    .await
    .map_err(|e| e.to_string())
}

#[tauri::command]
fn fit(app: AppHandle, height: f64) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.set_size(LogicalSize::new(WIDTH, height));
        if w.is_visible().unwrap_or(false) {
            reposition(&app, &w);
        }
    }
}

#[tauri::command]
fn set_tray(app: AppHandle, rgba: Vec<u8>, size: u32, tooltip: String) {
    if let Some(t) = app.tray_by_id("main") {
        let _ = t.set_icon(Some(Image::new_owned(rgba, size, size)));
        let _ = t.set_tooltip(Some(tooltip));
    }
}

#[tauri::command]
fn notify(app: AppHandle, title: String, body: String) {
    let _ = app.notification().builder().title(title).body(body).show();
}

#[tauri::command]
fn detect_claude() -> Vec<providers::claude::Detected> {
    providers::claude::detect()
}

#[tauri::command]
fn default_quota_path() -> String {
    dirs::home_dir()
        .map(|h| h.join(".gemini").join("antigravity-cli").join("quota-courant.json").to_string_lossy().to_string())
        .unwrap_or_default()
}

#[tauri::command]
fn default_new_claude_dir(slug: String) -> String {
    dirs::home_dir()
        .map(|h| h.join(format!(".claude-{slug}")).to_string_lossy().to_string())
        .unwrap_or_default()
}

/// Creates the folder of a new Claude Code account and opens a terminal where the user logs in with /login.
#[tauri::command]
fn new_claude_login(path: String) -> Result<(), String> {
    std::fs::create_dir_all(&path).map_err(|e| e.to_string())?;
    #[cfg(target_os = "windows")]
    {
        let cmd = format!("$env:CLAUDE_CONFIG_DIR='{}'; claude", path.replace('\'', "''"));
        Command::new("cmd")
            .args(["/C", "start", "", "powershell", "-NoExit", "-Command", &cmd])
            .spawn()
            .map_err(|e| e.to_string())?;
    }
    #[cfg(target_os = "macos")]
    {
        let script = format!(
            "tell application \"Terminal\" to do script \"CLAUDE_CONFIG_DIR='{}' claude\"",
            path.replace('\'', "'\\''").replace('"', "")
        );
        Command::new("osascript").args(["-e", &script]).spawn().map_err(|e| e.to_string())?;
    }
    #[cfg(target_os = "linux")]
    {
        let inner = format!("CLAUDE_CONFIG_DIR='{}' claude; exec bash", path.replace('\'', "'\\''"));
        let terms: [(&str, &[&str]); 5] = [
            ("x-terminal-emulator", &["-e"]),
            ("gnome-terminal", &["--"]),
            ("konsole", &["-e"]),
            ("xfce4-terminal", &["-e"]),
            ("xterm", &["-e"]),
        ];
        let mut ok = false;
        for (t, args) in terms {
            if Command::new(t).args(args).args(["bash", "-c", &inner]).spawn().is_ok() {
                ok = true;
                break;
            }
        }
        if !ok {
            return Err("Aucun terminal trouvé. Lance : CLAUDE_CONFIG_DIR=<dossier> claude".into());
        }
    }
    Ok(())
}

#[tauri::command]
fn get_autostart(app: AppHandle) -> bool {
    app.autolaunch().is_enabled().unwrap_or(false)
}

#[tauri::command]
fn set_autostart(app: AppHandle, on: bool) -> Result<(), String> {
    let al = app.autolaunch();
    (if on { al.enable() } else { al.disable() }).map_err(|e| e.to_string())
}

#[tauri::command]
fn open_config_dir() {
    let d = config::dir();
    let _ = std::fs::create_dir_all(&d);
    #[cfg(target_os = "windows")]
    let _ = Command::new("explorer").arg(&d).spawn();
    #[cfg(target_os = "macos")]
    let _ = Command::new("open").arg(&d).spawn();
    #[cfg(target_os = "linux")]
    let _ = Command::new("xdg-open").arg(&d).spawn();
}

#[tauri::command]
fn quit_app(app: AppHandle) {
    app.exit(0);
}

// ---------- window placement ----------

fn reposition(app: &AppHandle, w: &WebviewWindow) {
    let shared = app.state::<Shared>();
    let anchor = *shared.anchor.lock().unwrap();
    let size = match w.outer_size() {
        Ok(s) => s,
        Err(_) => return,
    };
    let (mut x, mut y);
    let mon = w.current_monitor().ok().flatten().or_else(|| w.primary_monitor().ok().flatten());
    match (anchor, &mon) {
        (Some(a), _) => {
            x = a.x - size.width as i32 / 2;
            y = if a.above { a.y - size.height as i32 } else { a.y };
        }
        (None, Some(m)) => {
            // opened from the menu: bottom right of the screen, above a typical taskbar
            x = m.position().x + m.size().width as i32 - size.width as i32 - 8;
            y = m.position().y + m.size().height as i32 - size.height as i32 - 56;
        }
        _ => return,
    }
    if let Some(m) = &mon {
        let (mx, my, mw, mh) = (m.position().x, m.position().y, m.size().width as i32, m.size().height as i32);
        x = x.clamp(mx + 4, (mx + mw - size.width as i32 - 4).max(mx + 4));
        y = y.clamp(my + 4, (my + mh - size.height as i32 - 4).max(my + 4));
    }
    let _ = w.set_position(PhysicalPosition::new(x, y));
}

fn show_window(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        reposition(app, &w);
        let _ = w.show();
        let _ = w.set_focus();
        let _ = app.emit("opened", ());
    }
}

fn toggle(app: &AppHandle, click: Option<(i32, i32, i32, i32)>) {
    let Some(w) = app.get_webview_window("main") else { return };
    let shared = app.state::<Shared>();
    if w.is_visible().unwrap_or(false) {
        let _ = w.hide();
        return;
    }
    // The click on the tray icon first makes the window lose focus (it hides itself),
    // then arrives here: ignore that click so it acts as "close".
    if shared.last_hidden.lock().unwrap().elapsed() < Duration::from_millis(300) {
        return;
    }
    if let Some((px, py, pw, ph)) = click {
        let screen_h = w.current_monitor().ok().flatten().or_else(|| w.primary_monitor().ok().flatten()).map(|m| m.position().y + m.size().height as i32).unwrap_or(1080);
        let above = py > screen_h / 2;
        *shared.anchor.lock().unwrap() = Some(Anchor { x: px + pw / 2, y: if above { py + 4 } else { py + ph - 4 }, above });
    }
    show_window(app);
}

fn blank_icon() -> Image<'static> {
    let n = 32usize;
    let mut px = vec![0u8; n * n * 4];
    let c = (n as f32 - 1.0) / 2.0;
    for y in 0..n {
        for x in 0..n {
            let d = ((x as f32 - c).powi(2) + (y as f32 - c).powi(2)).sqrt();
            if d <= 14.5 {
                let i = (y * n + x) * 4;
                px[i..i + 4].copy_from_slice(&[104, 160, 250, 255]);
            }
        }
    }
    Image::new_owned(px, n as u32, n as u32)
}

pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| show_window(app)))
        .plugin(tauri_plugin_autostart::init(MacosLauncher::LaunchAgent, None))
        .plugin(tauri_plugin_notification::init())
        .manage(Shared { anchor: Mutex::new(None), last_hidden: Mutex::new(Instant::now() - Duration::from_secs(10)) })
        .invoke_handler(tauri::generate_handler![
            get_config,
            save_config,
            refresh,
            fit,
            set_tray,
            notify,
            detect_claude,
            default_quota_path,
            default_new_claude_dir,
            new_claude_login,
            get_autostart,
            set_autostart,
            open_config_dir,
            quit_app
        ])
        .setup(|app| {
            let open = MenuItem::with_id(app, "open", "Ouvrir", true, None::<&str>)?;
            let refresh_i = MenuItem::with_id(app, "refresh", "Rafraîchir maintenant", true, None::<&str>)?;
            let quit = MenuItem::with_id(app, "quit", "Quitter", true, None::<&str>)?;
            let sep = PredefinedMenuItem::separator(app)?;
            let menu = Menu::with_items(app, &[&open, &refresh_i, &sep, &quit])?;

            TrayIconBuilder::with_id("main")
                .icon(blank_icon())
                .tooltip("QuotaRing")
                .menu(&menu)
                .show_menu_on_left_click(false)
                .on_menu_event(|app, ev| match ev.id().as_ref() {
                    "open" => toggle(app, None),
                    "refresh" => {
                        let _ = app.emit("refresh-now", ());
                    }
                    "quit" => app.exit(0),
                    _ => {}
                })
                .on_tray_icon_event(|tray, ev| {
                    if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, rect, .. } = ev {
                        let scale = tray.app_handle().get_webview_window("main").and_then(|w| w.scale_factor().ok()).unwrap_or(1.0);
                        let (px, py) = match rect.position {
                            tauri::Position::Physical(p) => (p.x, p.y),
                            tauri::Position::Logical(p) => ((p.x * scale) as i32, (p.y * scale) as i32),
                        };
                        let (pw, ph) = match rect.size {
                            tauri::Size::Physical(s) => (s.width as i32, s.height as i32),
                            tauri::Size::Logical(s) => ((s.width * scale) as i32, (s.height * scale) as i32),
                        };
                        toggle(tray.app_handle(), Some((px, py, pw, ph)));
                    }
                })
                .build(app)?;

            // Dev helper: QUOTARING_OPEN=1 opens the window shortly after start (for screenshots).
            if std::env::var("QUOTARING_OPEN").is_ok() {
                let h = app.handle().clone();
                std::thread::spawn(move || {
                    std::thread::sleep(Duration::from_secs(4));
                    show_window(&h);
                });
            }

            if let Some(w) = app.get_webview_window("main") {
                let handle = app.handle().clone();
                w.on_window_event(move |e| {
                    if let WindowEvent::Focused(false) = e {
                        if let Some(win) = handle.get_webview_window("main") {
                            if win.is_visible().unwrap_or(false) {
                                let _ = win.hide();
                                *handle.state::<Shared>().last_hidden.lock().unwrap() = Instant::now();
                            }
                        }
                    }
                });
            }
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running QuotaRing");
}

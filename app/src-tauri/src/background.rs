//! Orbem without its window: the icon near the clock, starting with Windows, and making room while a game runs.
//!
//! Closing the window only hides it when the user chose that, so the PC assistant, its shortcut and its name keep
//! working. The chat model is given back a few minutes later when it only loads on demand.

use crate::{assistant, settings::Settings, AppState};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager};

/// Started with Windows: no window until the user opens it.
pub fn quiet_start() -> bool {
    // restarting after an update hands on the arguments, but then the user is looking
    cfg!(windows) && std::env::args().any(|a| a == QUIET) && std::env::var_os(SHOW).is_none()
}
const QUIET: &str = "--background";
pub const SHOW: &str = "ORBEM_SHOW_WINDOW";
/// With its window hidden this long, a chat model that only loads on demand is given back.
const LINGER: Duration = Duration::from_secs(5 * 60);

static HIDDEN: Mutex<Option<Instant>> = Mutex::new(None);
fn hidden() -> std::sync::MutexGuard<'static, Option<Instant>> {
    HIDDEN.lock().unwrap_or_else(|e| e.into_inner())
}

fn settings(app: &AppHandle) -> Settings {
    app.state::<AppState>().settings.lock().unwrap().clone()
}

/// The main window in front, from wherever it was.
pub fn show_main(app: &AppHandle) {
    *hidden() = None;
    if let Some(w) = app.get_window("main") {
        let _ = w.show();
        let _ = w.unminimize();
        let _ = w.set_focus();
    }
}
/// The user closed the main window. True: it was only hidden, Orbem goes on.
pub fn keep_running(app: &AppHandle) -> bool {
    if !cfg!(windows) || !settings(app).keep_running {
        return false;
    }
    if let Some(w) = app.get_window("main") {
        let _ = w.hide();
    }
    *hidden() = Some(Instant::now());
    true
}

/// At the start of Orbem.
pub fn start(app: &AppHandle, s: &Settings) {
    if quiet_start() {
        *hidden() = Some(Instant::now());
    } else {
        show_main(app);
    }
    if s.autostart {
        let _ = autostart(true); // the program may have been moved since
    }
    tray::show(app, s);
    #[cfg(windows)]
    {
        let app = app.clone();
        std::thread::spawn(move || watch(&app));
    }
}

/// After a change in Settings.
pub fn changed(app: &AppHandle, old: &Settings, new: &Settings) -> Result<(), String> {
    if old.autostart != new.autostart {
        autostart(new.autostart)?;
    }
    tray::show(app, new);
    Ok(())
}

/// A switch in the icon's menu: saved, and shown in Settings if that is open.
fn set(app: &AppHandle, change: impl Fn(&mut Settings)) {
    let st = app.state::<AppState>();
    let (old, new) = {
        let mut now = st.settings.lock().unwrap();
        let old = now.clone();
        change(&mut now);
        if now.save(&st.settings_path).is_err() {
            *now = old;
            return;
        }
        (old, now.clone())
    };
    let _ = changed(app, &old, &new);
    assistant::changed(app, &st.engine, &old, &new);
    let _ = app.emit_to("main", "settings-changed", ());
}

// ---------------------------------------------------------------- the icon near the clock

mod tray {
    use super::*;

    #[cfg(windows)]
    pub fn show(app: &AppHandle, s: &Settings) {
        use tauri::menu::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem};
        use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
        if !s.keep_running {
            app.remove_tray_by_id("orbem");
            return;
        }
        let name = s.assistant_name.trim();
        let menu = || -> tauri::Result<Menu<tauri::Wry>> {
            let m = Menu::new(app)?;
            m.append(&MenuItem::with_id(app, "open", "Open Orbem", true, None::<&str>)?)?;
            if s.assistant {
                m.append(&MenuItem::with_id(app, "talk", format!("Ask {name}"), true, None::<&str>)?)?;
                m.append(&PredefinedMenuItem::separator(app)?)?;
                m.append(&CheckMenuItem::with_id(app, "wake", format!("Listen for “Hey {name}”"), true, s.assistant_wake, None::<&str>)?)?;
            }
            m.append(&CheckMenuItem::with_id(app, "pause", "Pause for a game", true, paused().is_some(), None::<&str>)?)?;
            m.append(&CheckMenuItem::with_id(app, "autostart", "Start with Windows", true, s.autostart, None::<&str>)?)?;
            m.append(&PredefinedMenuItem::separator(app)?)?;
            m.append(&MenuItem::with_id(app, "quit", "Quit Orbem", true, None::<&str>)?)?;
            Ok(m)
        };
        let Ok(menu) = menu() else { return };
        let tip = match paused() {
            Some(game) if game.is_empty() => "Orbem: paused".to_string(),
            Some(game) => format!("Orbem: paused while you play {game}"),
            None if s.assistant && s.assistant_wake => format!("Orbem: listening for “Hey {name}”"),
            None => "Orbem".into(),
        };
        let tip: String = tip.chars().take(120).collect();
        if let Some(t) = app.tray_by_id("orbem") {
            let _ = t.set_menu(Some(menu));
            let _ = t.set_tooltip(Some(tip));
            return;
        }
        let Some(icon) = app.default_window_icon().cloned() else { return };
        let _ = TrayIconBuilder::with_id("orbem").icon(icon).tooltip(tip).menu(&menu).show_menu_on_left_click(false)
            .on_menu_event(|app, e| {
                let app = app.clone();
                let id = e.id().as_ref().to_string();
                // not on the window's own thread: some of these wait for a model to stop
                std::thread::spawn(move || match id.as_str() {
                    "open" => show_main(&app),
                    "talk" => assistant::toggle(&app),
                    "wake" => set(&app, |s| s.assistant_wake = !s.assistant_wake),
                    "autostart" => set(&app, |s| s.autostart = !s.autostart),
                    "pause" => pause_by_hand(&app, paused().is_none()),
                    "quit" => app.exit(0),
                    _ => {}
                });
            })
            .on_tray_icon_event(|t, e| {
                if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = e {
                    show_main(t.app_handle());
                }
            })
            .build(app);
    }
    #[cfg(not(windows))]
    pub fn show(_: &AppHandle, _: &Settings) {}
}

// ---------------------------------------------------------------- starting with Windows

/// The value in the list of programs that Windows starts. A test copy gets one of its own.
#[cfg(windows)]
fn autostart(on: bool) -> Result<(), String> {
    use windows::core::{w, HSTRING};
    use windows::Win32::Foundation::ERROR_FILE_NOT_FOUND;
    use windows::Win32::System::Registry::{RegDeleteKeyValueW, RegSetKeyValueW, HKEY_CURRENT_USER, REG_SZ};
    let name = HSTRING::from(match crate::profile_name() { Some(p) => format!("Orbem ({p})"), None => "Orbem".into() });
    let list = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
    let r = unsafe {
        if on {
            let exe = std::env::current_exe().map_err(|e| e.to_string())?;
            let line: Vec<u16> = format!("\"{}\" {QUIET}", exe.display()).encode_utf16().chain([0]).collect();
            RegSetKeyValueW(HKEY_CURRENT_USER, list, &name, REG_SZ.0, Some(line.as_ptr().cast()), (line.len() * 2) as u32)
        } else {
            match RegDeleteKeyValueW(HKEY_CURRENT_USER, list, &name) {
                e if e == ERROR_FILE_NOT_FOUND => return Ok(()),
                e => e,
            }
        }
    };
    r.ok().map_err(|e| format!("Windows didn't accept the change: {}", e.message()))
}
#[cfg(not(windows))]
fn autostart(on: bool) -> Result<(), String> {
    if on { Err("starting with the computer works on Windows only for now".into()) } else { Ok(()) }
}

// ---------------------------------------------------------------- making room for a game

struct Pause {
    /// the game's name; empty: the user paused it
    name: String,
    pid: Option<u32>,
    /// when the game was last in front
    seen: Instant,
    /// the chat model was loaded and comes back afterwards
    chat_model: bool,
}
static PAUSE: Mutex<Option<Pause>> = Mutex::new(None);
/// One change at a time: stopping and loading models takes a moment.
static CHANGING: Mutex<()> = Mutex::new(());
fn pause() -> std::sync::MutexGuard<'static, Option<Pause>> {
    PAUSE.lock().unwrap_or_else(|e| e.into_inner())
}
/// What Orbem is paused for: a game's name, or nothing when the user did it.
pub fn paused() -> Option<String> {
    pause().as_ref().map(|p| p.name.clone())
}
/// A game the user wants Orbem to go on beside, until it ends.
static LEAVE: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
static LET_GO: AtomicBool = AtomicBool::new(false);

/// Give the graphics card back and be quiet.
#[cfg_attr(not(windows), allow(dead_code))]
fn make_room(app: &AppHandle, name: String, pid: Option<u32>) {
    let _one = CHANGING.lock().unwrap_or_else(|e| e.into_inner());
    if pause().is_some() {
        return;
    }
    let engine = &app.state::<AppState>().engine;
    let loaded = engine.inner.lock().unwrap().child.is_some();
    *pause() = Some(Pause { name: name.clone(), pid, seen: Instant::now(), chat_model: loaded });
    LET_GO.store(loaded, Ordering::SeqCst);
    assistant::pause(app, &name);
    crate::voice::rest();
    crate::docs::stop_embedder();
    let_go(app);
    tray::show(app, &settings(app));
}
/// The chat model goes as soon as it isn't writing a reply.
fn let_go(app: &AppHandle) {
    let st = app.state::<AppState>();
    if !LET_GO.load(Ordering::SeqCst) || st.engine.active_conversation().is_some() || st.compact_cancel.lock().unwrap().is_some() {
        return;
    }
    LET_GO.store(false, Ordering::SeqCst);
    st.engine.stop_process("making room for a game");
    st.engine.emit_status();
}
fn come_back(app: &AppHandle) {
    let _one = CHANGING.lock().unwrap_or_else(|e| e.into_inner());
    let Some(was) = pause().take() else { return };
    LET_GO.store(false, Ordering::SeqCst);
    let s = settings(app);
    tray::show(app, &s);
    assistant::resume(app, &s); // first, so that the chat model takes the room that is left
    let engine = &app.state::<AppState>().engine;
    // a model that loads on demand can wait for the next message when nobody is looking
    if was.chat_model && !(s.lazy_model && hidden().is_some()) && engine.inner.lock().unwrap().child.is_none() {
        engine.start(&s);
    }
}
/// From the icon's menu or the assistant's bar.
pub fn pause_by_hand(app: &AppHandle, on: bool) {
    if on {
        make_room(app, String::new(), None);
    } else {
        if let Some(pid) = pause().as_ref().and_then(|p| p.pid) {
            LEAVE.store(pid, Ordering::SeqCst);
        }
        come_back(app);
    }
}

#[cfg(windows)]
fn watch(app: &AppHandle) {
    const TICK: Duration = Duration::from_secs(2);
    /// left alone this long, the game counts as put away
    const AWAY: Duration = Duration::from_secs(10 * 60);
    let mut before = None;
    loop {
        std::thread::sleep(TICK);
        let s = settings(app);
        let game = if s.game_mode { game::in_front() } else { None };
        let leave = LEAVE.load(Ordering::SeqCst);
        if leave != 0 && !game::running(leave) {
            LEAVE.store(0, Ordering::SeqCst);
        }
        let mut over = false;
        let mut playing = false;
        let is_paused = {
            let mut p = pause();
            if let Some(p) = p.as_mut() {
                if let Some(pid) = p.pid {
                    if game.as_ref().is_some_and(|g| g.0 == pid) {
                        p.seen = Instant::now();
                        playing = true;
                    }
                    over = !s.game_mode || !game::running(pid) || p.seen.elapsed() > AWAY;
                }
            }
            p.is_some()
        };
        if over {
            come_back(app);
        } else if is_paused {
            let_go(app);
            // its shortcut must not fire in the middle of a game
            assistant::keys(app, &s, !playing);
        } else if let Some((pid, name)) = game.clone().filter(|g| g.0 != leave && before == Some(g.0)) {
            make_room(app, name, Some(pid));
            assistant::keys(app, &s, false);
        }
        before = game.map(|g| g.0);

        // nobody is looking: a chat model that loads on demand has done its work
        if s.lazy_model && hidden().is_some_and(|t| t.elapsed() > LINGER) {
            let st = app.state::<AppState>();
            let idle = st.engine.active_conversation().is_none() && st.compact_cancel.lock().unwrap().is_none();
            if idle && st.engine.status().state == "ready" {
                st.engine.stop_process("not needed while the window is closed");
                st.engine.emit_status();
            }
        }
    }
}

#[cfg(windows)]
mod game {
    use std::sync::Mutex;
    use std::time::{Duration, Instant};
    use windows::core::{w, PWSTR};
    use windows::Win32::Foundation::{CloseHandle, HWND, RECT};
    use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST};
    use windows::Win32::System::Registry::{RegCloseKey, RegEnumKeyExW, RegGetValueW, RegOpenKeyExW, HKEY, HKEY_CURRENT_USER, KEY_READ, RRF_RT_REG_SZ};
    use windows::Win32::System::Threading::{GetExitCodeProcess, OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION};
    use windows::Win32::UI::Shell::{SHQueryUserNotificationState, QUNS_RUNNING_D3D_FULL_SCREEN};
    use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowLongW, GetWindowRect, GetWindowTextW, GetWindowThreadProcessId, IsZoomed, GWL_STYLE, WS_CAPTION};

    /// Folders that only hold games.
    const PLACES: [&str; 14] = ["\\steamapps\\common\\", "\\epic games\\", "\\riot games\\", "\\xboxgames\\", "\\gog galaxy\\games\\", "\\gog games\\",
        "\\ubisoft game launcher\\games\\", "\\ea games\\", "\\origin games\\", "\\battle.net\\games\\", "\\rockstar games\\", "\\roblox\\versions\\", "\\call of duty\\", "\\minecraft"];
    /// Programs that fill the screen with something other than a game.
    const NOT: [&str; 22] = ["chrome", "msedge", "brave", "firefox", "opera", "vivaldi", "vlc", "mpc-hc64", "mpv", "powerpnt", "obs64", "explorer", "code", "wallpaper32",
        "wallpaper64", "netflix", "spotify", "applicationframehost", "steam", "steamwebhelper", "epicgameslauncher", "discord"];

    /// Does this program, filling the whole screen, look like a game? `d3d`: Windows says a game has the screen to itself.
    pub fn is_game(exe: &str, d3d: bool, known: &[String]) -> bool {
        let e = exe.to_lowercase();
        let file = e.rsplit('\\').next().unwrap_or("").trim_end_matches(".exe");
        !file.is_empty() && !NOT.contains(&file) && !file.starts_with("orbem")
            && (d3d || file == "javaw" || PLACES.iter().any(|p| e.contains(p)) || known.iter().any(|k| *k == e))
    }

    /// The game that fills the screen in front of the user: its process and its name.
    pub fn in_front() -> Option<(u32, String)> {
        unsafe {
            let h = GetForegroundWindow();
            let mut pid = 0;
            GetWindowThreadProcessId(h, Some(&mut pid));
            if h.is_invalid() || pid == 0 || pid == std::process::id() || !fills_screen(h) {
                return None;
            }
            let exe = exe_of(pid)?;
            let d3d = SHQueryUserNotificationState().is_ok_and(|s| s == QUNS_RUNNING_D3D_FULL_SCREEN);
            if !is_game(&exe, d3d, &known()) {
                return None;
            }
            let mut b = [0u16; 128];
            let n = GetWindowTextW(h, &mut b).max(0) as usize;
            let title = String::from_utf16_lossy(&b[..n]).trim().to_string();
            let file = exe.rsplit('\\').next().unwrap_or("").trim_end_matches(".exe").to_string();
            Some((pid, if title.is_empty() || title.chars().count() > 40 { file } else { title }))
        }
    }
    unsafe fn fills_screen(h: HWND) -> bool {
        let (mut r, mut m) = (RECT::default(), MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() });
        // a maximised window with a title bar isn't full screen, even where there is no taskbar
        let ordinary = IsZoomed(h).as_bool() && GetWindowLongW(h, GWL_STYLE) as u32 & WS_CAPTION.0 == WS_CAPTION.0;
        !ordinary && GetWindowRect(h, &mut r).is_ok() && GetMonitorInfoW(MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST), &mut m).as_bool()
            && r.left <= m.rcMonitor.left && r.top <= m.rcMonitor.top && r.right >= m.rcMonitor.right && r.bottom >= m.rcMonitor.bottom
    }
    unsafe fn exe_of(pid: u32) -> Option<String> {
        let p = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut b = [0u16; 1024];
        let mut n = b.len() as u32;
        let ok = QueryFullProcessImageNameW(p, PROCESS_NAME_WIN32, PWSTR(b.as_mut_ptr()), &mut n).is_ok();
        let _ = CloseHandle(p);
        ok.then(|| String::from_utf16_lossy(&b[..n as usize]))
    }
    pub fn running(pid: u32) -> bool {
        unsafe {
            let Ok(p) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else { return false };
            let mut code = 0;
            let ok = GetExitCodeProcess(p, &mut code).is_ok() && code == 259; // STILL_ACTIVE
            let _ = CloseHandle(p);
            ok
        }
    }
    /// The games Windows' own Game Bar knows, looked up again now and then.
    fn known() -> Vec<String> {
        static LIST: Mutex<Option<(Instant, Vec<String>)>> = Mutex::new(None);
        let mut l = LIST.lock().unwrap_or_else(|e| e.into_inner());
        if l.as_ref().is_none_or(|(t, _)| t.elapsed() > Duration::from_secs(60)) {
            *l = Some((Instant::now(), unsafe { read_known() }));
        }
        l.as_ref().map(|x| x.1.clone()).unwrap_or_default()
    }
    unsafe fn read_known() -> Vec<String> {
        let (mut out, mut all) = (vec![], HKEY::default());
        if RegOpenKeyExW(HKEY_CURRENT_USER, w!("System\\GameConfigStore\\Children"), None, KEY_READ, &mut all).is_err() {
            return out;
        }
        for i in 0..2000 {
            let mut name = [0u16; 128];
            let mut n = name.len() as u32;
            if RegEnumKeyExW(all, i, Some(PWSTR(name.as_mut_ptr())), &mut n, None, None, None, None).is_err() {
                break;
            }
            let mut path = [0u16; 1024];
            let mut size = (path.len() * 2) as u32;
            if RegGetValueW(all, windows::core::PCWSTR(name.as_ptr()), w!("MatchedExeFullPath"), RRF_RT_REG_SZ, None, Some(path.as_mut_ptr().cast()), Some(&mut size)).is_ok() {
                let p = String::from_utf16_lossy(&path[..(size as usize / 2).saturating_sub(1)]).to_lowercase();
                if !p.is_empty() {
                    out.push(p);
                }
            }
        }
        let _ = RegCloseKey(all);
        out
    }

    #[cfg(test)]
    mod tests {
        use super::is_game;
        #[test]
        fn games_and_other_full_screen_programs() {
            let known = vec![r"d:\my games\odd\odd.exe".to_string()];
            for (exe, d3d) in [(r"C:\Program Files (x86)\Steam\steamapps\common\Hades\Hades.exe", false), (r"D:\Epic Games\Fortnite\FortniteClient.exe", false),
                (r"C:\Program Files\Java\bin\javaw.exe", false), (r"D:\My Games\Odd\odd.exe", false), (r"C:\Other\Unknown.exe", true)] {
                assert!(is_game(exe, d3d, &known), "{exe}");
            }
            for (exe, d3d) in [(r"C:\Program Files\Google\Chrome\Application\chrome.exe", true), (r"C:\Program Files\VideoLAN\VLC\vlc.exe", true), (r"C:\Other\Unknown.exe", false),
                (r"C:\Orbem\orbem.exe", true), (r"C:\Program Files (x86)\Steam\steam.exe", false), ("", true)] {
                assert!(!is_game(exe, d3d, &known), "{exe}");
            }
        }
    }
}

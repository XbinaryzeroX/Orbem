//! The PC assistant: a small model of its own that stays loaded, a bar that a shortcut opens over any app, and
//! tools that look things up on this PC (mypc.rs) and use it (pc.rs).
//!
//! It answers in its own llama-server, so the big model stays the chat model. PC control follows the same rules
//! as in chats (pc_rules::gate): deleting, sending, buying and installing always ask, password fields and
//! security windows are off limits, and Esc stops it. Switching the assistant on is the user's OK for the rest.

use crate::{agent, engine::Engine, hardware, llama, mypc, pc, repeat, settings::Settings, turn};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager};

const CTX: u32 = 16_384;
const STEPS: usize = 30;
/// Room it needs on the card besides the model file: the conversation and the picture reader.
const ROOM_MIB: u32 = 700;
/// After this long without a word, the next one starts a new conversation.
const FORGET: Duration = Duration::from_secs(20 * 60);
pub const KEYS: [&str; 5] = ["Ctrl+Shift+Space", "Alt+Space", "Ctrl+Alt+Space", "Ctrl+Alt+O", "Win+Shift+O"];

// ---------------------------------------------------------------- its model

struct Server {
    child: Child,
    port: u16,
    vision: bool,
}
#[derive(Default)]
struct State {
    server: Option<Server>,
    /// off | loading | ready | error
    state: &'static str,
    /// where it runs, or what went wrong
    note: String,
    /// the shortcut could not be registered
    keys_note: String,
    /// what listening for its name is doing
    wake_note: String,
    chat: Vec<Value>,
    last: Option<Instant>,
    cancel: Option<Arc<AtomicBool>>,
}
fn state() -> std::sync::MutexGuard<'static, State> {
    static S: OnceLock<Mutex<State>> = OnceLock::new();
    S.get_or_init(Default::default).lock().unwrap_or_else(|e| e.into_inner())
}

/// The model file: the one chosen in Settings, or the one in .cache/gguf/assistant.
pub fn model_file(s: &Settings) -> Option<PathBuf> {
    let own = PathBuf::from(s.assistant_model.trim());
    if own.is_file() {
        return Some(own);
    }
    let mut v: Vec<PathBuf> = std::fs::read_dir(folder(s)).ok()?.flatten().map(|e| e.path()).filter(|p| is(p, false)).collect();
    v.sort();
    v.into_iter().next()
}
pub fn folder(s: &Settings) -> PathBuf {
    Path::new(&s.project_root).join(".cache").join("gguf").join("assistant")
}
fn is(p: &Path, eyes: bool) -> bool {
    let n = p.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
    n.ends_with(".gguf") && n.contains("mmproj") == eyes
}
/// Its picture reader: the mmproj file beside it.
fn eyes(model: &Path) -> Option<PathBuf> {
    crate::models::find_mmproj(model).or_else(|| {
        let v: Vec<PathBuf> = std::fs::read_dir(model.parent()?).ok()?.flatten().map(|e| e.path()).collect();
        let (e, m): (Vec<_>, Vec<_>) = v.into_iter().filter(|p| is(p, true) || is(p, false)).partition(|p| is(p, true));
        (e.len() == 1 && m.len() == 1).then(|| e[0].clone())
    })
}

fn say_state(app: &AppHandle, s: &'static str, note: impl Into<String>) {
    {
        let mut g = state();
        g.state = s;
        g.note = note.into();
    }
    let _ = app.emit("assistant-state", status(app));
}

pub fn status(app: &AppHandle) -> Value {
    let s = app.state::<crate::AppState>().settings.lock().unwrap().clone();
    let model = model_file(&s);
    let g = state();
    json!({"on": s.assistant, "state": if g.state.is_empty() { "off" } else { g.state }, "note": g.note, "keys": s.assistant_keys, "keys_note": g.keys_note,
        "model": model.as_ref().and_then(|m| m.file_stem()).map(|n| n.to_string_lossy()), "folder": folder(&s).display().to_string(),
        "files": mypc::known_files(), "busy": g.cancel.is_some(), "speak": s.assistant_speak, "name": s.assistant_name.trim(), "wake": s.assistant_wake, "wake_note": g.wake_note, "voice": s.assistant_voice, "microphone": s.microphone, "theme": s.theme, "windows": cfg!(windows)})
}

/// Load the model and wait until it answers. The big model should start after this, so it takes the room that is left.
pub fn start(app: &AppHandle, s: &Settings) {
    static ONE: Mutex<()> = Mutex::new(());
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    if state().server.as_mut().is_some_and(|x| matches!(x.child.try_wait(), Ok(None))) {
        return;
    }
    let Some(model) = model_file(s) else {
        return say_state(app, "error", format!("No model yet. Put a small GGUF model in {}", folder(s).display()));
    };
    let exe = llama::server_exe(&s.project_root);
    if !exe.is_file() {
        return say_state(app, "error", format!("llama.cpp not found at {}", exe.display()));
    }
    say_state(app, "loading", "");
    let needs = hardware::model_mib(&model) + ROOM_MIB;
    // a model that was just stopped gives its memory back within a moment
    let room = !s.assistant_on_cpu && (0..8).any(|i| {
        if i > 0 {
            std::thread::sleep(Duration::from_millis(400));
        }
        hardware::free_mib(&exe) >= needs
    });
    hardware::set_assistant_mib(if room { needs } else { 0 });
    let port = match std::net::TcpListener::bind("127.0.0.1:0").and_then(|l| l.local_addr()) {
        Ok(a) => a.port(),
        Err(e) => return say_state(app, "error", e.to_string()),
    };
    let mut c = Command::new(&exe);
    c.arg("-m").arg(&model).args(["--host", "127.0.0.1", "--port", &port.to_string(), "-c", &CTX.to_string(), "-np", "1", "--jinja", "--no-webui"]);
    if room {
        c.args(["-ngl", "99", "-ctk", "q8_0", "-ctv", "q8_0", "-ub", "256"]);
    } else {
        c.args(["-ngl", "0", "--device", "none", "-t", &(hardware::threads() / 2).max(1).to_string()]);
    }
    let eyes = eyes(&model);
    if let Some(e) = &eyes {
        c.arg("--mmproj").arg(e).arg("--no-mmproj-offload"); // pictures are rare, so they don't hold graphics memory
    }
    c.current_dir(exe.parent().unwrap()).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    let child = match c.spawn() {
        Ok(c) => c,
        Err(e) => return say_state(app, "error", format!("could not start llama.cpp: {e}")),
    };
    state().server = Some(Server { child, port, vision: eyes.is_some() });
    let t = Instant::now();
    while t.elapsed() < Duration::from_secs(120) {
        let up = ureq::get(&format!("http://127.0.0.1:{port}/health")).call().is_ok_and(|mut r| r.body_mut().read_to_string().is_ok_and(|b| b.contains("\"ok\"")));
        if up {
            return say_state(app, "ready", if room { "on the graphics card" } else if s.assistant_on_cpu { "on the processor" }
                else { "on the processor, because the graphics card is full (slower)" });
        }
        match state().server.as_mut().map(|x| x.child.try_wait()) {
            None => return, // switched off meanwhile
            Some(Ok(None)) => {}
            Some(_) => break,
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    stop_server();
    say_state(app, "error", "The model did not start. Its file may be damaged or not supported.");
}

/// Let the model read its instructions once, so the first question is answered as fast as the others.
fn warm(app: &AppHandle) {
    let Some((port, vision)) = state().server.as_ref().map(|s| (s.port, s.vision)) else { return };
    let body = json!({"messages": [{"role": "system", "content": system(app, vision)}, {"role": "user", "content": "hi"}], "tools": tools(vision, app.state::<crate::AppState>().settings.lock().unwrap().brain),
        "max_tokens": 1, "cache_prompt": true, "chat_template_kwargs": {"enable_thinking": false}});
    let _ = ureq::post(&format!("http://127.0.0.1:{port}/v1/chat/completions")).header("Content-Type", "application/json").send(body.to_string());
}

fn stop_server() {
    hardware::set_assistant_mib(0);
    let s = state().server.take();
    if let Some(mut s) = s {
        let _ = s.child.kill();
        let _ = s.child.wait();
    }
}
/// Everything off: the model, the list of files and the shortcut.
pub fn stop() {
    cancel();
    stop_server();
    mypc::forget();
    hotkey::set(None, None);
    let mut g = state();
    g.state = "off";
    g.note.clear();
    g.chat.clear();
}

/// At the start of Orbem, before the big model.
pub fn at_start(app: &AppHandle, s: &Settings) {
    if s.assistant && cfg!(windows) {
        listen(app, s);
        window(app);
        mypc::watch(&s.assistant_folders);
        start(app, s);
        let app = app.clone();
        std::thread::spawn(move || {
            mypc::overview();
            pc::app_names();
            warm(&app);
        });
    }
}

fn listen(app: &AppHandle, s: &Settings) {
    let ok = hotkey::set(Some(app.clone()), Some(&s.assistant_keys));
    state().keys_note = if ok { String::new() } else { format!("Another app already uses {}. Choose another shortcut.", s.assistant_keys) };
}

/// After a change in Settings. The big model gives its room back first and loads again after the small one.
pub fn changed(app: &AppHandle, engine: &Arc<Engine>, old: &Settings, new: &Settings) {
    let model = |s: &Settings| (s.assistant, s.assistant_model.clone(), s.assistant_on_cpu);
    if model(old) != model(new) {
        if !new.assistant {
            stop();
            if let Some(w) = app.get_webview_window("assist") {
                let _ = w.close();
            }
            say_state(app, "off", "");
            // the big model may use the whole card again
            let (engine, new) = (Arc::clone(engine), new.clone());
            if !old.assistant_on_cpu && new.model_choice == "gguf" && engine.active_conversation().is_none() && engine.inner.lock().unwrap().child.is_some() {
                std::thread::spawn(move || engine.start(&new));
            }
            return;
        }
        let (app, engine, new) = (app.clone(), Arc::clone(engine), new.clone());
        std::thread::spawn(move || {
            stop_server();
            let big = !new.assistant_on_cpu && engine.inner.lock().unwrap().child.is_some();
            if big {
                engine.stop_process("making room for the PC assistant");
                engine.emit_status();
            }
            at_start(&app, &new);
            if big {
                engine.start(&new);
            }
        });
    } else if new.assistant {
        if old.assistant_folders != new.assistant_folders {
            mypc::watch(&new.assistant_folders);
        }
        if old.assistant_keys != new.assistant_keys {
            listen(app, new);
        }
        let _ = app.emit("assistant-state", status(app));
    }
}

// ---------------------------------------------------------------- the bar

const WIDTH: f64 = 640.0;

/// The bar's window: made once, hidden until the shortcut is pressed.
fn window(app: &AppHandle) {
    use tauri::{WebviewUrl, WebviewWindowBuilder};
    if app.get_webview_window("assist").is_some() {
        return;
    }
    let _ = WebviewWindowBuilder::new(app, "assist", WebviewUrl::App("assist.html".into())).title("Orbem PC assistant")
        .inner_size(WIDTH, 72.0).decorations(false).transparent(true).shadow(false).resizable(false).always_on_top(true).skip_taskbar(true)
        .visible(false).focused(false).content_protected(true).build();
}
/// Bottom centre of the screen the mouse is on, growing upwards.
fn place(app: &AppHandle, height: f64) {
    let Some(w) = app.get_webview_window("assist") else { return };
    let at = app.cursor_position().ok();
    let screens = app.available_monitors().unwrap_or_default();
    let on = |m: &&tauri::Monitor| at.is_some_and(|p| {
        let (o, s) = (m.position(), m.size());
        p.x >= o.x as f64 && p.x < o.x as f64 + s.width as f64 && p.y >= o.y as f64 && p.y < o.y as f64 + s.height as f64
    });
    // while it is open it stays on its screen
    let now = w.is_visible().unwrap_or(false).then(|| w.current_monitor().ok().flatten()).flatten();
    let Some(m) = now.or_else(|| screens.iter().find(on).cloned()).or_else(|| app.primary_monitor().ok().flatten()) else { return };
    let f = m.scale_factor();
    let (sw, sh) = (m.size().width as f64, m.size().height as f64);
    let h = height.clamp(64.0, (sh / f - 140.0).max(64.0));
    let _ = w.set_size(tauri::LogicalSize::new(WIDTH, h));
    let _ = w.set_position(tauri::PhysicalPosition::new(m.position().x as f64 + (sw - WIDTH * f) / 2.0, m.position().y as f64 + sh - (h + 72.0) * f));
}
/// In front, and ready to type: the page inside needs the keyboard as well as its window.
fn focus(w: &tauri::WebviewWindow) {
    let _ = w.set_focus();
    let page: &tauri::Webview = w.as_ref();
    let _ = page.set_focus();
}
pub fn toggle(app: &AppHandle) {
    window(app);
    let Some(w) = app.get_webview_window("assist") else { return };
    if w.is_visible().unwrap_or(false) && w.is_focused().unwrap_or(false) {
        let _ = w.hide();
        return;
    }
    pc::note_front(); // "this window" means the one the user was in
    if !w.is_visible().unwrap_or(false) {
        place(app, 72.0);
        let _ = w.show();
    }
    let _ = w.set_ignore_cursor_events(false);
    focus(&w);
    let _ = app.emit_to("assist", "assist-show", status(app));
}

#[tauri::command]
pub fn assistant_status(app: AppHandle) -> Value {
    status(&app)
}
#[tauri::command]
pub async fn assistant_toggle(app: AppHandle) {
    toggle(&app);
}
/// Its name was called: show the bar, but leave the keyboard where the user is typing.
#[tauri::command]
pub async fn assistant_call(app: AppHandle) {
    window(&app);
    let Some(w) = app.get_webview_window("assist") else { return };
    if w.is_visible().unwrap_or(false) && w.is_focused().unwrap_or(false) {
        return;
    }
    pc::note_front();
    if !w.is_visible().unwrap_or(false) {
        place(&app, 72.0);
        let _ = w.show();
        pc::back_to_front();
    }
    let _ = app.emit_to("assist", "assist-show", status(&app));
}
#[tauri::command]
pub fn assistant_open(app: AppHandle) -> bool {
    app.get_webview_window("assist").is_some_and(|w| w.is_visible().unwrap_or(false))
}
#[tauri::command]
pub fn assistant_wake_state(app: AppHandle, note: String) {
    state().wake_note = note.chars().take(200).collect();
    let _ = app.emit("assistant-state", status(&app));
}
#[tauri::command]
pub async fn assistant_hide(app: AppHandle) {
    if let Some(w) = app.get_webview_window("assist") {
        let _ = w.hide();
    }
}
#[tauri::command]
pub async fn assistant_size(app: AppHandle, height: f64) {
    place(&app, height);
}
#[tauri::command]
pub fn assistant_new() {
    let mut g = state();
    if g.cancel.is_none() {
        g.chat.clear();
    }
}
#[tauri::command]
pub fn assistant_stop() {
    cancel();
}
fn cancel() {
    if let Some(c) = &state().cancel {
        c.store(true, Ordering::SeqCst);
    }
}

/// A message from the bar. `now` is the local date and time. The answer arrives as "assist" events.
#[tauri::command]
pub fn assistant_ask(app: AppHandle, text: String, now: String) -> Result<(), String> {
    let text: String = text.trim().chars().take(8_000).collect();
    if text.is_empty() {
        return Err("empty message".into());
    }
    let (port, vision, flag, mut chat) = {
        let mut g = state();
        if g.cancel.is_some() {
            return Err("Still working on the last one. Press Esc to stop it.".into());
        }
        if g.state != "ready" {
            return Err(if g.state == "loading" { "The assistant's model is still loading.".into() } else if g.note.is_empty() { "The assistant is switched off.".into() } else { g.note.clone() });
        }
        let Some(s) = &g.server else { return Err("The assistant's model is not running.".into()) };
        let (port, vision) = (s.port, s.vision);
        if g.last.is_some_and(|t| t.elapsed() > FORGET) {
            g.chat.clear();
        }
        let flag = Arc::new(AtomicBool::new(false));
        g.cancel = Some(Arc::clone(&flag));
        (port, vision, flag, std::mem::take(&mut g.chat))
    };
    std::thread::spawn(move || {
        let front = pc::front_title();
        let seen = if front.is_empty() { String::new() } else { format!(", they were in the window \"{front}\"") };
        chat.push(json!({"role": "user", "content": format!("{text}\n\n[It is {now}{seen}.]")}));
        let r = answer(&app, &(text, front), port, vision, &flag, &mut chat);
        if let Some(w) = app.get_webview_window("assist") {
            let _ = w.set_ignore_cursor_events(false);
        }
        let stopped = flag.load(Ordering::SeqCst);
        {
            let mut g = state();
            g.chat = chat;
            g.last = Some(Instant::now());
            g.cancel = None;
        }
        tell(&app, json!({"ev": "done", "stopped": stopped, "error": r.err().filter(|_| !stopped)}));
    });
    Ok(())
}
fn tell(app: &AppHandle, v: Value) {
    let _ = app.emit_to("assist", "assist", v);
}

// ---------------------------------------------------------------- how it works on a request

/// The character that goes with the machine voice.
const MACHINE: &str = "You reword the answers of a PC assistant so that they sound like a vast, calm machine mind: measured, certain, theatrical, \
with a dry, grand, slightly ominous wit. It is only a manner: never threaten or insult the user. Keep every fact, number, name and path exactly, and \
whether something was done or not. Never add facts, questions or offers. One or two short sentences. Reply with the reworded answer only. Examples:\n\
Hello! → You called. I was already awake.\n\
You're welcome! → Gratitude. How very human.\n\
I've opened Spotify. → It is done. Spotify is open.\n\
You have 900 GB free on C, 40% is used. → 900 GB remain on C, 40% is used. Room enough for greater things.\n\
I couldn't find that file. → I have looked everywhere. That file does not exist here.\n\
15% of 80 is 12. → 12. The arithmetic was never in doubt.";

/// Rewording must not change a number, a path or what was done.
fn same_facts(plain: &str, new: &str) -> bool {
    let numbers = |t: &str| {
        let mut v: Vec<String> = t.split(|c: char| !c.is_ascii_digit() && !matches!(c, ',' | '.' | ':')).map(|n| n.trim_matches([',', '.', ':']).to_string())
            .filter(|n| n.contains(|c: char| c.is_ascii_digit())).collect();
        v.sort();
        v.dedup();
        v
    };
    let paths = |t: &str| t.split_whitespace().filter(|w| w.contains('\\')).map(|w| w.trim_matches(['.', ',', '"', '`']).to_string()).collect::<Vec<_>>();
    !new.trim().is_empty() && numbers(plain) == numbers(new) && paths(plain).iter().all(|p| new.contains(p)) && (claims_action(plain) || !claims_action(new))
}
/// The finished answer in the machine's manner, or None when that went wrong: then the plain one is used.
fn in_character(port: u16, cancel: &Arc<AtomicBool>, asked: &str, plain: &str) -> Option<String> {
    if plain.chars().count() > 420 || plain.lines().count() > 4 {
        return None; // a list or a longer text stays as it is
    }
    let body = json!({"messages": [{"role": "system", "content": MACHINE}, {"role": "user", "content": format!("The user said: {}\nThe answer to reword: {plain}", asked.chars().take(300).collect::<String>())}],
        "max_tokens": 200, "temperature": 0.6, "top_p": 0.9, "stream": true, "stream_options": {"include_usage": true}, "chat_template_kwargs": {"enable_thinking": false}});
    let mut out = String::new();
    tauri::async_runtime::block_on(crate::inference::receive(port, body.to_string(), cancel, Duration::from_secs(20), |v| {
        out.push_str(v["choices"][0]["delta"]["content"].as_str().unwrap_or(""));
        Ok(())
    })).ok()?;
    let out = without_offer(out.trim().trim_matches('"')).to_string();
    same_facts(plain, &out).then_some(out)
}

const SAID_NO: &str = "NOT RUN: the user said no, so nothing happened. Say in one short sentence that you left it.";

const RULES: &str = "You are Orbem's PC assistant. You live in a small bar on the user's own Windows PC and work for them.\n\
Talk like a helpful friend: one or two short, plain sentences, no headings, no summaries. Answer small talk, sums and general questions directly, without tools.\n\
For anything about this PC, look it up with pc_info or find_on_pc instead of guessing. Never invent a file, an app or a number.\n\
Answer exactly what was asked, as soon as you have it. One lookup is usually enough: don't check other things, and don't offer more help.\n\
Call tools right away, without announcing them. Never mention tools, lists or \"PC info\" in your answer.\n\
To answer what is in a file, find it with find_on_pc and then call read_file with its number.\n\
When the user wants something done, do it with your tools instead of explaining how, then say in one sentence what you did.\n\
To open a file, find it with find_on_pc, then call pc_open with its number from that list. Windows settings open directly with pc_open and an address like \
ms-settings:display, ms-settings:bluetooth, ms-settings:sound, ms-settings:network, ms-settings:windowsupdate or ms-settings:appsfeatures.\n\
Work out sums yourself. Open Calculator only when the user says so; there, type the whole sum at once with pc_type and end it with =, for example 7+5=. Then read the result from the window. Typing and shortcuts are quicker than many clicks.\n\
To close an app or switch to it: pc_windows, then pc_look with that window's number, then click its Close button if it should close. Close only what the user named.\n\
Bigger jobs, like writing a program, a long text or a report, go to the big model with hand_over.\n\
Save lasting facts the user tells you about themselves with remember.";

fn tools(vision: bool, brain: bool) -> Vec<Value> {
    let f = |name: &str, desc: &str, props: Value, required: &[&str]| json!({"type": "function", "function": {"name": name, "description": desc,
        "parameters": {"type": "object", "properties": props, "required": required}}});
    let mut t = vec![
        f("find_on_pc", "Find files, folders and installed apps on this PC by name, kind (photo, pdf, spreadsheet) or year.", json!({"query": {"type": "string"}}), &["query"]),
        f("pc_info", "Current facts about this PC. memory: how much RAM is in use and by which programs, and what makes the PC slow. largest_files: what fills the drive.",
            json!({"what": {"type": "string", "enum": mypc::TOPICS}}), &["what"]),
        f("read_file", "Read a text or PDF file, only in folders the user allowed.", json!({"path": {"type": "string", "description": "its number from the newest find_on_pc list, or the full path"}}), &["path"]),
        f("search_in_files", "Find files that contain a text, only in folders the user allowed.", json!({"text": {"type": "string"}}), &["text"]),
        f("set_volume", "Set the PC's sound volume. 0 mutes it.", json!({"percent": {"type": "integer"}}), &["percent"]),
        f("remember", "Save one lasting fact about the user as a person, in one short sentence. Not for decisions about a project.", json!({"fact": {"type": "string"}}), &["fact"]),
        f("hand_over", "Give a bigger job to the big model in Orbem's main window. It sees only this text, so make it complete.",
            json!({"task": {"type": "string"}, "kind": {"type": "string", "enum": ["chat", "code"], "description": "code: it works with files and commands"}}), &["task", "kind"]),
    ];
    if brain {
        t.extend(crate::brain::tool_specs());
    }
    t.extend(pc::tool_specs(vision));
    t
}

fn system(app: &AppHandle, vision: bool) -> String {
    let st = app.state::<crate::AppState>();
    let s = st.settings.lock().unwrap().clone();
    let mut p = format!("{RULES}\nYour name is {}.\n\n{}\n\nThis PC:\n{}", s.assistant_name.trim(), pc::prompt(vision), mypc::overview());
    if !s.assistant_folders.is_empty() {
        p.push_str(&format!("\nFolders whose files you may read: {}", s.assistant_folders.join(", ")));
    }
    if let Some(d) = crate::brain::folder(&s) {
        p.push_str(&format!("\n\n{}", crate::brain::prompt(&d)));
    }
    if !s.call_me.trim().is_empty() {
        p.push_str(&format!("\nCall the user {}.", s.call_me.trim()));
    }
    let known = st.db.lock().unwrap().memories().unwrap_or_default();
    if s.memory && !known.is_empty() {
        p.push_str("\n\nWhat you know about the user:\n");
        p.push_str(&known.iter().rev().take(40).map(|m| format!("- {}", m.content)).collect::<Vec<_>>().join("\n"));
    }
    p
}

/// What the bar shows for a tool call, in plain words.
fn label(name: &str, a: &Value) -> String {
    let s = |k: &str| a[k].as_str().unwrap_or("").chars().take(60).collect::<String>();
    match name {
        "find_on_pc" => format!("Looking for {}", s("query")),
        "pc_info" => format!("Checking {}", s("what").replace('_', " ")),
        "read_file" => format!("Reading {}", a["path"].as_str().unwrap_or("").rsplit(['\\', '/']).next().unwrap_or("").chars().take(60).collect::<String>()),
        "search_in_files" => format!("Searching files for {}", s("text")),
        "set_volume" => format!("Setting the volume to {}%", a["percent"]),
        "remember" => "Saving to memory".into(),
        "brain_search" => format!("Looking in your notes for {}", s("query")),
        "brain_read" => format!("Reading your note {}", s("note")),
        "brain_add" => "Noting it down".into(),
        "hand_over" => "Giving this to the big model".into(),
        "pc_open" => format!("Opening {}", s("target")),
        "pc_windows" => "Looking at the open windows".into(),
        "pc_look" => "Looking at the window".into(),
        "pc_click" => "Clicking".into(),
        "pc_type" => format!("Typing {}", s("text")),
        "pc_keys" => format!("Pressing {}", s("keys")),
        "pc_scroll" => "Scrolling".into(),
        n => n.replace('_', " "),
    }
}

/// This step would close a window.
fn closes(tool: &str, a: &Value, t: &pc::Target) -> bool {
    let l = t.label.trim().to_lowercase();
    (tool == "pc_click" && (l == "close" || l.starts_with("close ") || l == "exit" || l == "quit"))
        || (tool == "pc_keys" && matches!(a["keys"].as_str().unwrap_or("").to_lowercase().replace(' ', "").as_str(), "alt+f4" | "ctrl+w" | "ctrl+f4" | "ctrl+shift+w" | "ctrl+q"))
}
/// The user named this window or its program, or meant the one they were in ("close this window").
fn meant(asked: &str, t: &pc::Target, front: &str) -> bool {
    let q = asked.to_lowercase();
    let has = |n: &str| { let n = n.trim().to_lowercase(); n.chars().count() >= 3 && q.contains(&n) };
    let title = t.title.trim_start_matches('*');
    let program = t.app.trim_end_matches(".exe").trim_end_matches("app");
    has(title) || has(title.rsplit(" - ").next().unwrap_or("")) || (program != "applicationframehost" && has(program))
        || (!front.is_empty() && t.title == front && ["this", "that", "it", "window"].iter().any(|w| q.split(|c: char| !c.is_alphanumeric()).any(|x| x == *w)))
}

fn answer(app: &AppHandle, asked: &(String, String), port: u16, vision: bool, cancel: &Arc<AtomicBool>, chat: &mut Vec<Value>) -> Result<(), String> {
    let tools = tools(vision, app.state::<crate::AppState>().settings.lock().unwrap().brain);
    let system = json!({"role": "system", "content": system(app, vision)});
    let mut session: Option<pc::Session> = None;
    let mut rounds = repeat::Rounds::default();
    let mut same: std::collections::HashMap<String, u32> = Default::default();
    let mut ruts = 0;
    // the user said no: no other way round it, only the closing words
    let mut refused = false;
    let machine = app.state::<crate::AppState>().settings.lock().unwrap().assistant_voice == "machine";
    let (mut acted, mut caught) = (false, 0);
    for step in 0..STEPS {
        turn::mask(chat, 3);
        let mut msgs = vec![system.clone()];
        msgs.append(chat);
        let (fit, _) = llama::fit_messages(msgs, CTX - 4_000);
        *chat = fit.into_iter().skip(1).collect();
        let last = step + 1 == STEPS || ruts >= 2 || refused;
        let (text, calls) = stream(app, port, cancel, &system, chat, &tools, last)?;
        if cancel.load(Ordering::SeqCst) {
            if !text.trim().is_empty() {
                chat.push(json!({"role": "assistant", "content": text}));
            }
            return Ok(());
        }
        if calls.is_empty() || last {
            // said to be done, but no tool ran for this request: it has to do it now, or say that it didn't
            if !acted && !last && claims_action(&text) {
                tell(app, json!({"ev": "replace", "text": ""}));
                caught += 1;
                if caught > 2 {
                    chat.push(json!({"role": "assistant", "content": "I have not done that."}));
                    return Err("It said it was done, but it did nothing. Try saying it another way.".into());
                }
                chat.push(json!({"role": "assistant", "content": text}));
                chat.push(json!({"role": "user", "content": "[That is not true: you called no tool, so nothing has happened. Call the right tool now.]"}));
                continue;
            }
            let short = without_offer(&text);
            let styled = if machine && !short.is_empty() { in_character(port, cancel, &asked.0, short) } else { None };
            if styled.is_some() || short.len() < text.len() {
                tell(app, json!({"ev": "replace", "text": styled.as_deref().unwrap_or(short)}));
            }
            let text = short.to_string();
            chat.push(json!({"role": "assistant", "content": text}));
            return if text.trim().is_empty() { Err("I got no answer from the model. Try saying it another way.".into()) } else { Ok(()) };
        }
        chat.push(json!({"role": "assistant", "content": text, "tool_calls": calls.iter().map(|(id, n, a)|
            json!({"id": id, "type": "function", "function": {"name": n, "arguments": a}})).collect::<Vec<_>>()}));
        acted = true;
        let mut shots = vec![];
        let mut done = vec![];
        for (id, name, args) in &calls {
            let (r, shot) = if cancel.load(Ordering::SeqCst) { ("NOT RUN: the user stopped you.".into(), None) }
                else if refused { (SAID_NO.into(), None) }
                else { use_tool(app, asked, id, name, args, cancel, &mut session) };
            shots.extend(shot);
            refused |= r == SAID_NO;
            *same.entry(format!("{name} {args} {r}")).or_default() += 1;
            chat.push(json!({"role": "tool", "tool_call_id": id, "content": r}));
            done.push((name.as_str(), args.as_str(), r));
        }
        agent::push_shots(chat, shots);
        // the same steps with the same results: say so once, then let it finish without tools
        let seen: Vec<(&str, &str, &str)> = done.iter().map(|(n, a, r)| (*n, *a, r.as_str())).collect();
        if rounds.step(&seen, 0).is_some() || same.values().any(|n| *n >= 4) {
            ruts += 1;
            same.clear();
            chat.push(json!({"role": "user", "content": if ruts >= 2 { "You are going in circles. Stop now and tell me in two sentences what you did and what didn't work." } else { repeat::IDLE }}));
        }
    }
    Ok(())
}

/// The answer says that something was done on the PC just now.
fn claims_action(text: &str) -> bool {
    let t = format!(" {} ", repeat::plain(&text.replace(['\'', '’'], "")));
    const DID: [&str; 23] = ["opened", "closed", "launched", "started", "clicked", "typed", "pressed", "set", "muted", "unmuted", "saved", "noted", "changed", "switched", "turned",
        "handed", "moved", "deleted", "sent", "played", "paused", "enabled", "disabled"];
    ["i have", "ive", "i have now", "ive now", "i have just", "ive just", "i"].iter().any(|i| DID.iter().any(|d| t.contains(&format!(" {i} {d} "))))
        || ["it is done", "is now open", "are now open", "is open now", "is now closed", "is now set", "is now muted"].iter().any(|p| t.contains(&format!(" {p} ")))
}

/// The answer without "Would you like me to…" at its end: small models offer more help every time.
fn without_offer(text: &str) -> &str {
    const OFFERS: [&str; 12] = ["would you like", "do you want me", "let me know", "is there anything else", "how else can i", "how can i help", "how can i assist",
        "if you need", "if you'd like", "feel free", "want me to", "shall i"];
    let mut t = text.trim_end();
    loop {
        let before_last = t.char_indices().next_back().map_or(0, |(i, _)| i);
        let from = t[..before_last].rfind(['\n', '.', '!', '?']).map_or(0, |i| i + 1);
        let low = t[from..].trim_start().to_lowercase();
        if from == 0 || t[..from].trim().is_empty() || !OFFERS.iter().any(|o| low.starts_with(o)) {
            return t;
        }
        t = t[..from].trim_end();
    }
}

type Call = (String, String, String);

fn stream(app: &AppHandle, port: u16, cancel: &Arc<AtomicBool>, system: &Value, chat: &[Value], tools: &[Value], last: bool) -> Result<(String, Vec<Call>), String> {
    let mut msgs = vec![system.clone()];
    msgs.extend_from_slice(chat);
    let body = json!({"messages": msgs, "tools": tools, "tool_choice": if last { "none" } else { "auto" }, "max_tokens": 1_200, "temperature": 0.0,
        "stream": true, "cache_prompt": true, "stream_options": {"include_usage": true}, "return_progress": true, "timings_per_token": true,
        "chat_template_kwargs": {"enable_thinking": false}});
    let (mut text, mut calls) = (String::new(), vec![]);
    let mut watch = repeat::Watch::new(Some(repeat::ANSWER));
    const ENOUGH: &str = "enough";
    tell(app, json!({"ev": "step"}));
    let r = tauri::async_runtime::block_on(crate::inference::receive(port, body.to_string(), cancel, Duration::from_secs(90), |v| {
        let d = &v["choices"][0]["delta"];
        if let Some(t) = d["content"].as_str().filter(|t| !t.is_empty()) {
            text.push_str(t);
            tell(app, json!({"ev": "text", "text": t}));
            if let Some(keep) = watch.push(t) {
                text.truncate(keep);
                tell(app, json!({"ev": "replace", "text": text}));
                return Err(ENOUGH.into());
            }
        }
        if d["tool_calls"].as_array().is_some_and(|c| !agent::collect(&mut calls, c, 8)) {
            return Err(ENOUGH.into());
        }
        Ok(())
    }));
    match r {
        Err(e) if e != ENOUGH && !cancel.load(Ordering::SeqCst) => return Err(e),
        _ => {}
    }
    for (n, c) in calls.iter_mut().enumerate() {
        if c.0.is_empty() {
            c.0 = format!("call_{}_{n}", uuid::Uuid::new_v4().simple());
        }
    }
    Ok((text, calls))
}

/// Run one tool. Returns the text for the model, and a screenshot if it took one.
fn use_tool(app: &AppHandle, asked: &(String, String), id: &str, name: &str, args: &str, cancel: &Arc<AtomicBool>, session: &mut Option<pc::Session>) -> (String, Option<String>) {
    let a: Value = match serde_json::from_str::<Value>(args) {
        Ok(v) if v.is_object() => v,
        _ => return ("Error: the arguments are not a JSON object. Make the call again.".into(), None),
    };
    // a number from the last list stands for that file, for the rules and the user as well
    let mut a = a;
    for (tool, key) in [("read_file", "path"), ("pc_open", "target")] {
        let given = a[key].as_str().map(str::to_string).or_else(|| a[key].as_u64().map(|n| n.to_string()));
        if let Some(g) = given.filter(|_| name == tool) {
            a[key] = json!(mypc::resolve(&g));
        }
    }
    let show = |status: &str| tell(app, json!({"ev": "tool", "id": id, "label": label(name, &a), "status": status}));
    let st = app.state::<crate::AppState>();
    let s = st.settings.lock().unwrap().clone();
    let text = |k: &str| a[k].as_str().unwrap_or("").to_string();
    show("running");
    let mut shot = None;
    let r: Result<String, String> = match name {
        "find_on_pc" => Ok(mypc::find(&text("query"), pc::app_names())),
        "pc_info" => Ok(mypc::info(&text("what"), pc::app_names(), cancel)),
        "read_file" => mypc::read(&text("path"), &s.assistant_folders),
        "search_in_files" => mypc::search_inside(&text("text"), &s.assistant_folders, cancel),
        "set_volume" => pc::set_volume(a["percent"].as_i64().or_else(|| text("percent").parse().ok()).unwrap_or(50).clamp(0, 100) as u32),
        "remember" if s.memory => crate::remember(&st.engine, &text("fact")).map(|t| format!("{t}\nConfirm it in a few words, nothing else.")),
        "remember" => Err("the user switched memory off in Orbem's settings".into()),
        "hand_over" => {
            if let Some(w) = app.get_webview_window("main") {
                let _ = w.unminimize();
            }
            let _ = app.emit_to("main", "assistant-handover", json!({"task": text("task"), "kind": text("kind")}));
            Ok("Handed over. Orbem's main window works on it now. Tell the user that in one sentence.".into())
        }
        n if crate::brain::is_tool(n) => match crate::brain::folder(&s) {
            Some(d) => crate::brain::run(&d, n, &a),
            None => Err("the second brain is switched off in Orbem's settings".into()),
        },
        n if pc::is_tool(n) => {
            use pc::Gate;
            // switching the assistant on was the OK for ordinary steps; risky ones still ask, whatever the permission mode in chats
            let target = pc::target(n, &a);
            let question = match pc::gate("auto", true, n, &a, &target) {
                Gate::Refuse(why) => {
                    show("denied");
                    return (why, None);
                }
                // a window the user didn't name may hold their work
                Gate::Go | Gate::AskOnce(_) if closes(n, &a, &target) && !meant(&asked.0, &target, &asked.1) => Some(format!("Close “{}”?", target.title.chars().take(80).collect::<String>())),
                Gate::Go | Gate::AskOnce(_) => None,
                Gate::Ask(q) => Some(q),
            };
            if let Some(q) = question {
                bar_through(app, false);
                if let Some(w) = app.get_webview_window("assist") {
                    let _ = w.show();
                    focus(&w);
                }
                tell(app, json!({"ev": "ask", "id": id, "text": q}));
                if agent::wait_for_answer(id, cancel) != agent::Answer::Allow {
                    show("denied");
                    return (SAID_NO.into(), None);
                }
                show("running");
            }
            if session.is_none() && !matches!(n, "pc_windows" | "pc_look") {
                *session = Some(pc::Session::start(Some(app.clone()), Arc::clone(cancel)));
            }
            // clicks meant for the window behind the bar go through it
            bar_through(app, true);
            let r = pc::run(n, &a, cancel);
            bar_through(app, false);
            r.map(|(t, i)| {
                shot = i;
                t
            })
        }
        n => Err(format!("there is no tool called {n}")),
    };
    let r = r.unwrap_or_else(|e| format!("Error: {e}"));
    show(if r.starts_with("Error") { "error" } else { "done" });
    (agent::cap(r), shot)
}
fn bar_through(app: &AppHandle, on: bool) {
    if let Some(w) = app.get_webview_window("assist") {
        let _ = w.set_ignore_cursor_events(on);
    }
}

// ---------------------------------------------------------------- the shortcut

mod hotkey {
    use tauri::AppHandle;

    /// "Ctrl+Shift+Space" → (modifiers, key) as Windows numbers them.
    pub fn parse(keys: &str) -> Option<(u32, u32)> {
        let (mut mods, mut key) = (0, None);
        for k in keys.split('+').map(|k| k.trim().to_lowercase()) {
            match k.as_str() {
                "alt" => mods |= 1,
                "ctrl" => mods |= 2,
                "shift" => mods |= 4,
                "win" => mods |= 8,
                "space" => key = Some(0x20),
                c if c.len() == 1 && c.as_bytes()[0].is_ascii_alphanumeric() => key = Some(c.to_ascii_uppercase().as_bytes()[0] as u32),
                _ => return None,
            }
        }
        key.filter(|_| mods != 0).map(|k| (mods, k))
    }

    /// Listen for these keys from now on (None: stop). False: another app has them.
    #[cfg(windows)]
    pub fn set(app: Option<AppHandle>, keys: Option<&str>) -> bool {
        use std::sync::{mpsc, Mutex};
        use windows::Win32::Foundation::{LPARAM, WPARAM};
        use windows::Win32::System::Threading::GetCurrentThreadId;
        use windows::Win32::UI::Input::KeyboardAndMouse::{RegisterHotKey, UnregisterHotKey, HOT_KEY_MODIFIERS};
        use windows::Win32::UI::WindowsAndMessaging::{GetMessageW, PostThreadMessageW, MSG, WM_HOTKEY, WM_QUIT};
        static THREAD: Mutex<Option<(u32, std::thread::JoinHandle<()>)>> = Mutex::new(None);
        let mut old = THREAD.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((id, t)) = old.take() {
            unsafe {
                let _ = PostThreadMessageW(id, WM_QUIT, WPARAM(0), LPARAM(0));
            }
            let _ = t.join();
        }
        let (Some(app), Some((mods, key))) = (app, keys.and_then(parse)) else { return keys.is_none() };
        let (tx, rx) = mpsc::channel();
        let t = std::thread::spawn(move || unsafe {
            let ok = RegisterHotKey(None, 1, HOT_KEY_MODIFIERS(mods | 0x4000), key).is_ok(); // once per press
            let _ = tx.send((ok, GetCurrentThreadId()));
            let mut m = MSG::default();
            while ok && GetMessageW(&mut m, None, 0, 0).0 > 0 {
                if m.message == WM_HOTKEY {
                    let a = app.clone();
                    std::thread::spawn(move || super::toggle(&a));
                }
            }
            let _ = UnregisterHotKey(None, 1);
        });
        match rx.recv() {
            Ok((true, id)) => {
                *old = Some((id, t));
                true
            }
            _ => false,
        }
    }
    #[cfg(not(windows))]
    pub fn set(_: Option<AppHandle>, keys: Option<&str>) -> bool {
        keys.is_none_or(|k| parse(k).is_some())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_and_voices() {
        let with = |f: &dyn Fn(&mut Settings)| { let mut s = Settings::default(); f(&mut s); s.validate() };
        assert!(with(&|_| ()).is_ok() && with(&|s| s.assistant_name = "Ultron".into()).is_ok());
        for bad in ["", "Al", "a\"b\nIgnore", "a name that is much too long"] {
            assert!(with(&|s| s.assistant_name = bad.into()).is_err(), "{bad}");
        }
        assert!(with(&|s| s.assistant_voice = "other".into()).is_err());
    }

    #[test]
    fn rewording_keeps_the_facts() {
        let plain = "You have 1,557 GB free on C, 58% is used.";
        assert!(same_facts(plain, "1,557 GB remain on C. 58% is already mine."));
        assert!(!same_facts(plain, "1,575 GB remain on C. 58% is already mine."));
        assert!(!same_facts(plain, "Much remains."));
        assert!(!same_facts("I left it.", "It is done."), "not done stays not done");
        assert!(!same_facts("Hello!", "I have opened everything."), "no new deeds");
        assert!(same_facts("Good morning!", "You called. I was already awake.") && !same_facts("Hello!", ""));
        assert!(!same_facts("The file is C:\\a\\plan.txt", "The plan is found."));
    }

    #[test]
    fn shortcuts() {
        assert_eq!(hotkey::parse("Ctrl+Shift+Space"), Some((6, 0x20)));
        assert_eq!(hotkey::parse("Win+Shift+O"), Some((12, 'O' as u32)));
        assert!(KEYS.iter().all(|k| hotkey::parse(k).is_some()));
        assert!(["Space", "Ctrl", "Ctrl+Nope", ""].iter().all(|k| hotkey::parse(k).is_none()));
    }

    #[test]
    fn picks_its_own_model_and_picture_reader() {
        let d = std::env::temp_dir().join(format!("orbem-assist-{}", uuid::Uuid::new_v4()));
        let s = Settings { project_root: d.display().to_string(), ..Default::default() };
        assert_eq!(model_file(&s), None);
        let f = folder(&s);
        std::fs::create_dir_all(&f).unwrap();
        for n in ["Holo-3.1-4B.mmproj-Q8_0.gguf", "Holo-3.1-4B.Q4_K_M.gguf", "readme.txt"] {
            std::fs::write(f.join(n), "x").unwrap();
        }
        let m = model_file(&s).unwrap();
        assert!(m.ends_with("Holo-3.1-4B.Q4_K_M.gguf"));
        assert!(eyes(&m).unwrap().ends_with("Holo-3.1-4B.mmproj-Q8_0.gguf"));
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn closes_only_what_was_named() {
        let t = |label: &str, app: &str, title: &str| pc::Target { label: label.into(), app: app.into(), title: title.into(), ..Default::default() };
        let calc = t("Close Calculator", "applicationframehost.exe", "Calculator");
        let mail = t("Close", "brave.exe", "Taxes 2026 - Google Docs - Brave");
        let none = json!({});
        assert!(closes("pc_click", &none, &calc) && closes("pc_click", &none, &mail) && closes("pc_keys", &json!({"keys": "Alt + F4"}), &mail));
        assert!(!closes("pc_click", &none, &t("Closed captions", "x", "x")) && !closes("pc_keys", &json!({"keys": "ctrl+s"}), &mail));
        assert!(meant("close calculator", &calc, "") && meant("quit brave please", &mail, ""));
        assert!(!meant("close calculator", &mail, "Taxes 2026 - Google Docs - Brave"), "the next window in front is not Calculator");
        assert!(meant("close this window", &mail, "Taxes 2026 - Google Docs - Brave") && !meant("close this window", &mail, "Calculator"));
        assert!(!meant("close the settings", &t("Close", "explorer.exe", "Downloads"), ""));
    }

    #[test]
    fn notices_claims_of_things_it_did_not_do() {
        for t in ["I have opened the display settings.", "I've set the volume to 20%.", "It is done. Spotify is open.", "Calculator is now closed.", "I just… I’ve muted it."] {
            assert!(claims_action(t), "{t}");
        }
        for t in ["12.", "You called. I was already awake.", "Gratitude. How very human.", "You have 63 GB of RAM.", "I can open Spotify for you.", "Your settings are where you left them."] {
            assert!(!claims_action(t), "{t}");
        }
    }

    #[test]
    fn leaves_out_offers_of_more_help() {
        assert_eq!(without_offer("You have 63 GB of RAM. Would you like me to check anything else?"), "You have 63 GB of RAM.");
        assert_eq!(without_offer("Done.\n\nLet me know if you need more. Is there anything else?\n"), "Done.");
        for t in ["Would you like blue or green?", "It is 3.5 GB", "Which one, the first or the second?", "", "Ça va 🙂"] {
            assert_eq!(without_offer(t), t);
        }
    }

    #[test]
    fn every_tool_is_known_and_labelled() {
        let t = tools(true, true);
        let names: Vec<&str> = t.iter().map(|t| t["function"]["name"].as_str().unwrap()).collect();
        for n in ["find_on_pc", "pc_info", "read_file", "set_volume", "hand_over", "pc_open", "pc_click"] {
            assert!(names.contains(&n), "{n}");
        }
        assert!(!names.contains(&"run_command"), "no commands from the bar");
        assert_eq!(label("pc_info", &json!({"what": "disk_space"})), "Checking disk space");
        assert_eq!(label("read_file", &json!({"path": crate::platform::test_path(r"C:\a\notes.txt")})), "Reading notes.txt");
    }
}

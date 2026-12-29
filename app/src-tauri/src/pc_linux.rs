//! PC control on Linux (X11 desktops). Windows, screenshots and the Esc key come from the X server; buttons
//! and fields from AT-SPI (pc_linux_a11y.py, what screen readers use); xdotool moves the mouse and types.
//! The safety rules are shared with Windows: pc_rules.rs.

pub use crate::pc_rules::*;
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};
use x11rb::connection::Connection;
use x11rb::protocol::xinput::{self, ConnectionExt as _};
use x11rb::protocol::xproto::{Atom, AtomEnum, ConnectionExt as _, ImageFormat, MapState, Window};
use x11rb::protocol::Event;
use x11rb::rust_connection::RustConnection;

const MAX_ELEMENTS: usize = 140;
const MAX_TEXTS: usize = 60;
const A11Y: &str = include_str!("pc_linux_a11y.py");

fn sleep(ms: u64) {
    std::thread::sleep(Duration::from_millis(ms));
}

// ---------------------------------------------------------------- one reply's session: Esc + the bar

fn now_ms() -> u64 {
    static T0: OnceLock<Instant> = OnceLock::new();
    T0.get_or_init(Instant::now).elapsed().as_millis() as u64
}
/// Until when key presses may be our own (so pressing Esc for the model doesn't stop it).
static OWN_INPUT_UNTIL: AtomicU64 = AtomicU64::new(0);

/// While the model uses the PC: Esc anywhere stops the reply, and a bar on screen says so.
pub struct Session {
    end: Arc<AtomicBool>,
    app: Option<tauri::AppHandle>,
}

impl Session {
    pub fn start(app: Option<tauri::AppHandle>, cancel: Arc<AtomicBool>) -> Session {
        let end = Arc::new(AtomicBool::new(false));
        let done = Arc::clone(&end);
        std::thread::spawn(move || {
            let _ = watch_esc(&done, &cancel);
        });
        if let Some(a) = &app {
            show_bar(a);
        }
        Session { end, app }
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        use tauri::Manager;
        self.end.store(true, Ordering::SeqCst);
        if let Some(w) = self.app.as_ref().and_then(|a| a.get_webview_window("pcbar")) {
            let _ = w.close();
        }
    }
}

/// Raw key events reach us whichever window has the focus, and quick taps are never missed.
fn watch_esc(done: &AtomicBool, cancel: &AtomicBool) -> Result<(), Box<dyn std::error::Error>> {
    let (c, screen) = x11rb::connect(None)?;
    let root = c.setup().roots[screen].root;
    let (min, max) = (c.setup().min_keycode, c.setup().max_keycode);
    let map = c.get_keyboard_mapping(min, max - min + 1)?.reply()?;
    let per = map.keysyms_per_keycode as usize;
    let esc: Vec<u32> = map.keysyms.chunks(per).enumerate().filter(|(_, k)| k.contains(&0xff1b)).map(|(i, _)| min as u32 + i as u32).collect();
    c.xinput_xi_query_version(2, 2)?.reply()?;
    c.xinput_xi_select_events(root, &[xinput::EventMask { deviceid: 1, mask: vec![xinput::XIEventMask::RAW_KEY_PRESS] }])?.check()?;
    while !done.load(Ordering::SeqCst) {
        while let Some(e) = c.poll_for_event()? {
            if let Event::XinputRawKeyPress(k) = e {
                if esc.contains(&k.detail) && now_ms() > OWN_INPUT_UNTIL.load(Ordering::SeqCst) {
                    cancel.store(true, Ordering::SeqCst);
                    return Ok(());
                }
            }
        }
        sleep(20);
    }
    Ok(())
}

/// "Orbem is using your PC · Esc to stop": on top, click-through, never focused.
fn show_bar(app: &tauri::AppHandle) {
    use tauri::{Manager, WebviewUrl, WebviewWindowBuilder};
    if app.get_webview_window("pcbar").is_some() {
        return;
    }
    let (w, h) = (360.0, 44.0);
    let x = app.primary_monitor().ok().flatten().map(|m| (m.size().width as f64 / m.scale_factor() - w) / 2.0).unwrap_or(400.0);
    if let Ok(win) = WebviewWindowBuilder::new(app, "pcbar", WebviewUrl::App("pcbar.html".into()))
        .title(BAR_TITLE).inner_size(w, h).position(x, 10.0).decorations(false).transparent(true)
        .always_on_top(true).skip_taskbar(true).focused(false).resizable(false).build() {
        let _ = win.set_ignore_cursor_events(true);
    }
}
const BAR_TITLE: &str = "PC control";

// ---------------------------------------------------------------- windows (X11)

#[derive(Debug, Clone, Copy, Default, PartialEq)]
struct Rect {
    x: i32,
    y: i32,
    w: i32,
    h: i32,
}
impl Rect {
    fn has(&self, p: (i32, i32)) -> bool {
        p.0 >= self.x && p.0 < self.x + self.w && p.1 >= self.y && p.1 < self.y + self.h
    }
    fn within(&self, o: &Rect) -> Rect {
        let (x, y) = (self.x.max(o.x), self.y.max(o.y));
        Rect { x, y, w: (self.x + self.w).min(o.x + o.w) - x, h: (self.y + self.h).min(o.y + o.h) - y }
    }
}

struct X {
    c: RustConnection,
    root: Window,
    screen: Rect,
}

impl X {
    fn open() -> Result<X, String> {
        let (c, n) = x11rb::connect(None).map_err(|e| format!("PC control needs an X11 desktop: {e}"))?;
        let s = &c.setup().roots[n];
        let (root, screen) = (s.root, Rect { x: 0, y: 0, w: s.width_in_pixels as i32, h: s.height_in_pixels as i32 });
        Ok(X { c, root, screen })
    }
    fn atom(&self, name: &str) -> Atom {
        self.c.intern_atom(false, name.as_bytes()).ok().and_then(|r| r.reply().ok()).map_or(0, |r| r.atom)
    }
    fn nums(&self, w: Window, name: &str) -> Vec<u32> {
        self.c.get_property(false, w, self.atom(name), AtomEnum::ANY, 0, 4096).ok().and_then(|r| r.reply().ok())
            .and_then(|r| r.value32().map(|v| v.collect())).unwrap_or_default()
    }
    fn text(&self, w: Window, atom: Atom) -> String {
        self.c.get_property(false, w, atom, AtomEnum::ANY, 0, 1024).ok().and_then(|r| r.reply().ok())
            .map(|r| String::from_utf8_lossy(&r.value).into_owned()).unwrap_or_default()
    }
    fn title(&self, w: Window) -> String {
        let t = self.text(w, self.atom("_NET_WM_NAME"));
        if t.is_empty() { self.text(w, AtomEnum::WM_NAME.into()) } else { t }
    }
    fn pid(&self, w: Window) -> u32 {
        self.nums(w, "_NET_WM_PID").first().copied().unwrap_or(0)
    }
    /// Program file name of a window, lowercase ("firefox"); its window class if that can't be read.
    fn app(&self, w: Window) -> String {
        let pid = self.pid(w);
        let exe = (pid > 0).then(|| std::fs::read_link(format!("/proc/{pid}/exe")).ok()).flatten();
        let name = exe.and_then(|p| p.file_name().map(|n| n.to_string_lossy().trim_end_matches(" (deleted)").to_lowercase()));
        name.unwrap_or_else(|| self.text(w, AtomEnum::WM_CLASS.into()).split('\0').next().unwrap_or("").to_lowercase())
    }
    fn has(&self, w: Window, prop: &str, value: &str) -> bool {
        self.nums(w, prop).contains(&self.atom(value))
    }
    fn exists(&self, w: Window) -> bool {
        w != 0 && self.nums(self.root, "_NET_CLIENT_LIST").contains(&w)
    }
    fn minimized(&self, w: Window) -> bool {
        self.has(w, "_NET_WM_STATE", "_NET_WM_STATE_HIDDEN")
    }
    fn front(&self) -> Window {
        self.nums(self.root, "_NET_ACTIVE_WINDOW").first().copied().unwrap_or(0)
    }
    fn owner(&self, w: Window) -> Window {
        self.nums(w, "WM_TRANSIENT_FOR").first().copied().unwrap_or(0)
    }
    /// The window with its title bar, without client-drawn shadows.
    fn rect(&self, w: Window) -> Rect {
        let Some(g) = self.c.get_geometry(w).ok().and_then(|r| r.reply().ok()) else { return Rect::default() };
        let Some(t) = self.c.translate_coordinates(w, self.root, 0, 0).ok().and_then(|r| r.reply().ok()) else { return Rect::default() };
        let mut r = Rect { x: t.dst_x as i32, y: t.dst_y as i32, w: g.width as i32, h: g.height as i32 };
        let mut grow = |v: Vec<u32>, k: i32| {
            if let [l, rr, tt, b] = v[..] {
                let (l, rr, tt, b) = (l as i32 * k, rr as i32 * k, tt as i32 * k, b as i32 * k);
                r = Rect { x: r.x - l, y: r.y - tt, w: r.w + l + rr, h: r.h + tt + b };
            }
        };
        grow(self.nums(w, "_GTK_FRAME_EXTENTS"), -1);
        grow(self.nums(w, "_NET_FRAME_EXTENTS"), 1);
        r.within(&self.screen)
    }
    fn mapped(&self, w: Window) -> bool {
        self.c.get_window_attributes(w).ok().and_then(|r| r.reply().ok()).is_some_and(|a| a.map_state == MapState::VIEWABLE)
    }
    /// The windows a person would see in the taskbar (Orbem itself left out).
    fn app_windows(&self) -> Vec<Window> {
        self.nums(self.root, "_NET_CLIENT_LIST").into_iter().filter(|&w| {
            !["_NET_WM_WINDOW_TYPE_DESKTOP", "_NET_WM_WINDOW_TYPE_DOCK", "_NET_WM_WINDOW_TYPE_NOTIFICATION"].iter().any(|t| self.has(w, "_NET_WM_WINDOW_TYPE", t))
                && !self.has(w, "_NET_WM_STATE", "_NET_WM_STATE_SKIP_TASKBAR") && !self.title(w).is_empty() && !self.app(w).starts_with("orbem")
        }).collect()
    }
    /// The top window at a screen position (Orbem's click-through bar doesn't count).
    fn at(&self, p: (i32, i32)) -> Window {
        self.nums(self.root, "_NET_CLIENT_LIST_STACKING").into_iter().rev()
            .find(|&w| self.mapped(w) && !self.minimized(w) && self.rect(w).has(p) && !(self.title(w) == BAR_TITLE && self.app(w).starts_with("orbem"))).unwrap_or(0)
    }
    fn activate(&self, w: Window) -> Result<(), String> {
        if !self.exists(w) {
            return Err("that window is closed now. Use pc_windows to see what is open.".into());
        }
        for _ in 0..3 {
            if self.front() == w {
                return Ok(());
            }
            xdotool(&["windowactivate", &w.to_string()])?;
            let t = Instant::now();
            while t.elapsed() < Duration::from_millis(700) {
                if self.front() == w {
                    sleep(60);
                    return Ok(());
                }
                sleep(20);
            }
        }
        Err("could not bring that window to the front".into())
    }
    /// The window as a PNG data: URL, at most 1280 pixels wide.
    fn screenshot(&self, w: Window) -> Result<(String, Rect), String> {
        let r = self.rect(w);
        if r.w < 10 || r.h < 10 {
            return Err("the window is too small to capture".into());
        }
        let img = self.c.get_image(ImageFormat::Z_PIXMAP, self.root, r.x as i16, r.y as i16, r.w as u16, r.h as u16, !0)
            .map_err(|e| e.to_string())?.reply().map_err(|e| format!("could not capture the window: {e}"))?;
        let (sw, sh) = (r.w as usize, r.h as usize);
        if img.data.len() < sw * sh * 4 {
            return Err("this screen's color depth isn't supported".into());
        }
        let k = (1280.0 / sw as f64).min(1000.0 / sh as f64).min(1.0);
        let (tw, th) = (((sw as f64 * k) as usize).max(1), ((sh as f64 * k) as usize).max(1));
        let mut rgb = Vec::with_capacity(tw * th * 3);
        for y in 0..th {
            let (y0, y1) = (y * sh / th, ((y + 1) * sh / th).max(y * sh / th + 1));
            for x in 0..tw {
                let (x0, x1) = (x * sw / tw, ((x + 1) * sw / tw).max(x * sw / tw + 1));
                let (mut sum, mut n) = ([0u32; 3], 0);
                for yy in y0..y1 {
                    for xx in x0..x1 {
                        let i = (yy * sw + xx) * 4;
                        for c in 0..3 {
                            sum[c] += img.data[i + 2 - c] as u32; // BGRX
                        }
                        n += 1;
                    }
                }
                rgb.extend(sum.map(|v| (v / n) as u8));
            }
        }
        let mut out = vec![];
        let mut enc = png::Encoder::new(&mut out, tw as u32, th as u32);
        enc.set_color(png::ColorType::Rgb);
        enc.set_depth(png::BitDepth::Eight);
        enc.write_header().and_then(|mut w| w.write_image_data(&rgb)).map_err(|e| e.to_string())?;
        Ok((format!("data:image/png;base64,{}", crate::b64(&out)), r))
    }
}

// ---------------------------------------------------------------- helpers: a bounded child process

fn output(mut c: Command, secs: u64) -> Result<String, String> {
    let name = c.get_program().to_string_lossy().into_owned();
    let mut child = c.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().map_err(|e| match e.kind() {
        std::io::ErrorKind::NotFound => format!("PC control needs {name}. Install it: sudo apt install xdotool at-spi2-core python3-gi gir1.2-atspi-2.0"),
        _ => format!("{name}: {e}"),
    })?;
    let mut pipe = child.stdout.take().unwrap();
    let reader = std::thread::spawn(move || {
        let mut s = String::new();
        let _ = std::io::Read::read_to_string(&mut pipe, &mut s);
        s
    });
    let t = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(st)) if st.success() => return Ok(reader.join().unwrap_or_default()),
            Ok(Some(_)) => return Err(format!("{name} could not do that")),
            Ok(None) if t.elapsed() < Duration::from_secs(secs) => sleep(5),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return Err("the window did not answer in time. Look again, or try another way.".into());
            }
        }
    }
}
fn xdotool(args: &[&str]) -> Result<(), String> {
    OWN_INPUT_UNTIL.store(now_ms() + 10_000, Ordering::SeqCst);
    let mut c = Command::new("xdotool");
    c.args(args);
    let r = output(c, 10).map(|_| ());
    OWN_INPUT_UNTIL.store(now_ms() + 150, Ordering::SeqCst);
    r
}
/// What pc_linux_a11y.py reads. "nodes" <= 1 means the app publishes nothing about its windows.
fn a11y(args: &[&str]) -> Result<Value, String> {
    let mut c = Command::new("/usr/bin/python3"); // the system Python: it has the AT-SPI bindings
    c.args(["-I", "-c", A11Y]).args(args);
    let v: Value = serde_json::from_str(&output(c, 14)?).map_err(|_| "could not read the window".to_string())?;
    match v["error"].as_str() {
        Some(e) => Err(format!("could not read the window: {e}")),
        None => Ok(v),
    }
}

// ---------------------------------------------------------------- the actions

struct Element {
    rect: Rect,
    label: String,
    password: bool,
}

#[derive(Default)]
struct State {
    win: Window,
    /// windows by number, as last listed
    wins: Vec<Window>,
    elements: Vec<Element>,
    /// screen area of the last screenshot
    shot: Option<Rect>,
    /// the used window's title, program and the window it belongs to, as last seen
    seen: (String, u32, Window),
    /// the used window was closed: nothing is clicked or typed until another one is chosen
    lost: bool,
}

fn state() -> &'static Mutex<State> {
    static S: OnceLock<Mutex<State>> = OnceLock::new();
    S.get_or_init(Default::default)
}

fn clean(s: &str, max: usize) -> String {
    let s = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if s.chars().count() > max { s.chars().take(max).collect::<String>() + "…" } else { s }
}
fn rect_of(v: &Value) -> Rect {
    let n = |i: usize| v[i].as_i64().unwrap_or(0) as i32;
    Rect { x: n(0), y: n(1), w: n(2), h: n(3) }
}

impl State {
    /// The window to use: the chosen one while it is open; a dialog it opened, or the app in front, otherwise.
    fn current(&mut self, x: &X) -> Result<Window, String> {
        let fg = x.front();
        let usable = |w: Window| x.exists(w) && !x.app(w).starts_with("orbem");
        if usable(self.win) {
            if fg != self.win && usable(fg) && (x.owner(fg) == self.win || (x.pid(fg) != 0 && x.pid(fg) == x.pid(self.win))) {
                self.win = fg; // its dialog
            }
            self.lost = false;
            return Ok(self.win);
        }
        if self.lost {
            return Err("the window you were using is closed. If there is more to do, choose one with pc_windows and pc_look, or pc_open.".into());
        }
        if x.app_windows().contains(&fg) {
            self.win = fg;
            return Ok(fg);
        }
        Err("no window chosen yet. Use pc_open, or pc_windows and then pc_look with a window number.".into())
    }

    fn element(&self, n: i64) -> Result<&Element, String> {
        usize::try_from(n - 1).ok().and_then(|i| self.elements.get(i))
            .ok_or_else(|| format!("there is no element {n} in the newest list (1 to {}). Call pc_look.", self.elements.len()))
    }

    fn list_windows(&mut self, x: &X) -> String {
        self.wins = x.app_windows();
        if self.wins.is_empty() {
            return "No app windows are open.".into();
        }
        let mut out = String::from("Open windows:\n");
        for (i, &w) in self.wins.iter().enumerate() {
            out.push_str(&format!("{}. \"{}\" ({}{})\n", i + 1, clean(&x.title(w), 100), x.app(w), if x.minimized(w) { ", minimized" } else { "" }));
        }
        out
    }

    /// The window's content as a numbered list; remembers the elements for click and type.
    fn look(&mut self, x: &X) -> Result<String, String> {
        let win = self.current(x)?;
        self.elements.clear();
        let title = x.title(win);
        self.seen = (title.clone(), x.pid(win), x.owner(win));
        let mut out = format!("Window: \"{title}\" ({})\n", x.app(win));
        let v = match a11y(&["tree", &x.pid(win).to_string(), &title]) {
            Ok(v) => v,
            Err(e) => return Ok(out + &format!("({e})")),
        };
        let area = x.rect(win);
        let (mut lines, mut texts, mut last) = (vec![], 0, String::new());
        for e in v["elements"].as_array().into_iter().flatten() {
            let (kind, name, rect) = (e["kind"].as_str().unwrap_or(""), clean(e["name"].as_str().unwrap_or(""), 90), rect_of(&e["box"]));
            let seen = rect.within(&x.screen);
            if seen.w < 2 || seen.h < 2 {
                continue;
            }
            if kind == "text" {
                let on_window = rect.within(&area);
                if on_window.w > 1 && on_window.h > 1 && name != last && texts < MAX_TEXTS {
                    texts += 1;
                    lines.push(format!("    {name}"));
                    last = name;
                }
                continue;
            }
            if self.elements.len() >= MAX_ELEMENTS {
                break;
            }
            let field = matches!(kind, "field" | "text area" | "dropdown" | "number");
            if name.is_empty() && !field {
                continue;
            }
            let password = e["password"].as_bool() == Some(true);
            let mut line = format!("[{}] {kind} \"{name}\"", self.elements.len() + 1);
            if password {
                line.push_str(" (password: the user must type this)");
            } else if let Some(val) = e["value"].as_str().filter(|t| !t.is_empty() && *t != name) {
                line.push_str(&format!(" = \"{}\"", clean(val, 1_200)));
            }
            for (k, want, note) in [("on", true, " (on)"), ("selected", true, " (selected)"), ("enabled", false, " (disabled)")] {
                if e[k].as_bool() == Some(want) {
                    line.push_str(note);
                }
            }
            lines.push(line);
            last = name.clone();
            self.elements.push(Element { rect, label: name, password });
        }
        if lines.is_empty() {
            out.push_str("(This app doesn't say what is inside its window. If it was open before PC control was first used, closing and reopening it usually helps.)");
        } else {
            out.push_str(&lines.join("\n"));
        }
        if self.elements.len() >= MAX_ELEMENTS {
            out.push_str("\n(more not shown: scroll, or search inside the app)");
        }
        Ok(out)
    }

    /// Screen position of an element, or of x/y (0..1000) in the last screenshot.
    fn point(&self, x: &X, args: &Value) -> Result<(i32, i32), String> {
        if let Some(n) = args["element"].as_i64() {
            let r = self.element(n)?.rect;
            let seen = r.within(&x.rect(self.win));
            let r = if seen.w > 0 && seen.h > 0 { seen } else { r.within(&x.screen) }; // a menu can reach outside its window
            if r.w <= 0 || r.h <= 0 {
                return Err("that element is not visible now. Scroll, then pc_look again.".into());
            }
            return Ok((r.x + r.w / 2, r.y + r.h / 2));
        }
        if let (Some(px), Some(py)) = (args["x"].as_f64(), args["y"].as_f64()) {
            let r = self.shot.ok_or("x and y need a screenshot first: pc_look with screenshot true")?;
            if !(0.0..=1000.0).contains(&px) || !(0.0..=1000.0).contains(&py) {
                return Err("x and y go from 0 to 1000".into());
            }
            return Ok((r.x + (r.w as f64 * px / 1000.0) as i32, r.y + (r.h as f64 * py / 1000.0) as i32));
        }
        Err("give the element's number".into())
    }

    fn target(&mut self, tool: &str, args: &Value) -> Target {
        let mut t = Target::default();
        if tool == "pc_open" {
            t.label = args["target"].as_str().unwrap_or("").trim().to_string();
            return t;
        }
        let Ok(x) = X::open() else { return t };
        let win = match (tool, args["window"].as_u64()) {
            ("pc_look", Some(n)) => self.wins.get((n as usize).wrapping_sub(1)).copied().unwrap_or(0),
            _ => self.current(&x).unwrap_or(0),
        };
        if win == 0 {
            return t;
        }
        t.app = x.app(win);
        t.title = x.title(win);
        let pid = x.pid(win).to_string();
        // what is there right now: windows change between looking and clicking
        let found = match tool {
            "pc_click" => match self.point(&x, args) {
                Ok(p) => a11y(&["at", &pid, &t.title, &p.0.to_string(), &p.1.to_string()]),
                Err(_) => return t, // the action itself reports this
            },
            "pc_type" if args["element"].is_i64() => match self.point(&x, args) {
                Ok(p) => a11y(&["at", &pid, &t.title, &p.0.to_string(), &p.1.to_string()]),
                Err(_) => return t,
            },
            "pc_type" | "pc_keys" => a11y(&["focus", &pid]),
            _ => return t,
        };
        let listed = args["element"].as_i64().and_then(|n| self.element(n).ok());
        match found {
            Ok(v) => {
                t.label = v["element"]["name"].as_str().unwrap_or("").to_string();
                t.password = v["element"]["password"].as_bool() == Some(true);
                t.blind = v["nodes"].as_u64().unwrap_or(0) <= 1;
            }
            Err(_) => t.blind = true,
        }
        if let Some(e) = listed {
            t.password |= e.password;
            // the list and the screen disagree: judge by the riskier name
            if t.label.is_empty() || matches!(gate("bypass", true, "pc_click", args, &Target { label: e.label.clone(), app: t.app.clone(), ..Default::default() }), Gate::Ask(_)) {
                t.label = e.label.clone();
            }
        }
        t
    }

    /// Bring the window to the front and make sure the click lands in it (and never in Orbem).
    fn aim(&mut self, x: &X, args: &Value) -> Result<(i32, i32), String> {
        let win = self.current(x)?;
        x.activate(win)?;
        let p = self.point(x, args)?;
        let at = x.at(p);
        if x.app(at).starts_with("orbem") {
            return Err("Orbem's own window is in the way there.".into());
        }
        if at != win && at != 0 && x.pid(at) != x.pid(win) && x.owner(at) != win && x.rect(win).has(p) {
            return Err(format!("another window (\"{}\") is covering that spot", x.title(at)));
        }
        Ok(p)
    }

    fn focus_field(&mut self, x: &X, args: &Value) -> Result<(), String> {
        if args["element"].is_i64() {
            let p = self.aim(x, args)?;
            click_at(p, false, false)?;
            sleep(150);
        } else {
            let win = self.current(x)?;
            x.activate(win)?;
        }
        // last check, on what really has the focus now
        let secret = a11y(&["focus", &x.pid(self.win).to_string()]).is_ok_and(|v| v["element"]["password"].as_bool() == Some(true));
        if secret { Err("that is a password field: the user must type it".into()) } else { Ok(()) }
    }

    fn after(&mut self, x: &X, done: &str) -> Result<String, String> {
        // let the app react: wait until the window in front stops changing
        let mut last = (0, String::new());
        let t = Instant::now();
        sleep(300);
        while t.elapsed() < Duration::from_millis(1_800) {
            let w = x.front();
            let now = (w, x.title(w));
            if now == last {
                break;
            }
            last = now;
            sleep(250);
        }
        // The window is gone: go on in the one it belonged to, or another one of the same program. Never in whatever
        // is in front now, because that is something the user has open.
        if self.win != 0 && !x.app_windows().contains(&self.win) && !x.exists(self.win) {
            let ((title, pid, owner), fg) = (self.seen.clone(), x.front());
            let same = pid != 0 && x.exists(fg) && x.pid(fg) == pid;
            if (owner == 0 || !x.exists(owner)) && !same {
                self.win = 0;
                self.lost = true;
                self.elements.clear();
                self.shot = None;
                return Ok(format!("{done}\n\nThe window \"{title}\" is closed now."));
            }
            self.win = if owner != 0 && x.exists(owner) { owner } else { fg };
        }
        Ok(match self.look(x) {
            Ok(v) => format!("{done}\n\n{v}"),
            Err(e) => format!("{done} ({e})"),
        })
    }
}

// ---------------------------------------------------------------- mouse and keyboard

fn click_at(p: (i32, i32), right: bool, double: bool) -> Result<(), String> {
    xdotool(&["mousemove", &p.0.to_string(), &p.1.to_string()])?;
    sleep(60);
    let button = if right { "3" } else { "1" };
    if double { xdotool(&["click", "--repeat", "2", "--delay", "80", button]) } else { xdotool(&["click", button]) }
}

fn keysym(k: &str) -> Option<String> {
    Some(match k {
        "ctrl" | "control" => "ctrl",
        "shift" => "shift",
        "alt" => "alt",
        "win" | "windows" | "super" | "meta" => "super",
        "enter" | "return" => "Return",
        "esc" | "escape" => "Escape",
        "tab" => "Tab",
        "space" => "space",
        "backspace" => "BackSpace",
        "delete" | "del" => "Delete",
        "insert" => "Insert",
        "home" => "Home",
        "end" => "End",
        "pageup" | "pgup" => "Prior",
        "pagedown" | "pgdn" => "Next",
        "up" => "Up",
        "down" => "Down",
        "left" => "Left",
        "right" => "Right",
        "plus" => "plus",
        "minus" | "-" => "minus",
        "," => "comma",
        "." => "period",
        "/" => "slash",
        ";" => "semicolon",
        "'" => "apostrophe",
        "=" => "equal",
        "[" => "bracketleft",
        "]" => "bracketright",
        "`" => "grave",
        "\\" => "backslash",
        _ => {
            if let Some(n) = k.strip_prefix('f').and_then(|n| n.parse::<u8>().ok()).filter(|n| (1..=12).contains(n)) {
                return Some(format!("F{n}"));
            }
            let mut c = k.chars();
            return match (c.next(), c.next()) {
                (Some(ch), None) if ch.is_ascii_alphanumeric() => Some(ch.to_string()),
                _ => None,
            };
        }
    }.to_string())
}
fn parse_keys(s: &str) -> Result<Vec<String>, String> {
    let keys: Vec<String> = s.to_lowercase().split('+').map(str::trim).filter(|k| !k.is_empty())
        .map(|k| keysym(k).ok_or_else(|| format!("unknown key \"{k}\""))).collect::<Result<_, _>>()?;
    if keys.is_empty() || keys.len() > 4 { Err("give one shortcut, like ctrl+s".into()) } else { Ok(keys) }
}

/// Type text in small pieces. Stops if the user presses Esc or switches windows.
fn type_text(x: &X, text: &str, win: Window, cancel: &AtomicBool) -> Result<(), String> {
    let chars: Vec<char> = text.replace("\r\n", "\n").chars().collect();
    for (i, part) in chars.chunks(16).enumerate() {
        if cancel.load(Ordering::SeqCst) {
            return Err("stopped by the user".into());
        }
        let fg = x.front();
        if fg != win && (x.pid(fg) == 0 || x.pid(fg) != x.pid(win)) {
            return Err(format!("another window came to the front, so typing stopped after {} characters", i * 16));
        }
        xdotool(&["type", "--delay", "8", "--", &part.iter().collect::<String>()])?;
        sleep(170); // longer than OWN_INPUT_UNTIL's margin, so the user's Esc is always noticed
    }
    Ok(())
}

// ---------------------------------------------------------------- opening things

/// Start an app so that it publishes its buttons and fields, on its own and not as part of Orbem.
fn spawn(program: &str, args: &[String]) -> Result<(), String> {
    let mut c = crate::platform::grouped(program);
    c.args(args).env("GNOME_ACCESSIBILITY", "1").env("QT_LINUX_ACCESSIBILITY_ALWAYS_ON", "1").env("QT_ACCESSIBILITY", "1")
        .stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    if let Some(h) = crate::platform::home() {
        c.current_dir(h);
    }
    let mut child = c.spawn().map_err(|e| format!("could not start {program}: {e}"))?;
    std::thread::spawn(move || child.wait());
    Ok(())
}

/// The command in a .desktop file's Exec line, without its %f-style placeholders.
fn exec_args(exec: &str) -> Vec<String> {
    let (mut out, mut cur, mut quoted, mut any) = (vec![], String::new(), false, false);
    let mut it = exec.chars();
    while let Some(ch) = it.next() {
        match ch {
            '"' => (quoted, any) = (!quoted, true),
            '\\' if quoted => cur.extend(it.next()),
            ' ' if !quoted => {
                if any || !cur.is_empty() {
                    out.push(std::mem::take(&mut cur));
                }
                any = false;
            }
            _ => cur.push(ch),
        }
    }
    if any || !cur.is_empty() {
        out.push(cur);
    }
    out.retain(|a| !(a.len() == 2 && a.starts_with('%')));
    out
}
/// (name, Exec) of an app a person could start from the menu.
fn desktop_entry(text: &str) -> Option<(String, String)> {
    let main = text.split("\n[").find(|s| s.trim_start().trim_start_matches('[').starts_with("Desktop Entry]"))?;
    let get = |k: &str| main.lines().find_map(|l| l.split_once('=').filter(|(a, _)| a.trim() == k).map(|(_, v)| v.trim().to_string()));
    let yes = |k: &str| get(k).is_some_and(|v| v == "true");
    if get("Type").as_deref() != Some("Application") || yes("NoDisplay") || yes("Hidden") || yes("Terminal") {
        return None;
    }
    Some((get("Name")?, get("Exec")?))
}
fn apps() -> Vec<(String, String)> {
    let mut dirs: Vec<PathBuf> = crate::platform::home().map(|h| PathBuf::from(h).join(".local/share")).into_iter().collect();
    dirs.extend(["/usr/local/share", "/usr/share", "/var/lib/flatpak/exports/share", "/var/lib/snapd/desktop"].map(PathBuf::from));
    let mut v: Vec<(String, String)> = dirs.iter().filter_map(|d| std::fs::read_dir(d.join("applications")).ok()).flatten().flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x == "desktop"))
        .filter_map(|e| desktop_entry(&std::fs::read_to_string(e.path()).ok()?)).collect();
    v.retain(|(n, _)| n != "Orbem");
    v
}
/// The best match for a name: the app's name or its program; exact, then starting with it, then containing it.
fn find_app<'a>(apps: &'a [(String, String)], name: &str) -> Option<&'a (String, String)> {
    let q = name.trim().to_lowercase();
    if q.is_empty() {
        return None;
    }
    let prog = |e: &str| exec_args(e).first().and_then(|p| Path::new(p).file_name().map(|f| f.to_string_lossy().to_lowercase())).unwrap_or_default();
    let shortest = |f: &dyn Fn(&str) -> bool| apps.iter().filter(|(n, _)| f(&n.to_lowercase())).min_by_key(|(n, _)| n.len());
    shortest(&|n| n == q).or_else(|| apps.iter().find(|(_, e)| prog(e) == q)).or_else(|| shortest(&|n| n.starts_with(&q)))
        .or_else(|| shortest(&|n| n.contains(&q))).or_else(|| shortest(&|n| n.len() > 3 && q.contains(n)))
}

fn open(target: &str) -> Result<String, String> {
    let t = target.trim().trim_matches('"');
    let low = t.to_lowercase();
    let site = |u: &str| -> Result<String, String> {
        // straight to the browser: xdg-open can hand it to one that hides its content from us
        match find_app(&apps(), "firefox").map(|(_, e)| exec_args(e)).filter(|a| !a.is_empty()) {
            Some(a) => spawn(&a[0], &[&a[1..], &[u.to_string()]].concat())?,
            None => spawn("xdg-open", &[u.to_string()])?,
        }
        Ok(u.to_string())
    };
    if low.starts_with("https://") || low.starts_with("http://") {
        return site(t);
    }
    if t.starts_with('/') || t.starts_with("~/") {
        let p = match (t.strip_prefix("~/"), crate::platform::home()) {
            (Some(rest), Some(h)) => PathBuf::from(h).join(rest),
            _ => PathBuf::from(t),
        };
        if !p.exists() {
            return Err(format!("{t} does not exist"));
        }
        spawn("xdg-open", &[p.display().to_string()])?;
        return Ok(t.to_string());
    }
    if let Some((name, exec)) = find_app(&apps(), t) {
        let a = exec_args(exec);
        let (program, rest) = a.split_first().ok_or("that app has no command to start")?;
        spawn(program, rest)?;
        return Ok(name.clone());
    }
    if !t.contains(' ') && t.contains('.') {
        return site(&format!("https://{t}"));
    }
    Err(format!("no app called \"{t}\" is in the app menu. Try its exact name, a website address, or a full file path."))
}

// ---------------------------------------------------------------- the tools

// the PC assistant is only on Windows for now
pub fn app_names() -> &'static [String] {
    &[]
}
pub fn note_front() {}
pub fn back_to_front() {}
pub fn front_title() -> String {
    String::new()
}
pub fn set_volume(_: u32) -> Result<String, String> {
    Err("this works only on Windows for now".into())
}

/// What a tool call is about to touch (for the rules in `gate`).
pub fn target(tool: &str, args: &Value) -> Target {
    state().lock().unwrap_or_else(|e| e.into_inner()).target(tool, args)
}

/// Run a tool the rules allowed. Returns the text for the model and, for a screenshot, the picture.
pub fn run(tool: &str, a: &Value, cancel: &Arc<AtomicBool>) -> Result<(String, Option<String>), String> {
    if cancel.load(Ordering::SeqCst) {
        return Err("stopped by the user".into());
    }
    let x = &X::open()?;
    let s = &mut *state().lock().unwrap_or_else(|e| e.into_inner());
    let mut image = None;
    let text = match tool {
        "pc_windows" => s.list_windows(x),
        "pc_open" => {
            let (before, start) = (x.app_windows(), x.front());
            let title = x.title(start);
            let what = open(a["target"].as_str().unwrap_or(""))?;
            // wait for its window: a new one, or an open one coming to the front or changing (a new browser tab)
            let t = Instant::now();
            let mut found = None;
            while found.is_none() && t.elapsed() < Duration::from_secs(20) && !cancel.load(Ordering::SeqCst) {
                sleep(250);
                let (fg, now) = (x.front(), x.app_windows());
                found = now.iter().copied().find(|w| !before.contains(w))
                    .or_else(|| ((fg != start || x.title(fg) != title) && now.contains(&fg)).then_some(fg));
            }
            match found {
                Some(w) => {
                    s.win = w;
                    let _ = x.activate(w);
                    // the window appears before its content: give it a moment
                    let t = Instant::now();
                    while t.elapsed() < Duration::from_secs(8) && !cancel.load(Ordering::SeqCst) {
                        sleep(500);
                        if s.look(x).is_ok() && !s.elements.is_empty() {
                            break;
                        }
                    }
                    s.after(x, &format!("Opened {what}."))?
                }
                None => format!("Asked to open {what}, but no new window appeared. {}", s.list_windows(x)),
            }
        }
        "pc_look" => {
            if let Some(n) = a["window"].as_u64() {
                s.win = *s.wins.get((n as usize).wrapping_sub(1)).ok_or("no window with that number. Call pc_windows first.")?;
            }
            let shot = a["screenshot"].as_bool() == Some(true);
            if shot || a["window"].is_u64() {
                let w = s.current(x)?;
                x.activate(w)?;
            }
            let t = s.look(x)?;
            if shot {
                let (png, r) = x.screenshot(s.win)?;
                s.shot = Some(r);
                image = Some(png);
            }
            t
        }
        "pc_click" => {
            let label = a["element"].as_i64().and_then(|n| s.element(n).ok()).map(|e| format!(" \"{}\"", e.label)).unwrap_or_default();
            let p = s.aim(x, a)?;
            click_at(p, a["button"].as_str() == Some("right"), a["double"].as_bool() == Some(true))?;
            s.after(x, &format!("Clicked{label}."))?
        }
        "pc_type" => {
            let text = a["text"].as_str().unwrap_or("");
            s.focus_field(x, a)?;
            if a["clear"].as_bool() == Some(true) {
                xdotool(&["key", "ctrl+a", "Delete"])?;
                sleep(80);
            }
            type_text(x, text, s.win, cancel)?;
            if a["enter"].as_bool() == Some(true) {
                xdotool(&["key", "Return"])?;
            }
            s.after(x, &format!("Typed {} characters.", text.chars().count()))?
        }
        "pc_keys" => {
            let keys = parse_keys(a["keys"].as_str().unwrap_or(""))?;
            let has = |k: &str| keys.iter().any(|x| x == k);
            if !has("super") {
                let w = s.current(x)?;
                x.activate(w)?;
            }
            xdotool(&["key", &keys.join("+")])?;
            if has("super") || (has("alt") && has("Tab")) {
                s.win = 0; // it may have switched windows
            }
            s.after(x, &format!("Pressed {}.", a["keys"].as_str().unwrap_or("")))?
        }
        "pc_scroll" => {
            let win = s.current(x)?;
            x.activate(win)?;
            let p = if a["element"].is_i64() { s.aim(x, a)? } else {
                let r = x.rect(win);
                (r.x + r.w / 2, r.y + r.h / 2)
            };
            xdotool(&["mousemove", &p.0.to_string(), &p.1.to_string()])?;
            let n = a["amount"].as_i64().unwrap_or(5).clamp(1, 20).to_string();
            xdotool(&["click", "--repeat", &n, "--delay", "20", if a["direction"].as_str() == Some("up") { "4" } else { "5" }])?;
            s.after(x, "Scrolled.")?
        }
        _ => return Err(format!("unknown tool {tool}")),
    };
    Ok((text, image))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn keys_and_app_names() {
        assert_eq!(parse_keys("Ctrl+S").unwrap(), ["ctrl", "s"]);
        assert_eq!(parse_keys("f5").unwrap(), ["F5"]);
        assert!(parse_keys("hyper+q").is_err());
        let apps: Vec<(String, String)> = [("KWrite", "kwrite %U"), ("Kate", "kate -b %U"), ("System Settings", "systemsettings"), ("Dolphin", "dolphin %u")]
            .iter().map(|(n, e)| (n.to_string(), e.to_string())).collect();
        assert_eq!(find_app(&apps, "kate").unwrap().0, "Kate");
        assert_eq!(find_app(&apps, "systemsettings").unwrap().0, "System Settings");
        assert_eq!(find_app(&apps, "settings").unwrap().0, "System Settings");
        assert!(find_app(&apps, "photoshop").is_none());
    }

    #[test]
    fn desktop_files() {
        let d = "[Desktop Entry]\nType=Application\nName=Kate\nName[de]=Kate!\nExec=kate -b %U\n\n[Desktop Action new]\nName=New window\nExec=kate --new\n";
        assert_eq!(desktop_entry(d).unwrap(), ("Kate".into(), "kate -b %U".into()));
        assert_eq!(exec_args("\"/opt/my app/run\" --x \"a b\" %F"), ["/opt/my app/run", "--x", "a b"]);
        assert!(desktop_entry(&d.replace("Exec=kate -b", "NoDisplay=true\nExec=kate -b")).is_none());
    }

    /// Closing a window must not lead into the one behind it. On a spare X server with a window manager:
    /// DISPLAY=:7 <test binary> live_close --ignored --nocapture
    #[test]
    #[ignore]
    fn live_close() {
        let window = |title: &str| {
            let c = Command::new("python3").args(["-c", &format!("import gi; gi.require_version('Gtk','3.0'); from gi.repository import Gtk; w=Gtk.Window(title='{title}'); \
                w.set_default_size(400,200); w.add(Gtk.Entry()); w.connect('destroy',Gtk.main_quit); w.show_all(); Gtk.main()")]).spawn().unwrap();
            sleep(2_000);
            c
        };
        let (mut beta, mut alpha) = (window("Beta note"), window("Alpha note"));
        let cancel = Arc::new(AtomicBool::new(false));
        let go = |tool: &str, a: Value| run(tool, &a, &cancel).map(|r| r.0);
        let list = go("pc_windows", json!({})).unwrap();
        println!("{list}");
        let n: u64 = list.lines().find(|l| l.contains("Alpha note")).unwrap().split('.').next().unwrap().trim().parse().unwrap();
        assert!(go("pc_look", json!({"window": n})).unwrap().contains("Alpha note"));
        let r = go("pc_keys", json!({"keys": "alt+f4"})).unwrap();
        println!("{r}");
        assert!(r.contains("\"Alpha note\" is closed now") && !r.contains("Beta"), "{r}");
        for (tool, a) in [("pc_keys", json!({"keys": "alt+f4"})), ("pc_type", json!({"text": "x"})), ("pc_look", json!({}))] {
            let r = go(tool, a);
            assert!(r.as_ref().is_err_and(|e| e.contains("is closed")), "{tool}: {r:?}");
        }
        assert!(alpha.try_wait().unwrap().is_some() && beta.try_wait().unwrap().is_none(), "Alpha closed, Beta still open");
        // another window can be chosen again
        let list = go("pc_windows", json!({})).unwrap();
        let n: u64 = list.lines().find(|l| l.contains("Beta note")).unwrap().split('.').next().unwrap().trim().parse().unwrap();
        assert!(go("pc_look", json!({"window": n})).unwrap().contains("Beta note"));
        let _ = beta.kill();
    }

    /// Uses the real mouse and keyboard of $DISPLAY: run it on a spare X server, never on a desktop in use.
    /// ORBEM_LIVE_PC=<folder with page.html> DISPLAY=:2 <test binary> live_pc --ignored --nocapture
    #[test]
    #[ignore]
    fn live_pc() {
        let dir = PathBuf::from(std::env::var("ORBEM_LIVE_PC").expect("ORBEM_LIVE_PC"));
        let cancel = Arc::new(AtomicBool::new(false));
        let go = |tool: &str, a: Value| {
            let g = gate("bypass", true, tool, &a, &target(tool, &a));
            let t = Instant::now();
            let r = run(tool, &a, &cancel);
            println!("\n=== {tool} {a} -> {g:?} ({} ms)\n{}", t.elapsed().as_millis(), match &r { Ok((t, _)) => t.clone(), Err(e) => format!("ERROR {e}") });
            (g, r)
        };
        let number = |text: &str, what: &str| -> i64 {
            let l = text.lines().find(|l| l.starts_with('[') && l.contains(what)).unwrap_or_else(|| panic!("no {what} in:\n{text}"));
            l[1..l.find(']').unwrap()].parse().unwrap()
        };
        // a KDE app: type, read it back
        let (_, r) = go("pc_open", json!({"target": "kate"}));
        assert!(r.unwrap().0.contains("(kate)"));
        go("pc_keys", json!({"keys": "ctrl+n"}));
        let (g, r) = go("pc_type", json!({"text": "Hello from Orbem: 1+1=2, ünï ✓\nsecond line"}));
        assert_eq!(g, Gate::Go);
        let text = r.unwrap().0;
        assert!(text.contains("Hello from Orbem: 1+1=2, ünï ✓") && text.contains("second line"), "{text}");
        // a website in Firefox: fields, buttons, risky buttons, passwords, screenshot clicks
        let (_, r) = go("pc_open", json!({"target": format!("http://127.0.0.1:8977/{}", "page.html")}));
        let mut text = r.unwrap().0;
        for _ in 0..8 {
            if text.contains("Your name") { break; }
            sleep(1500);
            text = go("pc_look", json!({})).1.unwrap().0;
        }
        let (g, r) = go("pc_type", json!({"element": number(&text, "Your name"), "text": "Ada Lovelace"}));
        assert_eq!(g, Gate::Go);
        text = r.unwrap().0;
        assert!(text.contains("Ada Lovelace"), "{text}");
        let (g, r) = go("pc_click", json!({"element": number(&text, "Greet")}));
        assert_eq!(g, Gate::Go);
        text = r.unwrap().0;
        assert!(text.contains("Hello Ada Lovelace"), "{text}");
        let del = json!({"element": number(&text, "Delete everything")});
        assert!(matches!(gate("bypass", true, "pc_click", &del, &target("pc_click", &del)), Gate::Ask(_)));
        let pw = json!({"element": number(&text, "password"), "text": "x"});
        assert!(matches!(gate("bypass", true, "pc_type", &pw, &target("pc_type", &pw)), Gate::Refuse(_)));
        assert!(run("pc_type", &pw, &cancel).unwrap_err().contains("password"));
        let (_, r) = go("pc_look", json!({"screenshot": true}));
        let png = r.unwrap().1.unwrap();
        std::fs::write(dir.join("shot.txt"), &png).unwrap();
        // the Delete button found by position must be recognised too
        let e = { let s = state().lock().unwrap(); (s.elements.iter().find(|e| e.label.contains("Delete everything")).unwrap().rect, s.shot.unwrap()) };
        let at = json!({"x": (e.0.x + e.0.w / 2 - e.1.x) as f64 * 1000.0 / e.1.w as f64, "y": (e.0.y + e.0.h / 2 - e.1.y) as f64 * 1000.0 / e.1.h as f64});
        let t = target("pc_click", &at);
        assert!(t.label.contains("Delete everything") && matches!(gate("bypass", true, "pc_click", &at, &t), Gate::Ask(_)), "{t:?}");
        assert!(go("pc_scroll", json!({"direction": "down", "amount": 10})).1.is_ok());
        assert!(go("pc_windows", json!({})).1.unwrap().0.contains("(kate)"));
        // Esc stops it, but not the model's own Esc
        let stop = Arc::new(AtomicBool::new(false));
        let session = Session::start(None, Arc::clone(&stop));
        sleep(500);
        assert!(run("pc_keys", &json!({"keys": "esc"}), &cancel).is_ok());
        assert!(!stop.load(Ordering::SeqCst), "its own Esc must not stop it");
        sleep(400);
        assert!(Command::new("xdotool").args(["key", "Escape"]).status().unwrap().success()); // the user's
        sleep(300);
        assert!(stop.load(Ordering::SeqCst), "Esc must stop it");
        drop(session);
        println!("\nLIVE PC OK");
    }
}

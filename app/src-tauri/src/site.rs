//! Live website preview. When the model writes a website, the app saves its files into a project
//! folder inside the projects folder (Documents\Orbem Projects) and this tiny HTTP server shows
//! that folder at http://127.0.0.1:<port>/ in the browser panel. Every page it serves carries a
//! small script that reloads the page whenever the app writes a file, so the site appears as the
//! model types it.
//!
//! Safety: the server listens on 127.0.0.1 only, answers only requests addressed to 127.0.0.1 or
//! localhost (blocks DNS-rebinding), serves only files inside the current project folder, and
//! the app only writes files inside the projects folder, never executable file types.

use serde::{Deserialize, Serialize};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

const MAX_FILE_BYTES: usize = 2 * 1024 * 1024;
const MAX_FILES: usize = 40;
/// file types never written: they could run code if double-clicked in Explorer
const BLOCKED_EXT: &[&str] = &[
    "exe", "com", "bat", "cmd", "ps1", "psm1", "vbs", "vbe", "jse", "wsf", "wsh", "msi", "msp", "scr", "pif",
    "lnk", "url", "dll", "sys", "cpl", "hta", "reg", "inf", "jar", "appx", "msix",
];

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct SiteInfo {
    pub folder: String,
    pub name: String,
    pub url: String,
}

#[derive(Deserialize, Debug)]
pub struct SiteFile {
    pub path: String,
    pub content: String,
}

pub struct Site {
    root: Mutex<Option<PathBuf>>,
    port: Mutex<Option<u16>>,
    version: AtomicU64,
}

impl Site {
    pub fn new() -> Arc<Self> {
        Arc::new(Self { root: Mutex::new(None), port: Mutex::new(None), version: AtomicU64::new(1) })
    }

    /// Find (or create) the conversation's project folder, serve it, and return its address.
    pub fn open(self: &Arc<Self>, workspace: &Path, conversation_id: &str, hint: &str) -> Result<SiteInfo, String> {
        let folder = project_folder(workspace, conversation_id, hint)?;
        self.open_at(folder)
    }

    /// Serve a given folder (a project's own folder inside the projects folder).
    pub fn open_at(self: &Arc<Self>, folder: PathBuf) -> Result<SiteInfo, String> {
        std::fs::create_dir_all(&folder).map_err(|e| format!("could not create {}: {e}", folder.display()))?;
        *self.root.lock().unwrap() = Some(folder.clone());
        self.version.fetch_add(1, Ordering::SeqCst);
        let port = self.ensure_server()?;
        Ok(SiteInfo {
            name: folder.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default(),
            folder: folder.display().to_string(),
            url: format!("http://127.0.0.1:{port}/"),
        })
    }

    /// The conversation's project folder if one was made before (nothing is created).
    pub fn existing(workspace: &Path, conversation_id: &str) -> Option<PathBuf> {
        find_folder(workspace, conversation_id)
    }

    /// Write files into a project folder (which must be inside the projects folder). Returns the
    /// paths that changed; open preview pages reload when anything did.
    pub fn write(&self, workspace: &Path, folder: &str, files: &[SiteFile]) -> Result<Vec<String>, String> {
        if files.len() > MAX_FILES {
            return Err(format!("at most {MAX_FILES} files at a time"));
        }
        let ws = canonical(workspace)?;
        let dir = canonical(Path::new(folder))?;
        if !dir.starts_with(&ws) || dir == ws {
            return Err("the AI can only write inside its projects folder".into());
        }
        let mut changed = vec![];
        for f in files {
            // a file the model named badly (or an executable type) is skipped; the rest still update
            let Ok(rel) = safe_rel(&f.path) else { continue };
            if f.content.len() > MAX_FILE_BYTES {
                continue;
            }
            let dest = dir.join(&rel);
            if std::fs::read(&dest).map(|old| old == f.content.as_bytes()).unwrap_or(false) {
                continue;
            }
            if let Some(parent) = dest.parent() {
                std::fs::create_dir_all(parent).map_err(|e| format!("could not create {}: {e}", parent.display()))?;
            }
            std::fs::write(&dest, &f.content).map_err(|e| format!("could not write {}: {e}", dest.display()))?;
            changed.push(rel.to_string_lossy().replace('\\', "/"));
        }
        if !changed.is_empty() {
            self.version.fetch_add(1, Ordering::SeqCst);
        }
        Ok(changed)
    }

    fn ensure_server(self: &Arc<Self>) -> Result<u16, String> {
        let mut slot = self.port.lock().unwrap();
        if let Some(p) = *slot {
            return Ok(p);
        }
        let listener = TcpListener::bind(("127.0.0.1", 0)).map_err(|e| format!("could not start the preview server: {e}"))?;
        let port = listener.local_addr().map_err(|e| e.to_string())?.port();
        let me = self.clone();
        std::thread::spawn(move || {
            for conn in listener.incoming().flatten() {
                let me = me.clone();
                std::thread::spawn(move || {
                    let _ = me.handle(conn, port);
                });
            }
        });
        *slot = Some(port);
        Ok(port)
    }

    fn handle(&self, mut conn: TcpStream, port: u16) -> std::io::Result<()> {
        conn.set_read_timeout(Some(Duration::from_secs(10)))?;
        let mut reader = BufReader::new(conn.try_clone()?.take(64 * 1024));
        let mut line = String::new();
        reader.read_line(&mut line)?;
        let mut parts = line.split_whitespace();
        let (method, target) = (parts.next().unwrap_or(""), parts.next().unwrap_or("/"));
        let mut host = String::new();
        loop {
            let mut h = String::new();
            if reader.read_line(&mut h)? == 0 || h.trim().is_empty() {
                break;
            }
            if let Some((k, v)) = h.split_once(':') {
                if k.trim().eq_ignore_ascii_case("host") {
                    host = v.trim().to_ascii_lowercase();
                }
            }
        }
        let (status, ctype, body) = if method != "GET" && method != "HEAD" {
            (405, "text/plain", b"method not allowed".to_vec())
        } else if host != format!("127.0.0.1:{port}") && host != format!("localhost:{port}") {
            (403, "text/plain", b"forbidden".to_vec())
        } else {
            self.respond(target)
        };
        let reason = match status { 200 => "OK", 403 => "Forbidden", 404 => "Not Found", 405 => "Method Not Allowed", _ => "Error" };
        let head = format!(
            "HTTP/1.1 {status} {reason}\r\nContent-Type: {ctype}\r\nContent-Length: {}\r\nCache-Control: no-store\r\n\
             X-Content-Type-Options: nosniff\r\nConnection: close\r\n\r\n",
            body.len()
        );
        conn.write_all(head.as_bytes())?;
        if method != "HEAD" {
            conn.write_all(&body)?;
        }
        conn.flush()?;
        // close gracefully: on Windows, closing with unread bytes resets the connection and the
        // browser can lose the end of the page
        let _ = conn.shutdown(std::net::Shutdown::Write);
        conn.set_read_timeout(Some(Duration::from_millis(300)))?;
        let mut sink = [0u8; 1024];
        while matches!(conn.read(&mut sink), Ok(n) if n > 0) {}
        Ok(())
    }

    fn respond(&self, target: &str) -> (u16, &'static str, Vec<u8>) {
        let path = percent_decode(target.split(['?', '#']).next().unwrap_or("/"));
        let version = self.version.load(Ordering::SeqCst);
        if path == "/__aicoder/version" {
            return (200, "text/plain", version.to_string().into_bytes());
        }
        let Some(root) = self.root.lock().unwrap().clone() else {
            return (404, "text/html; charset=utf-8", waiting_page("No project is open.", version));
        };
        let rel = path.trim_matches('/');
        let rel = if rel.is_empty() { "index.html".to_string() } else { rel.to_string() };
        let Ok(rel) = safe_rel(&rel) else {
            return (404, "text/plain", b"not found".to_vec());
        };
        let mut file = root.join(&rel);
        if file.is_dir() {
            file = file.join("index.html");
        }
        match std::fs::read(&file) {
            Ok(bytes) => {
                let ctype = content_type(&file);
                if ctype.starts_with("text/html") {
                    (200, ctype, inject_reload(&String::from_utf8_lossy(&bytes), version).into_bytes())
                } else {
                    (200, ctype, bytes)
                }
            }
            Err(_) if file.file_name().is_some_and(|n| n == "index.html") => {
                (200, "text/html; charset=utf-8", waiting_page("The AI is writing index.html…", version))
            }
            Err(_) => (404, "text/plain", b"not found".to_vec()),
        }
    }
}

/// The script every served page carries: poll the version, reload (keeping the scroll position)
/// when the app has written a file since the page was served.
fn reload_script(version: u64) -> String {
    format!(
        "<script>(()=>{{const v=\"{version}\",k=\"__aicoder_y\";try{{const y=sessionStorage.getItem(k);\
         if(y!==null){{sessionStorage.removeItem(k);addEventListener(\"load\",()=>scrollTo(0,+y));}}}}catch(e){{}}\
         setInterval(async()=>{{try{{const r=await fetch(\"/__aicoder/version\",{{cache:\"no-store\"}});\
         if((await r.text())!==v){{try{{sessionStorage.setItem(k,String(scrollY))}}catch(e){{}}location.reload();}}}}catch(e){{}}}},500);}})();</script>"
    )
}

/// Put the reload script right after the opening <head> (or <html>) tag, else at the very start.
/// While the model is still typing the page usually ends mid-tag, so never append at the end.
fn inject_reload(html: &str, version: u64) -> String {
    let lower = html.to_ascii_lowercase();
    let after_tag = |tag: &str| {
        let mut from = 0;
        while let Some(i) = lower[from..].find(tag).map(|i| from + i) {
            let next = lower.as_bytes().get(i + tag.len()).copied();
            if matches!(next, Some(b'>') | Some(b' ') | Some(b'\n') | Some(b'\r') | Some(b'\t')) {
                return lower[i..].find('>').map(|e| i + e + 1);
            }
            from = i + tag.len();
        }
        None
    };
    let at = after_tag("<head").or_else(|| after_tag("<html")).unwrap_or(0);
    format!("{}{}{}", &html[..at], reload_script(version), &html[at..])
}

fn waiting_page(msg: &str, version: u64) -> Vec<u8> {
    format!(
        "<!doctype html><html><head><meta charset=\"utf-8\">{}<title>Building…</title><style>\
         body{{margin:0;height:100vh;display:grid;place-content:center;font:15px system-ui,sans-serif;\
         background:#1e1e1e;color:#bbb;text-align:center}}b{{color:#eee;font-weight:600}}</style></head>\
         <body><div><b>Building your site</b><br>{msg}</div></body></html>",
        reload_script(version)
    )
    .into_bytes()
}

fn content_type(p: &Path) -> &'static str {
    match p.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase().as_str() {
        "html" | "htm" => "text/html; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "js" | "mjs" => "text/javascript; charset=utf-8",
        "json" | "map" => "application/json",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "ico" => "image/x-icon",
        "woff2" => "font/woff2",
        "woff" => "font/woff",
        "txt" | "md" | "csv" => "text/plain; charset=utf-8",
        "xml" => "application/xml",
        "wasm" => "application/wasm",
        _ => "application/octet-stream",
    }
}

/// A file path the model gave, made safe: relative, no `..`, no drive or root, no alternate
/// streams, not hidden-system tricks, not an executable type.
pub fn safe_rel(p: &str) -> Result<PathBuf, String> {
    let t = p.trim().replace('\\', "/");
    let t = t.trim_start_matches("./").trim_start_matches('/');
    if t.is_empty() || t.len() > 200 || t.contains(':') || t.contains('\0') {
        return Err(format!("not a usable file name: {p}"));
    }
    let rel = PathBuf::from(t);
    let mut depth = 0;
    for c in rel.components() {
        match c {
            Component::Normal(s) => {
                let s = s.to_string_lossy();
                if s.trim().is_empty() || s.ends_with('.') || s.ends_with(' ') {
                    return Err(format!("not a usable file name: {p}"));
                }
                depth += 1;
            }
            _ => return Err(format!("not a usable file name: {p}")),
        }
    }
    if depth > 8 {
        return Err(format!("folder too deep: {p}"));
    }
    let ext = rel.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
    if BLOCKED_EXT.contains(&ext.as_str()) {
        return Err(format!("{p}: .{ext} files are not written"));
    }
    Ok(rel)
}

fn canonical(p: &Path) -> Result<PathBuf, String> {
    p.canonicalize().map_err(|e| format!("folder not found: {} ({e})", p.display()))
}

fn id_suffix(conversation_id: &str) -> String {
    let s: String = conversation_id.chars().filter(|c| c.is_ascii_alphanumeric()).take(8).collect();
    format!("-{}", s.to_ascii_lowercase())
}

fn find_folder(workspace: &Path, conversation_id: &str) -> Option<PathBuf> {
    let suffix = id_suffix(conversation_id);
    std::fs::read_dir(workspace)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .find(|p| p.is_dir() && p.file_name().is_some_and(|n| n.to_string_lossy().ends_with(&suffix)))
}

/// Does a message ask for a website? (decides whether the model gets the file-naming instructions)
pub fn looks_like_web_request(text: &str) -> bool {
    let t = text.to_ascii_lowercase();
    ["website", "web site", "webpage", "web page", "landing page", "homepage", "home page", "web app", "webapp",
     "html", "css", "portfolio site", "a site", "the site", "my site", "single page", "browser game"]
        .iter()
        .any(|k| t.contains(k))
}

/// "My Portfolio Site!" -> "my-portfolio-site"
pub fn slug(s: &str) -> String {
    let mut out = String::new();
    for ch in s.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
        } else if !out.ends_with('-') && !out.is_empty() {
            out.push('-');
        }
        if out.len() >= 40 {
            break;
        }
    }
    let out = out.trim_matches('-').to_string();
    if out.is_empty() { "website".into() } else { out }
}

/// One folder per conversation: <projects>\<slug of the request>-<first 8 of the chat id>.
/// The chat's folder in the projects folder: the existing one, or where it would go (not created).
pub fn project_folder_path(workspace: &Path, conversation_id: &str, hint: &str) -> PathBuf {
    find_folder(workspace, conversation_id)
        .unwrap_or_else(|| workspace.join(format!("{}{}", slug(&short_hint(hint)), id_suffix(conversation_id))))
}

pub fn project_folder(workspace: &Path, conversation_id: &str, hint: &str) -> Result<PathBuf, String> {
    std::fs::create_dir_all(workspace).map_err(|e| format!("could not create {}: {e}", workspace.display()))?;
    if let Some(f) = find_folder(workspace, conversation_id) {
        return Ok(f);
    }
    let name = format!("{}{}", slug(&short_hint(hint)), id_suffix(conversation_id));
    let f = workspace.join(name);
    std::fs::create_dir_all(&f).map_err(|e| format!("could not create {}: {e}", f.display()))?;
    Ok(f)
}

/// The first few meaningful words of the request ("make me a website for my bakery" -> "website for my bakery")
fn short_hint(hint: &str) -> String {
    const FILLER: &[&str] = &["make", "me", "a", "an", "the", "build", "create", "write", "code", "please", "can", "you", "i", "want", "need", "some"];
    let words: Vec<&str> = hint
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|w| !w.is_empty())
        .skip_while(|w| FILLER.contains(&w.to_ascii_lowercase().as_str()))
        .take(5)
        .collect();
    words.join(" ")
}

fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            if let Ok(v) = u8::from_str_radix(&s[i + 1..i + 3], 16) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("aicoder-site-test-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn rejects_unsafe_paths() {
        assert!(safe_rel("index.html").is_ok());
        assert!(safe_rel("./css/style.css").is_ok());
        assert_eq!(safe_rel("/js/app.js").unwrap(), PathBuf::from("js/app.js"));
        for bad in ["../x.html", "a/../../x", "C:/Windows/x.html", "C:x", "file.txt:stream", "run.bat", "x.EXE", "", "a/./b."] {
            assert!(safe_rel(bad).is_err(), "{bad} should be rejected");
        }
    }

    #[test]
    fn web_requests() {
        assert!(looks_like_web_request("Make me a website for my bakery"));
        assert!(looks_like_web_request("build a landing page with a signup form"));
        assert!(looks_like_web_request("write an HTML page with a clock"));
        assert!(!looks_like_web_request("Write a Python function that parses a CSV file"));
        assert!(!looks_like_web_request("Explain what a Rust lifetime is"));
    }

    #[test]
    fn slugs_and_folders() {
        assert_eq!(slug("My Portfolio Site!"), "my-portfolio-site");
        assert_eq!(slug("!!!"), "website");
        assert_eq!(short_hint("make me a website for my bakery please"), "website for my bakery please");
        let ws = tmp("folders");
        let a = project_folder(&ws, "1A2B3C4D-xxxx", "Build a todo app").unwrap();
        assert_eq!(a.file_name().unwrap(), "todo-app-1a2b3c4d");
        // same chat -> same folder, whatever the hint
        assert_eq!(project_folder(&ws, "1A2B3C4D-xxxx", "something else").unwrap(), a);
        let _ = std::fs::remove_dir_all(ws);
    }

    #[test]
    fn writes_only_inside_the_workspace() {
        let ws = tmp("write");
        let site = Site::new();
        let info = site.open(&ws, "abcdef12-0000", "landing page").unwrap();
        let files = vec![
            SiteFile { path: "index.html".into(), content: "<h1>hi</h1>".into() },
            SiteFile { path: "css/style.css".into(), content: "h1{}".into() },
        ];
        assert_eq!(site.write(&ws, &info.folder, &files).unwrap(), vec!["index.html", "css/style.css"]);
        assert!(site.write(&ws, &info.folder, &files).unwrap().is_empty(), "unchanged files aren't rewritten");
        assert!(site.write(&ws, ws.to_str().unwrap(), &files).is_err(), "not the projects folder itself");
        assert!(site.write(&ws, std::env::temp_dir().to_str().unwrap(), &files).is_err(), "not outside it");
        let bad = vec![SiteFile { path: "../evil.html".into(), content: "x".into() }, SiteFile { path: "run.bat".into(), content: "x".into() }];
        assert!(site.write(&ws, &info.folder, &bad).unwrap().is_empty(), "unsafe names are skipped");
        assert!(!ws.join("evil.html").exists() && !Path::new(&info.folder).join("run.bat").exists());
        let _ = std::fs::remove_dir_all(ws);
    }

    #[test]
    fn serves_pages_with_live_reload() {
        let ws = tmp("serve");
        let site = Site::new();
        let info = site.open(&ws, "feedbeef-1", "x").unwrap();
        let port: u16 = info.url.trim_end_matches('/').rsplit(':').next().unwrap().parse().unwrap();
        let get = |path: &str, host: &str| {
            let mut c = TcpStream::connect(("127.0.0.1", port)).unwrap();
            write!(c, "GET {path} HTTP/1.1\r\nHost: {host}\r\n\r\n").unwrap();
            let mut s = String::new();
            c.read_to_string(&mut s).unwrap();
            s
        };
        let host = format!("127.0.0.1:{port}");
        assert!(get("/", &host).contains("writing index.html"));
        site.write(&ws, &info.folder, &[SiteFile { path: "index.html".into(), content: "<!doctype html><html><head><title>t</title></head><body><p class=\"".into() }]).unwrap();
        let page = get("/", &host);
        assert!(page.starts_with("HTTP/1.1 200"));
        assert!(page.contains("<head><script>") && page.contains("/__aicoder/version"), "script goes after <head>");
        let v1 = get("/__aicoder/version", &host);
        site.write(&ws, &info.folder, &[SiteFile { path: "index.html".into(), content: "<p>done</p>".into() }]).unwrap();
        assert_ne!(v1.rsplit("\r\n\r\n").next(), get("/__aicoder/version", &host).rsplit("\r\n\r\n").next());
        assert!(get("/../Cargo.toml", &host).starts_with("HTTP/1.1 404"));
        assert!(get("/%2e%2e/x", &host).starts_with("HTTP/1.1 404"));
        assert!(get("/", "evil.example:80").starts_with("HTTP/1.1 403"));
        let _ = std::fs::remove_dir_all(ws);
    }

    #[test]
    fn injection_points() {
        assert!(inject_reload("<html><head><meta></head>", 3).starts_with("<html><head><script>"));
        assert!(inject_reload("<!doctype html><html lang=en><body>", 3).starts_with("<!doctype html><html lang=en><script>"));
        assert!(inject_reload("<h1>x", 3).starts_with("<script>"));
        assert!(!inject_reload("<header>x</header>", 3).contains("<header><script>"));
    }
}

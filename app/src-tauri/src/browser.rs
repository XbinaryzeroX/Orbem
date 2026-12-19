//! In-app browser: a separate WebView2 webview ("browser") placed inside the main window over the
//! browser panel. It only loads http(s) pages, and it gets no IPC permissions (the app's capability
//! is limited to the "main" webview), so web pages can't reach the app, your chats or your files.
//! "Add page to chat" fetches the page's text separately (no cookies) and attaches it to a message.

use serde::Serialize;
use tauri::webview::{PageLoadEvent, WebviewBuilder};
use tauri::{AppHandle, Emitter, LogicalPosition, LogicalSize, Manager, Url, WebviewUrl};

#[derive(Clone, Serialize)]
struct TitleEvent {
    tab: u32,
    title: String,
}

#[derive(Clone, Serialize)]
struct LoadEvent {
    tab: u32,
    url: String,
    loading: bool,
}

/// Turn what was typed in the address bar into a URL: full URLs as-is, bare domains get https://,
/// anything else becomes a web search.
pub fn normalize_url(input: &str) -> Result<Url, String> {
    normalize_url_with(input, "duckduckgo")
}

pub fn search_url(engine: &str, q: &str) -> String {
    let q = url_encode(q);
    match engine {
        "google" => format!("https://www.google.com/search?q={q}"),
        "bing" => format!("https://www.bing.com/search?q={q}"),
        _ => format!("https://duckduckgo.com/?q={q}"),
    }
}

pub fn normalize_url_with(input: &str, engine: &str) -> Result<Url, String> {
    let t = input.trim();
    if t.is_empty() {
        return Err("type an address or a search".into());
    }
    let looks_like_host = !t.contains(' ') && (t.contains('.') || t.starts_with("localhost"));
    let candidate = if t.starts_with("http://") || t.starts_with("https://") {
        t.to_string()
    } else if looks_like_host {
        format!("https://{t}")
    } else {
        search_url(engine, t)
    };
    let u = Url::parse(&candidate).map_err(|e| format!("not a valid address: {e}"))?;
    if !matches!(u.scheme(), "http" | "https") {
        return Err("only http and https pages can be opened".into());
    }
    Ok(u)
}

fn url_encode(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => (b as char).to_string(),
            b' ' => "+".into(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

/// Every browser tab is its own child webview, labelled browser-<tab>; only the active one is shown.
fn label(tab: u32) -> String {
    format!("browser-{tab}")
}

fn tab_of(label: &str) -> u32 {
    label.strip_prefix("browser-").and_then(|n| n.parse().ok()).unwrap_or(1)
}

pub fn open(app: &AppHandle, tab: u32, url: &str, engine: &str, x: f64, y: f64, w: f64, h: f64) -> Result<String, String> {
    let u = normalize_url_with(url, engine)?;
    if let Some(wv) = app.get_webview(&label(tab)) {
        wv.navigate(u.clone()).map_err(|e| e.to_string())?;
        set_bounds(app, tab, x, y, w, h)?;
        wv.show().map_err(|e| e.to_string())?;
        return Ok(u.to_string());
    }
    let window = app.get_window("main").ok_or("main window not found")?;
    let (app2, app3) = (app.clone(), app.clone());
    let builder = WebviewBuilder::new(label(tab), WebviewUrl::External(u.clone()))
        .on_navigation(|url| matches!(url.scheme(), "http" | "https" | "about" | "blob" | "data"))
        .on_page_load(move |wv, payload| {
            let _ = app2.emit(
                "browser-load",
                LoadEvent { tab: tab_of(wv.label()), url: payload.url().to_string(), loading: matches!(payload.event(), PageLoadEvent::Started) },
            );
        })
        .on_document_title_changed(move |wv, title| {
            let _ = app3.emit("browser-title", TitleEvent { tab: tab_of(wv.label()), title });
        });
    window
        .add_child(builder, LogicalPosition::new(x, y), LogicalSize::new(w.max(1.0), h.max(1.0)))
        .map_err(|e| format!("could not open the browser: {e}"))?;
    Ok(u.to_string())
}

pub fn set_bounds(app: &AppHandle, tab: u32, x: f64, y: f64, w: f64, h: f64) -> Result<(), String> {
    let Some(wv) = app.get_webview(&label(tab)) else { return Ok(()) };
    wv.set_position(LogicalPosition::new(x, y)).map_err(|e| e.to_string())?;
    wv.set_size(LogicalSize::new(w.max(1.0), h.max(1.0))).map_err(|e| e.to_string())
}

/// Show one tab and hide all the others (or hide them all).
pub fn show_only(app: &AppHandle, tab: Option<u32>) -> Result<(), String> {
    for (l, wv) in app.webviews() {
        if !l.starts_with("browser-") {
            continue;
        }
        if Some(tab_of(&l)) == tab { wv.show() } else { wv.hide() }.map_err(|e| e.to_string())?;
    }
    Ok(())
}

pub fn nav(app: &AppHandle, tab: u32, action: &str) -> Result<(), String> {
    let wv = app.get_webview(&label(tab)).ok_or("this tab hasn't opened a page yet")?;
    match action {
        "back" => wv.eval("history.back()"),
        "forward" => wv.eval("history.forward()"),
        "reload" => wv.reload(),
        _ => return Err(format!("unknown browser action {action}")),
    }
    .map_err(|e| e.to_string())
}

pub fn current_url(app: &AppHandle, tab: u32) -> Option<String> {
    app.get_webview(&label(tab)).and_then(|wv| wv.url().ok()).map(|u| u.to_string())
}

/// Close one tab's webview (None: every tab).
pub fn close(app: &AppHandle, tab: Option<u32>) -> Result<(), String> {
    for (l, wv) in app.webviews() {
        if l.starts_with("browser-") && (tab.is_none() || Some(tab_of(&l)) == tab) {
            wv.close().map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}

/// Download a page (no cookies, 15 s timeout, 3 MB max) and reduce it to readable text.
pub fn fetch_text(url: &str) -> Result<(String, String), String> {
    let u = normalize_url(url)?;
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(std::time::Duration::from_secs(15)))
        .build()
        .into();
    let mut resp = agent
        .get(u.as_str())
        .header("User-Agent", "Mozilla/5.0 (Windows NT 10.0; Win64; x64) aicoder-chat")
        .call()
        .map_err(|e| format!("could not load {u}: {e}"))?;
    let html = resp
        .body_mut()
        .with_config()
        .limit(3 * 1024 * 1024)
        .read_to_string()
        .map_err(|e| format!("could not read {u}: {e}"))?;
    let (title, text) = html_to_text(&html);
    let text: String = text.chars().take(60_000).collect();
    Ok((if title.is_empty() { u.to_string() } else { title }, format!("Source: {u}\n\n{text}")))
}

/// Very small HTML → text: drops script/style/noscript/svg, keeps block breaks, decodes common entities.
pub fn html_to_text(html: &str) -> (String, String) {
    let lower = html.to_lowercase();
    let title = lower
        .find("<title")
        .and_then(|s| lower[s..].find('>').map(|e| s + e + 1))
        .and_then(|s| lower[s..].find("</title>").map(|e| decode(html[s..s + e].trim())))
        .unwrap_or_default();
    let mut out = String::with_capacity(html.len() / 3);
    let mut i = 0;
    let bytes = lower.as_bytes();
    while i < html.len() {
        if bytes[i] == b'<' {
            let rest = &lower[i..];
            let skip_tag = ["script", "style", "noscript", "svg", "head"].iter().find(|t| {
                rest.starts_with(&format!("<{t}")) && rest[t.len() + 1..].starts_with([' ', '>', '\n', '\t', '/'])
            });
            if let Some(t) = skip_tag {
                let close = format!("</{t}");
                i = match lower[i..].find(&close) {
                    Some(c) => i + c + close.len(),
                    None => html.len(),
                };
                if let Some(gt) = lower.get(i..).and_then(|r| r.find('>')) {
                    i += gt + 1;
                }
                continue;
            }
            let end = lower[i..].find('>').map(|e| i + e + 1).unwrap_or(html.len());
            let tag = &lower[i..end];
            let name: String = tag.trim_start_matches(['<', '/']).chars().take_while(|c| c.is_ascii_alphanumeric()).collect();
            if name == "li" {
                if !tag.starts_with("</") {
                    out.push_str("\n- ");
                }
            } else if ["br", "p", "div", "tr", "h1", "h2", "h3", "h4", "h5", "h6", "pre", "section", "article", "table", "ul", "ol"].contains(&name.as_str()) {
                out.push('\n');
            }
            i = end;
        } else {
            let next = lower[i..].find('<').map(|n| i + n).unwrap_or(html.len());
            out.push_str(&decode(&html[i..next]));
            i = next;
        }
    }
    // collapse whitespace: trim lines, max one blank line
    let mut text = String::new();
    let mut blank = 0;
    for line in out.lines() {
        let l = line.split_whitespace().collect::<Vec<_>>().join(" ");
        if l.is_empty() {
            blank += 1;
            if blank == 1 && !text.is_empty() {
                text.push('\n');
            }
        } else {
            blank = 0;
            text.push_str(&l);
            text.push('\n');
        }
    }
    (title, text.trim().to_string())
}

fn decode(s: &str) -> String {
    let mut out = s
        .replace("&nbsp;", " ")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&apos;", "'");
    // numeric entities
    while let Some(start) = out.find("&#") {
        let Some(end) = out[start..].find(';').map(|e| start + e) else { break };
        let num = &out[start + 2..end];
        let ch = if let Some(hex) = num.strip_prefix(['x', 'X']) { u32::from_str_radix(hex, 16).ok() } else { num.parse().ok() };
        match ch.and_then(char::from_u32) {
            Some(c) if end - start <= 10 => out.replace_range(start..=end, &c.to_string()),
            _ => break,
        }
    }
    out.replace("&amp;", "&")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn urls() {
        assert_eq!(normalize_url("docs.rs").unwrap().as_str(), "https://docs.rs/");
        assert_eq!(normalize_url("http://localhost:8765/x").unwrap().as_str(), "http://localhost:8765/x");
        assert!(normalize_url("rust borrow checker").unwrap().as_str().starts_with("https://duckduckgo.com/?q=rust+borrow+checker"));
        assert!(normalize_url("file:///C:/Windows").is_err() || normalize_url("file:///C:/Windows").unwrap().scheme() == "https");
        assert!(normalize_url("javascript:alert(1)").unwrap().as_str().starts_with("https://duckduckgo.com"));
        assert!(normalize_url("").is_err());
        assert_eq!(normalize_url_with("a b", "google").unwrap().as_str(), "https://www.google.com/search?q=a+b");
        assert!(normalize_url_with("x y", "bing").unwrap().as_str().starts_with("https://www.bing.com/search?q=x+y"));
    }

    #[test]
    fn html_text() {
        let (t, x) = html_to_text("<html><head><title>Hi &amp; bye</title><style>p{}</style></head><body><script>var a=1<2;</script>\
            <h1>Head</h1><p>One&nbsp;two &lt;b&gt; &#8594; &#x41;</p><ul><li>a</li><li>b</li></ul></body></html>");
        assert_eq!(t, "Hi & bye");
        assert!(!x.contains("var a"));
        assert!(x.contains("Head\n"));
        assert!(x.contains("One two <b> → A"));
        assert!(x.contains("- a\n- b"));
    }
}

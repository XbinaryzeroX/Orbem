//! Web search for the model: DuckDuckGo's public HTML results page (no account, no key). Queries go to
//! DuckDuckGo; pages are read with the same reader the browser panel uses (browser::fetch_text).

use std::time::Duration;

#[derive(Debug, Clone, PartialEq)]
pub struct Hit {
    pub title: String,
    pub url: String,
    pub snippet: String,
}

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder().timeout_global(Some(Duration::from_secs(20))).build().into()
}

fn enc(q: &str) -> String {
    q.bytes().map(|b| match b {
        b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => (b as char).to_string(),
        b' ' => "+".to_string(),
        _ => format!("%{b:02X}"),
    }).collect()
}

fn dec(s: &str) -> String {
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
        out.push(if b[i] == b'+' { b' ' } else { b[i] });
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn unhtml(s: &str) -> String {
    let mut out = String::new();
    let mut tag = false;
    for c in s.chars() {
        match c {
            '<' => tag = true,
            '>' => tag = false,
            _ if !tag => out.push(c),
            _ => {}
        }
    }
    out.replace("&amp;", "&").replace("&quot;", "\"").replace("&#x27;", "'").replace("&#39;", "'")
        .replace("&lt;", "<").replace("&gt;", ">").replace("&nbsp;", " ").split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The real address behind a DuckDuckGo result link (//duckduckgo.com/l/?uddg=<encoded url>&rut=…).
fn real_url(href: &str) -> Option<String> {
    let href = href.replace("&amp;", "&");
    if let Some(i) = href.find("uddg=") {
        let rest = &href[i + 5..];
        let enc = rest.split('&').next().unwrap_or("");
        return Some(dec(enc));
    }
    if href.starts_with("http") { Some(href) } else { None }
}

/// Parse DuckDuckGo's HTML results page.
pub fn parse(html: &str, max: usize) -> Vec<Hit> {
    let mut hits = vec![];
    for block in html.split("class=\"result__a\"").skip(1) {
        let Some(h0) = block.find("href=\"") else { continue };
        let href = &block[h0 + 6..];
        let href = &href[..href.find('"').unwrap_or(0)];
        let Some(url) = real_url(href) else { continue };
        if url.contains("duckduckgo.com/y.js") || url.contains("ad_provider") {
            continue; // ads
        }
        let title = block.find('>').map(|i| &block[i + 1..]).and_then(|t| t.find("</a>").map(|j| unhtml(&t[..j]))).unwrap_or_default();
        let snippet = block.find("result__snippet").and_then(|i| {
            let t = &block[i..];
            let a = t.find('>')? + 1;
            let b = t[a..].find("</a>").or_else(|| t[a..].find("</div>"))?;
            Some(unhtml(&t[a..a + b]))
        }).unwrap_or_default();
        if !title.is_empty() && !hits.iter().any(|h: &Hit| h.url == url) {
            hits.push(Hit { title, url, snippet });
        }
        if hits.len() >= max {
            break;
        }
    }
    hits
}

pub fn search(query: &str, max: usize) -> Result<Vec<Hit>, String> {
    let q = query.trim();
    if q.is_empty() {
        return Err("the search query is empty".into());
    }
    let ag = agent();
    let mut last_err = String::new();
    for url in [format!("https://html.duckduckgo.com/html/?q={}", enc(q)), format!("https://lite.duckduckgo.com/lite/?q={}", enc(q))] {
        match ag.get(&url).header("User-Agent", "Mozilla/5.0 (Windows NT 10.0; Win64; x64) Orbem").call() {
            Ok(mut r) => {
                let html = r.body_mut().with_config().limit(3_000_000).read_to_string().map_err(|e| e.to_string())?;
                let mut hits = parse(&html, max);
                if hits.is_empty() {
                    hits = parse_lite(&html, max);
                }
                if !hits.is_empty() {
                    return Ok(hits);
                }
                last_err = "no results".into();
            }
            Err(e) => last_err = e.to_string(),
        }
    }
    Err(format!("web search failed ({last_err})"))
}

/// lite.duckduckgo.com: <a rel="nofollow" href="…" class='result-link'>Title</a> … <td class='result-snippet'>…</td>
fn parse_lite(html: &str, max: usize) -> Vec<Hit> {
    let mut hits = vec![];
    for part in html.split("<a rel=\"nofollow\" href=\"").skip(1) {
        let href = &part[..part.find('"').unwrap_or(0)];
        let Some(url) = real_url(href) else { continue };
        let title = part.find('>').map(|i| &part[i + 1..]).and_then(|t| t.find("</a>").map(|j| unhtml(&t[..j]))).unwrap_or_default();
        let snippet = part.find("result-snippet").and_then(|i| {
            let t = &part[i..];
            let a = t.find('>')? + 1;
            Some(unhtml(&t[a..a + t[a..].find("</td>")?]))
        }).unwrap_or_default();
        if !title.is_empty() && !url.contains("duckduckgo.com") && !hits.iter().any(|h: &Hit| h.url == url) {
            hits.push(Hit { title, url, snippet });
        }
        if hits.len() >= max {
            break;
        }
    }
    hits
}

/// The tool's answer: numbered results the model can cite.
pub fn search_text(query: &str) -> Result<String, String> {
    let hits = search(query, 8)?;
    let mut out = format!("Web results for \"{}\" (DuckDuckGo). Read the useful pages with read_page before relying on them; cite pages you use as Markdown links.\n", query.trim());
    for (i, h) in hits.iter().enumerate() {
        out.push_str(&format!("\n[{}] {}\n{}\n{}\n", i + 1, h.title, h.url, h.snippet));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn parses_results_and_decodes_links() {
        let html = r#"<div class="result"><h2><a rel="nofollow" class="result__a" href="//duckduckgo.com/l/?uddg=https%3A%2F%2Fwww.rust-lang.org%2Flearn&amp;rut=abc">Learn <b>Rust</b></a></h2>
            <a class="result__snippet" href="x">The <b>Rust</b> book &amp; more.</a></div>
            <div class="result"><a class="result__a" href="https://duckduckgo.com/y.js?ad_provider=x">Ad</a></div>"#;
        let h = parse(html, 5);
        assert_eq!(h.len(), 1);
        assert_eq!(h[0].url, "https://www.rust-lang.org/learn");
        assert_eq!(h[0].title, "Learn Rust");
        assert_eq!(h[0].snippet, "The Rust book & more.");
        assert_eq!(enc("a b&c"), "a+b%26c");
    }

    #[test]
    #[ignore] // reaches the internet: cargo test -- --ignored live_search
    fn live_search() {
        let t = search_text("rust programming language release").unwrap();
        println!("{t}");
        assert!(t.contains("[1]") && t.contains("http"));
    }
}

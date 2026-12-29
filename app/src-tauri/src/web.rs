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

// ---------------------------------------------------------------- for the PC assistant: short, for a small model

/// The results it saw last. It reads pages by their number only, so nothing it read can send it to an address of its own.
static SEEN: std::sync::Mutex<Vec<Hit>> = std::sync::Mutex::new(Vec::new());

/// About something that just happened: then the dated headlines are needed, whether the model asked for them or not.
pub fn is_recent(text: &str) -> bool {
    text.to_lowercase().split(|c: char| !c.is_alphanumeric()).any(|w| matches!(w, "score" | "scores" | "won" | "win" | "wins" | "lost" | "game" | "match" | "latest" | "newest" | "news" | "today" | "yesterday" | "tonight" | "standings"))
}

pub fn for_assistant(query: &str, news: bool) -> Result<String, String> {
    let mut dated = if news { headlines(query).unwrap_or_default() } else { vec![] };
    // headlines alone rarely hold a score or a detail, so the ordinary results come with them
    let hits = search(query, if dated.is_empty() { 6 } else { 4 });
    let hits = match hits {
        Err(e) if dated.is_empty() => return Err(e),
        h => h.unwrap_or_default(),
    };
    let first = dated.len();
    dated.extend(hits);
    let today = chrono::Local::now().format("%A, %B %-d, %Y");
    let mut out = if first > 0 { format!("Today is {today}. The latest game or event is the one with the newest date. Newest headlines:") } else { format!("Today is {today}. Web results:") };
    for (i, h) in dated.iter().enumerate() {
        if i == first && first > 0 {
            out.push_str("\nWeb results:");
        }
        let site = h.url.split('/').nth(2).unwrap_or("").trim_start_matches("www.");
        out.push_str(&format!("\n{}. {}{}{}", i + 1, h.title.chars().take(160).collect::<String>(), if i < first { String::new() } else { format!(" ({site})") },
            if h.snippet.is_empty() { String::new() } else { format!(": {}", h.snippet.chars().take(320).collect::<String>()) }));
    }
    *SEEN.lock().unwrap_or_else(|e| e.into_inner()) = dated;
    Ok(out)
}

/// The parts of a page that have to do with the question.
pub fn page_for_assistant(number: usize, question: &str) -> Result<String, String> {
    let hit = SEEN.lock().unwrap_or_else(|e| e.into_inner()).get(number.wrapping_sub(1)).cloned().ok_or("that number isn't in the newest results. Call web_search first")?;
    if hit.url.contains("//news.google.com/") {
        return Err("a headline can't be opened. Read one of the web results instead, or search for the headline's words without news".into());
    }
    let (title, text) = crate::browser::fetch_text(&hit.url)?;
    Ok(format!("{title}\n{}", fitting(&text, question, 6_000)))
}
/// The start of a text, and the lines around the question's words, in their order.
fn fitting(text: &str, question: &str, most: usize) -> String {
    if text.chars().count() <= most {
        return text.to_string();
    }
    let words: Vec<String> = question.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| w.chars().count() > 3).map(str::to_string).collect();
    let lines: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).collect();
    let mut score: Vec<(usize, usize)> = lines.iter().enumerate().map(|(i, l)| {
        let l = l.to_lowercase();
        (words.iter().filter(|w| l.contains(w.as_str())).count() * 3 + usize::from(i < 12) * 2 + usize::from(l.chars().any(|c| c.is_ascii_digit())), i)
    }).collect();
    // a line's neighbours matter as well
    let near: Vec<usize> = (0..score.len()).map(|i| score[i].0 * 2 + score.get(i.wrapping_sub(1)).map_or(0, |s| s.0) + score.get(i + 1).map_or(0, |s| s.0)).collect();
    score.iter_mut().enumerate().for_each(|(i, s)| s.0 = near[i]);
    score.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
    let (mut take, mut size) = (vec![], 0);
    for (_, i) in score {
        let n = lines[i].chars().count().min(800) + 1;
        if size + n > most {
            break;
        }
        size += n;
        take.push(i);
    }
    take.sort_unstable();
    take.iter().map(|i| lines[*i].chars().take(800).collect::<String>()).collect::<Vec<_>>().join("\n")
}

/// Google News' public feed: headlines with their source and time, no key.
fn headlines(query: &str) -> Result<Vec<Hit>, String> {
    let q = query.trim();
    let url = if q.is_empty() || ["news", "latest news", "top news", "today's news", "news today", "headlines"].contains(&q.to_lowercase().as_str()) { "https://news.google.com/rss".to_string() }
        else { format!("https://news.google.com/rss/search?q={}+when:7d", enc(q)) };
    let t = agent().get(&url).call().and_then(|mut r| r.body_mut().read_to_string()).map_err(|e| e.to_string())?;
    Ok(parse_feed(&t, 8))
}
fn parse_feed(xml: &str, max: usize) -> Vec<Hit> {
    let part = |i: &str, tag: &str| {
        let a = i.find(&format!("<{tag}>"))? + tag.len() + 2;
        Some(unhtml(&i[a..a + i[a..].find(&format!("</{tag}>"))?].replace("<![CDATA[", "").replace("]]>", "")))
    };
    let mut v: Vec<(i64, Hit)> = xml.split("<item>").skip(1).filter_map(|i| {
        let d = chrono::DateTime::parse_from_rfc2822(&part(i, "pubDate")?).ok()?;
        Some((d.timestamp(), Hit { title: format!("{} ({})", part(i, "title")?, d.with_timezone(&chrono::Local).format("%A, %B %-d, %-I:%M %p")), url: part(i, "link")?, snippet: String::new() }))
    }).take(40).collect();
    // the feed puts what fits best first; of those, the newest
    v.truncate(max * 2);
    v.sort_by_key(|x| std::cmp::Reverse(x.0));
    v.into_iter().take(max).map(|x| x.1).collect()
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
    fn what_needs_headlines() {
        assert!(is_recent("who won the last lakers game") && is_recent("Any news?") && !is_recent("price of milk") && !is_recent("who wrote dune"));
    }

    #[test]
    fn headlines_with_their_time() {
        let item = |t: &str, d: &str| format!("<item><title>{t}</title><link>https://news.example/{}</link><pubDate>{d}</pubDate></item>", t.len());
        let h = parse_feed(&format!("<rss><title>x</title>{}{}{}</rss>", item("Old &amp; dull", "Mon, 21 Dec 2026 10:00:00 GMT"), item("New", "Mon, 28 Dec 2026 10:00:00 GMT"), item("No date", "soon")), 5);
        assert_eq!(h.len(), 2);
        assert!(h[0].title.starts_with("New (Monday, December 28") && h[1].title.starts_with("Old & dull (") && h[0].url == "https://news.example/3", "{h:?}");
    }

    #[test]
    fn keeps_the_fitting_part_of_a_long_page() {
        let mut lines: Vec<String> = (0..400).map(|i| format!("filler line number {i} about nothing at all")).collect();
        lines[300] = "The museum closes at 6 pm on Sundays".into();
        let t = fitting(&lines.join("\n"), "when does the museum close on sunday", 2_000);
        assert!(t.contains("closes at 6 pm") && t.chars().count() <= 2_000 && t.starts_with("filler line number 0"));
        assert_eq!(fitting("short", "x", 100), "short");
    }

    #[test]
    #[ignore] // reaches the internet
    fn live_for_assistant() {
        for (q, news) in [("Lakers last game score", true), ("news", true), ("price of a gallon of milk", false)] {
            println!("{}\n", for_assistant(q, news).unwrap());
        }
        println!("{}", page_for_assistant(1, "price of milk").unwrap());
    }

    #[test]
    #[ignore] // reaches the internet: cargo test -- --ignored live_search
    fn live_search() {
        let t = search_text("rust programming language release").unwrap();
        println!("{t}");
        assert!(t.contains("[1]") && t.contains("http"));
    }
}

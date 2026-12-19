//! Markdown -> HTML for assistant messages, with syntax-highlighted code blocks.
//! Model output is untrusted: raw HTML is escaped (never passed through), links get no navigation
//! target (the UI blocks them), and images are shown as text so nothing is fetched from the network.

use pulldown_cmark::{html, CodeBlockKind, CowStr, Event, Options, Parser, Tag, TagEnd};
use std::sync::OnceLock;
use syntect::highlighting::ThemeSet;
use syntect::html::{css_for_theme_with_class_style, ClassStyle, ClassedHTMLGenerator};
use syntect::parsing::SyntaxSet;
use syntect::util::LinesWithEndings;

const STYLE: ClassStyle = ClassStyle::SpacedPrefixed { prefix: "hl-" };

fn syntaxes() -> &'static SyntaxSet {
    static S: OnceLock<SyntaxSet> = OnceLock::new();
    S.get_or_init(SyntaxSet::load_defaults_newlines)
}

/// CSS for the highlighter's classes (dark theme), injected once by the UI.
pub fn code_css() -> String {
    let themes = ThemeSet::load_defaults();
    css_for_theme_with_class_style(&themes.themes["base16-ocean.dark"], STYLE).unwrap_or_default()
}

pub fn escape(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => o.push_str("&amp;"),
            '<' => o.push_str("&lt;"),
            '>' => o.push_str("&gt;"),
            '"' => o.push_str("&quot;"),
            '\'' => o.push_str("&#39;"),
            _ => o.push(c),
        }
    }
    o
}

/// Map common fence labels to names syntect knows.
fn lookup_token(lang: &str) -> &str {
    match lang {
        "rs" => "rust",
        "py" | "python3" => "python",
        "js" | "jsx" | "mjs" | "ts" | "tsx" | "typescript" => "javascript",
        "sh" | "shell" | "zsh" | "console" => "bash",
        "c++" | "cc" | "hpp" => "cpp",
        "yml" => "yaml",
        "ps1" | "powershell" | "pwsh" => "bash", // no PowerShell grammar in syntect's default set
        "html" | "xml" => "html",
        other => other,
    }
}

fn highlight(code: &str, lang: &str) -> String {
    let ss = syntaxes();
    let token = lookup_token(lang);
    let syntax = (!token.is_empty())
        .then(|| ss.find_syntax_by_token(token))
        .flatten()
        .unwrap_or_else(|| ss.find_syntax_plain_text());
    let mut gen = ClassedHTMLGenerator::new_with_class_style(syntax, ss, STYLE);
    for line in LinesWithEndings::from(code) {
        if gen.parse_html_for_line_which_includes_newline(line).is_err() {
            return escape(code);
        }
    }
    gen.finalize()
}

fn code_block_html(code: &str, lang: &str) -> String {
    let label = if lang.is_empty() { "code".to_string() } else { escape(lang) };
    format!(
        "<div class=\"codeblock\"><div class=\"code-head\"><span class=\"lang\">{label}</span>\
         <button class=\"copy-code\" type=\"button\">Copy</button></div><pre><code>{}</code></pre></div>",
        highlight(code, lang)
    )
}

pub fn render(text: &str) -> String {
    let opts = Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS;
    let mut events: Vec<Event> = Vec::new();
    let mut in_code: Option<(String, String)> = None; // (lang, accumulated code)

    for ev in Parser::new_ext(text, opts) {
        if let Some((_, buf)) = in_code.as_mut() {
            match ev {
                Event::Text(t) => buf.push_str(&t),
                Event::End(TagEnd::CodeBlock) => {
                    let (lang, code) = in_code.take().unwrap();
                    events.push(Event::Html(CowStr::from(code_block_html(&code, &lang))));
                }
                _ => {}
            }
            continue;
        }
        match ev {
            Event::Start(Tag::CodeBlock(kind)) => {
                let lang = match kind {
                    CodeBlockKind::Fenced(info) => info.split_whitespace().next().unwrap_or("").to_lowercase(),
                    CodeBlockKind::Indented => String::new(),
                };
                in_code = Some((lang, String::new()));
            }
            // never pass the model's raw HTML through
            Event::Html(h) | Event::InlineHtml(h) => events.push(Event::Text(h)),
            // images: show the alt text instead of loading anything
            Event::Start(Tag::Image { .. }) => events.push(Event::Text(CowStr::from("[image: "))),
            Event::End(TagEnd::Image) => events.push(Event::Text(CowStr::from("]"))),
            other => events.push(other),
        }
    }
    // a code fence still open while streaming: render what we have so far
    if let Some((lang, code)) = in_code.take() {
        events.push(Event::Html(CowStr::from(code_block_html(&code, &lang))));
    }
    let mut out = String::new();
    html::push_html(&mut out, events.into_iter());
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn highlights_fenced_code_with_copy_button() {
        let h = render("Here:\n\n```rust\nfn main() { println!(\"hi\"); }\n```\n");
        assert!(h.contains("class=\"codeblock\""));
        assert!(h.contains("copy-code"));
        assert!(h.contains(">rust<"));
        assert!(h.contains("hl-"), "expected syntect classes: {h}");
    }

    #[test]
    fn escapes_raw_html() {
        let h = render("<script>alert(1)</script> and <img src=x onerror=alert(1)>");
        assert!(!h.contains("<script>"));
        assert!(!h.contains("<img"));
        assert!(h.contains("&lt;script&gt;"));
    }

    #[test]
    fn images_become_text() {
        let h = render("![logo](http://example.com/a.png)");
        assert!(!h.contains("<img"));
        assert!(h.contains("[image: logo]"));
    }

    #[test]
    fn unclosed_fence_while_streaming() {
        let h = render("```python\ndef f():\n    return 1");
        assert!(h.contains("codeblock"));
        assert!(h.contains("return"));
    }

    #[test]
    fn code_inside_block_is_escaped() {
        let h = render("```html\n<b>x</b>\n```");
        assert!(!h.contains("<b>x</b>"));
    }

    #[test]
    fn tables_and_inline_code() {
        let h = render("| a | b |\n|---|---|\n| 1 | `x` |");
        assert!(h.contains("<table>"));
        assert!(h.contains("<code>x</code>"));
    }

    #[test]
    fn css_is_generated() {
        assert!(code_css().contains(".hl-"));
    }
}

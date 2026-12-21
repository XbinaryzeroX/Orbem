//! The saved Markdown is both the visible summary and the next chat's context.
//! Only Orbem assembles the pinned prefix. The model can suggest additions.

use serde_json::{json, Value};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

pub const HEADER: &str = "## Earlier in this conversation (compacted)\n\
Continue from this summary. Later updates supersede earlier entries.\n\n";

pub const PROMPT: &str = "Write a brief handoff for continuing this chat. Read the user messages since the last handoff carefully, especially the last user request before this one. The app keeps all existing Pinned lines automatically. Never copy them into your answer. Do not call tools or invent facts. Output only the following two Markdown sections.

## New pins
Quote every NEW user requirement or prohibition verbatim, including negative instructions. Add only new durable facts needed to resume: goal, decisions with reasons, essential file/task state. One short bullet per fact, no labels or repetition. Mark corrections explicitly. If there are no additions leave this section blank. If there are no prior pins, include durable facts from the entire chat.

## Progress
Merge earlier progress and new work into a short paragraph. Start with the next action and open tasks, then what was completed, tested or blocked. Keep essential paths, identifiers and short errors. Replace raw tool output, file contents and fetched pages with a path, URL or command to retrieve them.";

const PINNED: &str = "## Pinned\n";
const PROGRESS: &str = "\n## Progress\n";
const NOTICE: &str = "\n\n_(Progress shortened to fit the context budget.)_";

pub fn budget(ctx: u32) -> u32 {
    (ctx / 4).min(2_048)
}

/// Shared by /compact and the agent between completed tool batches.
pub fn summarize(
    port: u16, mut body: Value, pinned: &str, limit: u32,
    stop: &AtomicBool, stall: Duration, mut progress: impl FnMut(u64, u64, u64),
) -> Result<(String, u64), String> {
    body["stream"] = json!(true);
    body["stream_options"] = json!({"include_usage": true});
    body["return_progress"] = json!(true);
    body["timings_per_token"] = json!(true);
    body["max_tokens"] = json!(limit);
    body["temperature"] = json!(0.0);
    body["chat_template_kwargs"] = json!({"enable_thinking":false});
    if body["tools"].is_array() { body["tool_choice"] = json!("none"); }
    let mut reply = String::new();
    let mut length_hit = false;
    let mut prompt = 0;
    let mut last = Instant::now();
    tauri::async_runtime::block_on(crate::inference::receive(port, body.to_string(), stop, stall, |v| {
        let p = &v["prompt_progress"];
        if !p.is_null() || last.elapsed().as_millis() >= 500 {
            last = Instant::now();
            progress(p["processed"].as_u64().unwrap_or(0) + p["cache"].as_u64().unwrap_or(0),
                p["total"].as_u64().unwrap_or(0), v["timings"]["predicted_n"].as_u64().unwrap_or(0));
        }
        let choice = &v["choices"][0];
        reply.push_str(choice["delta"]["content"].as_str().unwrap_or(""));
        length_hit |= choice["finish_reason"] == "length";
        prompt = v["usage"]["prompt_tokens"].as_u64().unwrap_or(prompt);
        Ok(())
    }))?;
    let text = assemble(pinned, &reply, length_hit, limit, |s| {
        if stop.load(Ordering::Relaxed) { None } else { crate::llama::count_tokens(port, s) }
    })?;
    Ok((text, prompt))
}

/// Old, free-form summaries remain visible to the model for the first migration.
pub fn pins(summary: &str) -> &str {
    summary.strip_prefix(PINNED)
        .and_then(|s| s.split_once(PROGRESS))
        .map_or("", |(p, _)| p.trim_end())
}

pub fn assemble(
    previous: &str,
    reply: &str,
    length_hit: bool,
    limit: u32,
    count: impl Fn(&str) -> Option<u32>,
) -> Result<String, String> {
    let reply = reply.rsplit_once("</think>").map_or(reply, |(_, s)| s);
    let mut lines = reply.trim().lines();
    let heading = lines.next().unwrap_or_default().trim_end();
    if !heading.eq_ignore_ascii_case("## New pins") && !heading.eq_ignore_ascii_case(PINNED.trim()) {
        return Err("the model omitted the pins heading. Try /compact again".into());
    }
    let mut pinned = previous.to_owned();
    loop {
        let line = lines.next().ok_or("the model omitted the progress section. Try /compact again")?.trim();
        if line.eq_ignore_ascii_case(PROGRESS.trim()) {
            break;
        }
        if !line.is_empty() && !pinned.lines().any(|old| old == line) {
            if !pinned.is_empty() {
                pinned.push('\n');
            }
            pinned.push_str(line);
        }
    }
    let progress = lines.collect::<Vec<_>>().join("\n");
    let progress = progress.trim();
    if progress.is_empty() {
        return Err("the model returned empty progress".into());
    }
    let prefix = format!("{PINNED}{pinned}\n{PROGRESS}");
    // Measure the complete rendered text. Counts of separate pieces don't
    // necessarily add up at token boundaries.
    let fits = |summary: &str| {
        count(&format!("{HEADER}{summary}"))
            .map(|n| n <= limit)
            .ok_or("could not verify the summary size with the model tokenizer")
    };
    let full = format!("{prefix}{progress}{}", if length_hit { NOTICE } else { "" });
    if fits(&full)? {
        return Ok(full);
    }

    // Only keep candidates actually measured to fit. Search on UTF-8 boundaries
    // and include the warning in every measurement, even on a server length stop.
    let ends: Vec<_> = progress.char_indices().map(|(i, _)| i).collect();
    let (mut low, mut high) = (1, ends.len());
    let mut best = None;
    while low < high {
        let mid = low + (high - low) / 2;
        let candidate = format!("{prefix}{}{NOTICE}", progress[..ends[mid]].trim_end());
        if fits(&candidate)? {
            best = Some(candidate);
            low = mid + 1;
        } else {
            high = mid;
        }
    }
    best.ok_or_else(|| format!("pinned facts leave no room in the {limit}-token summary. Try a larger context window or start a new chat"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore] // ORBEM_TEST_PORT must point to a separate local test server.
    fn live_tool_handoff() {
        let port = std::env::var("ORBEM_TEST_PORT").unwrap().parse().unwrap();
        let pinned = "- Never overwrite input.csv.";
        let body = json!({
            "messages": [
                {"role":"system","content":format!("{HEADER}## Pinned\n{pinned}\n\n## Progress\nThe parser is ready for tests.")},
                {"role":"user","content":"Check parse.rs and run the tests."},
                {"role":"assistant","content":"","tool_calls":[{"type":"function","id":"test1","function":{"name":"read_file","arguments":"{\"path\":\"parse.rs\"}"}}]},
                {"role":"tool","tool_call_id":"test1","content":"[Earlier tool output, 8000 chars, read_file for current contents]"},
                {"role":"user","content":format!("{PROMPT}\n\nThe task is still running. Include the next action.")}
            ],
            "id_slot":0, "cache_prompt":true, "tools":[{"type":"function","function":{
                "name":"read_file","description":"Read a file",
                "parameters":{"type":"object","properties":{"path":{"type":"string"}},"required":["path"]}
            }}]
        });
        let (summary, prompt) = summarize(port, body, pinned, 512, &AtomicBool::new(false),
            Duration::from_secs(90), |_,_,_| {}).unwrap();
        assert!(pins(&summary).starts_with(pinned));
        assert!(prompt > 0 && summary.contains(PROGRESS));
        let n = crate::llama::count_tokens(port, &format!("{HEADER}{summary}")).unwrap();
        assert!(n <= 512);
        println!("Tool handoff passed with {n} tokens from a {prompt}-token prompt.");
    }

    fn chars(text: &str) -> Option<u32> {
        Some(text.chars().count() as u32)
    }

    #[test]
    fn repeated_compaction_preserves_pins_and_replaces_progress() {
        let original = "- Never overwrite `résumé.csv`.\n- Keep  two spaces.";
        let first = format!("<think>scratch</think>\r\n## New Pins\r\n{original}\r\n\r\n## Progress\r\nOld work");
        let mut saved = assemble("", &first, false, 512, chars).unwrap();
        assert_eq!(pins(&saved), original);
        for n in 1..=10 {
            let reply = format!("## New pins\n- Keep  two spaces.\n- Save locally.\n\n## Progress\nStep {n}");
            saved = assemble(pins(&saved), &reply, false, 512, chars).unwrap();
            assert_eq!(pins(&saved), format!("{original}\n- Save locally."));
            assert_eq!(saved.split_once(PROGRESS).unwrap().1, format!("Step {n}"));
        }
        let next = assemble(pins(&saved), "## Pinned\n## Progress\nDone", false, 512, chars).unwrap();
        assert_eq!(pins(&next), pins(&saved));
        assert!(!next.contains("Step"));
    }

    #[test]
    fn limit_counts_header_pins_and_notice_with_unicode() {
        assert_eq!(budget(2_048), 512);
        assert_eq!(budget(524_288), 2_048);
        let rule = "- Do not delete 東京.txt";
        let reply = format!("## Pinned\n\n## Progress\n{}", "🦀漢字".repeat(500));
        for hit in [false, true] {
            let saved = assemble(rule, &reply, hit, 512, chars).unwrap();
            assert_eq!(pins(&saved), rule);
            assert_eq!(chars(&format!("{HEADER}{saved}")), Some(512));
            assert!(saved.contains("🦀漢字"));
            assert!(saved.ends_with(NOTICE));
        }
    }

    #[test]
    fn exact_fit_and_server_length_stop() {
        let reply = "## Pinned\n- Keep it.\n\n## Progress\nDone";
        let limit = chars(&format!("{HEADER}{reply}")).unwrap();
        assert_eq!(assemble("", reply, false, limit, chars).unwrap(), reply);
        assert_eq!(assemble("", reply, true, 512, chars).unwrap(), format!("{reply}{NOTICE}"));
    }

    #[test]
    fn no_unverified_or_partial_summary() {
        assert_eq!(pins("Old free-form summary"), "");
        let reply = "## Pinned\n- Keep this.\n## Progress\nStill working";
        assert!(assemble("", reply, false, 512, |_| None).is_err());
        assert!(assemble(&"x".repeat(512), reply, false, 512, chars).is_err());
        assert!(assemble("", reply, false, 200, |s| if s.ends_with(NOTICE) { None } else { Some(201) }).is_err());
        for bad in ["", "missing headings", "## Pinned\n- Keep this.", "## Pinned\n## Progress\n"] {
            assert!(assemble("", bad, false, 512, chars).is_err());
        }
    }
}

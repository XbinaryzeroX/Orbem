//! Limits shared by the main agent and its helpers, and prompt-only tool history.
use serde_json::{json, Value};
use std::collections::{HashMap, VecDeque};

/// A continuation is additional room for actual tool work, never a retry of a
/// previous request. The loop guard, user approvals and undo checkpoint survive.
#[derive(Default)]
pub struct Work {
    pub continuations: u32,
    pub completed: u32,
    pub compactions: u32,
    pub last_compact: Option<u32>,
    extended_at: u32,
}

impl Work {
    pub fn limits(&self, s: &crate::Settings) -> (u32, u32) {
        let rounds = 1 + self.continuations;
        (s.gguf_reply_tokens * rounds, s.gguf_tool_limit * rounds)
    }

    pub fn extend(&mut self, s: &crate::Settings, generated: u64, calls: u32, pending: usize) -> bool {
        if self.continuations >= s.gguf_code_continuations || self.completed <= self.extended_at {
            return false;
        }
        let (tokens, tools) = self.limits(s);
        let margin = (s.gguf_reply_tokens / 2).min(2048);
        if generated < tokens.saturating_sub(margin) as u64
            && calls.saturating_add(pending as u32) <= tools && calls < tools {
            return false;
        }
        self.extended_at = self.completed;
        self.continuations += 1;
        true
    }

    pub fn should_compact(&self, s: &crate::Settings, used: u32, ctx: u32, calls: u32) -> bool {
        if !s.auto_compact || calls == 0 || self.last_compact == Some(calls) {
            return false;
        }
        let urgent = used.saturating_add(2048) >= ctx;
        urgent || (used >= ctx * s.compact_percent / 100
            && self.last_compact.is_none_or(|n| calls.saturating_sub(n) >= 4))
    }
}

pub fn remaining(budget: u32, generated: u64, context: u32, prompt: u32) -> u32 {
    let left = (budget as u64).saturating_sub(generated) as u32;
    left.min(context.saturating_sub(prompt.saturating_add(64)))
}

/// Once tools are in use, keep part of the turn for a single closing answer.
/// The reserve is inside the configured ceiling and cannot be spent by helpers.
pub fn pass_budget(total: u32, left: u32, calls: u32, call_limit: u32) -> (u32, bool) {
    if calls == 0 {
        return (left, false);
    }
    let reserve = (total / 4).min(1024);
    if calls >= call_limit || left <= 2 * reserve {
        (left, true)
    } else {
        (left - reserve, false)
    }
}

#[derive(Default)]
pub struct Calls {
    pub count: u32,
    // An invalidated entry still occupies its position in the eight-call window.
    recent: VecDeque<Option<Attempt>>,
    consecutive_skips: u32,
}

struct Attempt {
    name: String,
    args: Value,
    ran: bool,
}

#[derive(Debug, PartialEq)]
pub enum Skip {
    Repeat,
    Loop,
    Limit,
}

impl Skip {
    pub fn message(&self) -> &'static str {
        match self {
            Self::Repeat => "NOT RUN: duplicate request. Use the previous results to make progress or choose a different step. Do not retry the same action.",
            Self::Loop => "NOT RUN: repeated requests made no progress. Summarize confirmed work and what remains.",
            Self::Limit => "NOT RUN: tool call limit reached. Summarize confirmed work and what remains.",
        }
    }
}

impl Calls {
    pub fn looped(&self) -> bool {
        self.consecutive_skips >= 3
    }

    /// Persistence mode starts over with another approach.
    pub fn forgive(&mut self) {
        self.consecutive_skips = 0;
    }

    // A command can be a build, test or other check whose inputs just changed.
    // Keep refusals and unrelated actions in the guard, including earlier writes.
    pub fn completed(&mut self, name: &str, args: &Value) {
        if name == "run_command" {
            if let Some(Some(last)) = self.recent.back_mut() {
                last.ran = true;
            }
        } else if matches!(name, "write_file" | "edit_file") {
            for slot in &mut self.recent {
                let Some(a) = slot else { continue };
                if (a.name == "run_command" && a.ran)
                    || (a.name == "read_file" && a.args["path"] == args["path"]) {
                    *slot = None;
                }
            }
        }
    }

    pub fn admit(&mut self, name: &str, args: &Value, limit: u32) -> Result<(), Skip> {
        if self.looped() {
            return Err(Skip::Loop);
        }
        if self.count >= limit {
            return Err(Skip::Limit);
        }
        // Skips spend a request, never earn a continuation, and cannot push
        // an earlier attempt out of the window by flooding it with duplicates.
        self.count += 1;
        if self.recent.iter().flatten().filter(|a| a.name == name && a.args == *args).count() >= 2 {
            self.consecutive_skips += 1;
            return Err(if self.looped() { Skip::Loop } else { Skip::Repeat });
        }
        self.consecutive_skips = 0;
        self.recent.push_back(Some(Attempt { name: name.to_owned(), args: args.clone(), ran: false }));
        if self.recent.len() > 8 {
            self.recent.pop_front();
        }
        Ok(())
    }
}

/// Keep recent results intact for follow-up edits. Replace older blobs in the
/// model's working copy only. Keep tool IDs paired, even in multi-call batches.
pub fn mask(messages: &mut [Value], keep: usize) {
    let mut remaining = messages.iter().filter(|m| m["role"] == "tool").count().saturating_sub(keep);
    if remaining == 0 {
        return;
    }
    let mut refs = HashMap::new();
    for m in messages {
        if m["role"] == "assistant" {
            if let Some(calls) = m.get_mut("tool_calls").and_then(Value::as_array_mut) {
                for call in calls.iter_mut().take(remaining) {
                    let id = call["id"].as_str().unwrap_or_default().to_string();
                    let f = &mut call["function"];
                    let name = f["name"].as_str().unwrap_or_default().to_owned();
                    let raw = f["arguments"].as_str().unwrap_or_default();
                    let args: Value = serde_json::from_str(raw).unwrap_or(Value::Null);
                    let mut short = json!({});
                    for key in ["path", "url", "query", "command", "title", "file"] {
                        if let Some(v) = args[key].as_str() {
                            short[key] = json!(v.chars().take(120).collect::<String>());
                            break;
                        }
                    }
                    if raw.len() > 256 {
                        short["_omitted"] = json!(true);
                        f["arguments"] = Value::String(short.to_string());
                    }
                    let fetch = match name.as_str() {
                        "read_file" | "write_file" | "edit_file" => "read_file for current contents",
                        "search_documents" => "search_documents to retrieve passages",
                        "read_page" => "read_page to fetch again",
                        _ => "see the tool card in chat",
                    };
                    refs.insert(id, fetch);
                }
            }
        } else if m["role"] == "tool" {
            let result = m["content"].as_str().unwrap_or_default();
            if result.len() > 256 && !result.starts_with("[Earlier tool output") {
                let fetch = refs.get(m["tool_call_id"].as_str().unwrap_or_default()).copied().unwrap_or("see tool card");
                let status = result.lines().next().unwrap_or_default();
                let status = if status.starts_with("Error") || status.starts_with("exit code")
                    || status.starts_with("NOT RUN") || status.starts_with("timed out") {
                    status.chars().take(96).collect::<String>()
                } else { String::new() };
                m["content"] = json!(format!("[Earlier tool output, {} chars, {fetch}] {status}", result.chars().count()));
            }
            remaining -= 1;
            if remaining == 0 {
                break;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn automatic_rounds_require_new_success_and_keep_the_loop_guard() {
        let mut s = crate::Settings::default();
        s.gguf_reply_tokens = 8192;
        s.gguf_tool_limit = 32;
        let mut w = Work::default();
        assert!(!w.extend(&s, 7900, 30, 0));
        w.completed = 16;
        assert!(!w.extend(&s, 3918, 16, 0));
        assert!(w.extend(&s, 6800, 18, 0));
        assert_eq!(w.limits(&s), (16384, 64));
        assert!(!w.extend(&s, 15000, 18, 0));
        w.completed += 1;
        assert!(w.extend(&s, 15000, 19, 0));
        w.completed += 1;
        assert!(!w.extend(&s, 24000, 20, 0));
        assert_eq!(w.limits(&s), (24576, 96));
        s.gguf_code_continuations = 0;
        let mut single = Work { completed:1, ..Work::default() };
        assert!(!single.extend(&s, 8100, 32, 1));
    }

    #[test]
    fn compact_between_steps_and_avoid_repeating_at_same_boundary() {
        let mut s = crate::Settings::default();
        let mut w = Work::default();
        assert!(!w.should_compact(&s, 40_000, 65_536, 0));
        assert!(!w.should_compact(&s, 38_000, 65_536, 3));
        assert!(w.should_compact(&s, 40_000, 65_536, 4));
        w.last_compact = Some(4);
        assert!(!w.should_compact(&s, 40_000, 65_536, 5));
        assert!(w.should_compact(&s, 65_000, 65_536, 5));
        assert!(w.should_compact(&s, 40_000, 65_536, 8));
        s.auto_compact = false;
        assert!(!w.should_compact(&s, 65_000, 65_536, 10));
    }

    #[test]
    fn tools_leave_room_for_an_answer() {
        assert_eq!(pass_budget(8192, 8192, 0, 32), (8192, false));
        // Reproduce the reported turn after 16 calls and 3,918 output tokens.
        assert_eq!(pass_budget(8192, 8192 - 3918, 16, 32), (3250, false));
        assert_eq!(pass_budget(8192, 1024, 17, 32), (1024, true));
        assert_eq!(pass_budget(8192, 4500, 32, 32), (4500, true));
        assert_eq!(pass_budget(4096, 1900, 10, 16), (1900, true));
        assert_eq!(pass_budget(256, 90, 1, 16), (90, true));
    }

    #[test]
    fn context_size_does_not_reset_the_shared_output_budget() {
        for ctx in [65_536, 1_048_576] {
            assert_eq!(remaining(4096, 0, ctx, 4000), 4096);
            assert_eq!(remaining(4096, 3500, ctx, 7000), 596);
            assert_eq!(remaining(4096, 4096, ctx, 7000), 0);
            assert_eq!(remaining(4096, 0, ctx, ctx - 320), 256);
        }
    }

    #[test]
    fn skip_a_repeat_and_allow_a_different_approach() {
        let mut calls = Calls::default();
        for n in [1, 2, 1, 2] {
            calls.admit("read_file", &json!({"path":n}), 16).unwrap();
        }
        assert_eq!(calls.admit("read_file", &json!({"path":1}), 16), Err(Skip::Repeat));
        assert_eq!(calls.admit("read_file", &json!({"path":2}), 16), Err(Skip::Repeat));
        calls.admit("other", &json!({}), 16).unwrap();
        assert_eq!(calls.count, 7);
        assert_eq!(calls.admit("read_file", &json!({"path":1}), 16), Err(Skip::Repeat));
        assert!(!calls.looped());
    }

    #[test]
    fn consecutive_duplicates_stop_execution_even_across_batches() {
        let mut calls = Calls::default();
        let args = json!({"command":"cargo test"});
        for expected in [Ok(()), Ok(()), Err(Skip::Repeat), Err(Skip::Repeat), Err(Skip::Loop)] {
            assert_eq!(calls.admit("run_command", &args, 32), expected);
        }
        assert!(calls.looped());
        assert_eq!(calls.admit("other", &json!({}), 64), Err(Skip::Loop));
        assert_eq!(calls.count, 5);
    }

    #[test]
    fn another_edit_allows_the_same_check_after_two_continuations() {
        let mut calls = Calls { count: 29, ..Default::default() };
        let cmd = json!({"command":"cargo test"});
        for (i, tool) in ["write_file", "write_file", "write_file", "edit_file"].iter().enumerate() {
            let change = json!({"path":"example.rs","content":format!("version {i}")});
            calls.admit(tool, &change, 96).unwrap();
            calls.completed(tool, &change);
            calls.admit("run_command", &cmd, 96).unwrap();
            calls.completed("run_command", &cmd);
        }
        assert_eq!(calls.count, 37);
        assert!(!calls.looped());
    }

    #[test]
    fn file_changes_keep_refusals_and_unrelated_repeats_guarded() {
        let mut calls = Calls::default();
        for _ in 0..2 {
            calls.admit("run_command", &json!({"command":"declined"}), 16).unwrap();
            calls.admit("read_file", &json!({"path":"a"}), 16).unwrap();
            calls.admit("read_file", &json!({"path":"b"}), 16).unwrap();
        }
        calls.admit("write_file", &json!({"path":"a"}), 16).unwrap();
        calls.completed("write_file", &json!({"path":"a"}));
        assert_eq!(calls.admit("run_command", &json!({"command":"declined"}), 16), Err(Skip::Repeat));
        assert_eq!(calls.admit("read_file", &json!({"path":"b"}), 16), Err(Skip::Repeat));
        calls.admit("read_file", &json!({"path":"a"}), 16).unwrap();
    }

    #[test]
    fn invalidating_command_history_does_not_extend_the_window() {
        let mut calls = Calls::default();
        for _ in 0..2 {
            calls.admit("list_files", &json!({}), 16).unwrap();
        }
        for n in 0..4 {
            let change = json!({"path":"a","content":n});
            calls.admit("run_command", &json!({"command":"cargo test"}), 16).unwrap();
            calls.completed("run_command", &json!({"command":"cargo test"}));
            calls.admit("write_file", &change, 16).unwrap();
            calls.completed("write_file", &change);
        }
        calls.admit("list_files", &json!({}), 16).unwrap();
    }

    #[test]
    fn tool_budget_remains_a_hard_limit() {
        let mut calls = Calls::default();
        calls.admit("a", &json!({}), 1).unwrap();
        assert_eq!(calls.admit("b", &json!({}), 1), Err(Skip::Limit));
        assert_eq!(calls.count, 1);
    }

    #[test]
    fn masks_results_and_large_arguments_without_breaking_pairs() {
        let data = "x".repeat(8000);
        let call = |id| json!({"id":id,"function":{"name":"write_file","arguments":json!({"path":"foo.rs","content":data}).to_string()}});
        let mut msgs = vec![
            json!({"role":"assistant","tool_calls":[call("a"),call("b")]}),
            json!({"role":"tool","tool_call_id":"a","content":data}),
            json!({"role":"tool","tool_call_id":"b","content":data}),
        ];
        let original = msgs.clone();
        mask(&mut msgs, 1);
        assert_eq!(msgs[0]["tool_calls"][1], original[0]["tool_calls"][1]);
        assert_eq!(msgs[2], original[2]);
        assert!(msgs[0]["tool_calls"][0].to_string().contains("foo.rs"));
        assert!(msgs[1]["content"].as_str().unwrap().contains("read_file"));
        mask(&mut msgs, 0);
        assert!(!json!(msgs).to_string().contains(&data));
        assert_eq!(msgs[1]["tool_call_id"], "a");
        let once = msgs.clone();
        mask(&mut msgs, 0);
        assert_eq!(msgs, once);
    }
}

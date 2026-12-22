//! Notices when a model goes round in circles while it writes, so the reply can be stopped and steered.

use std::collections::HashMap;

/// How often a sentence has to come back before it counts as going round.
pub const ANSWER: usize = 4;
pub const THINKING: usize = 3;

/// Watches one stream of text (an answer, the thinking, or a tool call's arguments).
pub struct Watch {
    text: String,
    checked: usize,
    /// repeats of a sentence that count; None: only exact copying in long runs (code and file contents)
    sentences: Option<usize>,
}

impl Watch {
    pub fn new(sentences: Option<usize>) -> Watch {
        Watch { text: String::new(), checked: 0, sentences }
    }
    /// Add new text. Some(n): it is stuck, and only the first n bytes are worth keeping.
    pub fn push(&mut self, t: &str) -> Option<usize> {
        self.text.push_str(t);
        if self.text.len() < self.checked + 240 {
            return None;
        }
        self.checked = self.text.len();
        self.sentences.and_then(|n| circling(&self.text, n)).or_else(|| copying(&self.text, if self.sentences.is_some() { 2_400 } else { 16_000 }))
    }
}

/// Lower-case words only, so punctuation and line breaks don't matter.
pub fn plain(s: &str) -> String {
    s.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(str::to_lowercase).collect::<Vec<_>>().join(" ")
}

/// The sentences outside code blocks that are long enough to mean something: (end position, words).
fn sentences(text: &str) -> Vec<(usize, String)> {
    let (mut out, mut at, mut code) = (vec![], 0, false);
    for line in text.split_inclusive('\n') {
        let start = at;
        at += line.len();
        if line.trim_start().starts_with("```") {
            code = !code;
            continue;
        }
        if code || line.trim_start().starts_with('|') {
            continue; // code and tables repeat for good reasons
        }
        let (mut from, bytes) = (0, line.as_bytes());
        for i in 0..bytes.len() {
            let stop = matches!(bytes[i], b'.' | b'!' | b'?') && bytes.get(i + 1).is_none_or(|b| b.is_ascii_whitespace());
            if stop || bytes[i] == b'\n' {
                let p = plain(&line[from..=i]);
                if p.split(' ').count() >= 5 {
                    out.push((start + i + 1, p));
                }
                from = i + 1;
            }
        }
    }
    out
}

/// Most of the last sentences were all written several times before.
fn circling(text: &str, times: usize) -> Option<usize> {
    const RECENT: usize = 12;
    let s = sentences(text);
    if s.len() < RECENT {
        return None;
    }
    let mut count: HashMap<&str, usize> = HashMap::new();
    let nth: Vec<usize> = s.iter().map(|(_, p)| {
        let n = count.entry(p).or_default();
        *n += 1;
        *n
    }).collect();
    let stale = s[s.len() - RECENT..].iter().filter(|(_, p)| count[p.as_str()] >= times).count();
    if stale * 4 < RECENT * 3 {
        return None;
    }
    // it went wrong where nothing new came for a few sentences in a row
    let from = (0..s.len()).find(|&i| nth[i..].iter().take(3).all(|&n| n > 1)).unwrap_or(s.len() - 1);
    Some(if from == 0 { 0 } else { s[from - 1].0 })
}

/// The end of the text is one piece copied over and over, whatever it is made of.
fn copying(text: &str, least: usize) -> Option<usize> {
    let b = text.as_bytes();
    if b.len() < least {
        return None;
    }
    for period in 1..=1_500.min(b.len() / 5) {
        let same = (0..b.len() - period).take_while(|i| b[b.len() - 1 - i] == b[b.len() - 1 - i - period]).count();
        if same + period >= least.max(period * 5) {
            let mut keep = b.len() - same;
            while !text.is_char_boundary(keep) {
                keep += 1;
            }
            return Some(keep);
        }
    }
    None
}

// ---------------------------------------------------------------- what the model is told

/// After `n` loops in one reply. `tools`: it can check things itself.
pub fn nudge(n: u32, tools: bool) -> &'static str {
    match (n, tools) {
        (0 | 1, true) => "You started repeating yourself, so I stopped you there. Don't go over the same ideas again. Pick the one thing you are \
            least sure of and check it with a single tool call: read the real file, setting, log or error message, or run a tiny test. \
            Decide from what it shows. If only I can check it, tell me exactly what to look at.",
        (_, true) => "You are going in circles again. Something you assumed is probably wrong. In at most 5 short lines, list only what you \
            confirmed with a tool, then do something you have not done yet in this task.",
        (_, false) => "You started repeating yourself, so I stopped you there. Don't go over it again: give me your best answer now, \
            briefly, and say what you are unsure of.",
    }
}
pub const GIVE_UP: &str = "You are still going in circles, so stop here. In a few lines, tell me: what you confirmed, what you tried that didn't \
work, your best guess at the cause, and what you need from me.";
/// Loops in one reply before it has to stop and report.
pub const MOST: u32 = 4;

#[cfg(test)]
mod tests {
    use super::*;

    /// Feeds text the way a model streams it; returns (position where it was stopped, bytes to keep).
    fn run(text: &str, w: Option<usize>) -> Option<(usize, usize)> {
        let mut watch = Watch::new(w);
        let mut at = 0;
        for part in text.split_inclusive(' ') {
            at += part.len();
            if let Some(keep) = watch.push(part) {
                return Some((at, keep));
            }
        }
        None
    }

    const A: &str = "Actually, let me try a different approach. Let me check if the issue is that the script is executing but the values are not being saved because the save node is configured incorrectly. Let me try using a different save node configuration or a different script format.\n\n";
    const B: &str = "Actually, I think the issue is that the script is executing but the values are not being set correctly because the script is modifying the message but the save node is not picking up the changes. Let me check the TB docs again for the correct script format.\n\n";

    #[test]
    fn stops_a_real_loop_early() {
        // the loop a user reported (one round in three says "completely different")
        let mut text = String::from("The telemetry arrives, but the attribute stays empty. I will look at the rule chain first.\n\n");
        let start = text.len();
        for i in 0..30 {
            text += &if i % 3 == 1 { A.replace("a different approach", "a completely different approach") } else { A.to_string() };
            text += B;
        }
        for times in [ANSWER, THINKING] {
            let (at, keep) = run(&text, Some(times)).expect("a loop");
            assert!(at < start + (A.len() + B.len()) * (times + 1), "stopped after {at} bytes");
            // the first round stays, the copies go
            assert!(keep >= start + A.len() && keep <= start + 2 * (A.len() + B.len()), "kept {keep}");
            assert!(text[..keep].matches("TB docs").count() <= 1);
        }
    }

    #[test]
    fn leaves_normal_writing_alone() {
        let steps: String = (1..80).map(|i| format!("Step {i} opens the panel number {i} and checks its cable. Then it writes the value {} into the log.\n", i * 7)).collect();
        assert_eq!(run(&steps, Some(ANSWER)), None);
        // a chorus, and a phrase that comes back between new thoughts
        let song: String = (0..3).map(|i| format!("Verse {i} tells another part of the story here.\nAnd this line is only in verse number {i}.\nWe sing the same old song tonight.\nWe sing it till the morning light.\nWe sing it for the ones we miss.\n")).collect();
        assert_eq!(run(&song, Some(ANSWER)), None);
        let think: String = (0..40).map(|i| format!("Let me look at the next file now. File {i} defines the type Thing{i} and exports {i} helpers. ")).collect();
        assert_eq!(run(&think, Some(THINKING)), None);
        // code blocks and tables repeat by nature
        let code = format!("Here it is:\n```c\n{}```\n", "    write_register(0x10, value); // set the next byte\n".repeat(20));
        assert_eq!(run(&code, Some(ANSWER)), None);
        assert_eq!(run(&"| one two three four five six |\n".repeat(40), Some(THINKING)), None);
    }

    #[test]
    fn stops_copying_of_any_kind() {
        let (_, keep) = run(&format!("Result: {}", "0, ".repeat(4000)), Some(ANSWER)).unwrap();
        assert!(keep < 20);
        let (_, keep) = run(&format!("```\n{}", "x = y; é\n".repeat(2000)), Some(ANSWER)).unwrap();
        assert!(keep < 30);
        // file contents get much more room
        let file = "<li>item</li>\n".repeat(300);
        assert_eq!(run(&file, None), None);
        assert!(run(&"<li>item</li>\n".repeat(3000), None).is_some());
        assert_eq!(Watch::new(Some(3)).push(""), None);
    }
}

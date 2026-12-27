//! Notices when a model goes round in circles while it writes, so the reply can be stopped and steered.

use std::collections::{HashMap, HashSet, VecDeque};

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

/// Nearly the same words, in any order.
fn near(a: &[&str], b: &[&str]) -> bool {
    let (mut x, mut y) = (a.to_vec(), b.to_vec());
    x.sort_unstable();
    y.sort_unstable();
    let (mut i, mut j, mut common) = (0, 0, 0);
    while i < x.len() && j < y.len() {
        match x[i].cmp(y[j]) {
            std::cmp::Ordering::Equal => { common += 1; i += 1; j += 1; }
            std::cmp::Ordering::Less => i += 1,
            std::cmp::Ordering::Greater => j += 1,
        }
    }
    common * 10 >= (x.len() + y.len()) * 4
}

/// The sentences outside code blocks with at least `least` words: (end position, words).
fn sentences(text: &str, least: usize) -> Vec<(usize, String)> {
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
                if !p.is_empty() && p.split(' ').count() >= least {
                    out.push((start + i + 1, p));
                }
                from = i + 1;
            }
        }
    }
    out
}

fn circling(text: &str, times: usize) -> Option<usize> {
    let s = sentences(text, 5);
    same_again(&s, times).or_else(|| reworded(&s, times + 1)).or_else(|| short_ones(text))
}

const RECENT: usize = 8;

/// The same few words over and over ("Let me continue.").
fn short_ones(text: &str) -> Option<usize> {
    let s = sentences(text, 2);
    let last = &s[s.len().checked_sub(RECENT)?..];
    let kinds: HashSet<&str> = last.iter().map(|(_, p)| p.as_str()).collect();
    if kinds.len() > 2 || !kinds.iter().all(|k| s.iter().filter(|(_, p)| p == k).count() >= 6) {
        return None;
    }
    s.iter().find(|(_, p)| kinds.contains(p.as_str())).map(|(end, _)| *end)
}

/// The same thoughts in slightly other words. A sentence with a word that is new in this text is never one of them.
fn reworded(s: &[(usize, String)], times: usize) -> Option<usize> {
    let s = &s[s.len().saturating_sub(300)..];
    if s.len() < RECENT {
        return None;
    }
    let words: Vec<Vec<&str>> = s.iter().map(|(_, p)| p.split(' ').collect()).collect();
    let mut known: HashSet<&str> = HashSet::new();
    let old: Vec<bool> = words.iter().map(|w| w.iter().fold(true, |all, x| !known.insert(x) && all)).collect();
    let copies = |i: usize| words[..i].iter().filter(|w| near(w, &words[i])).count();
    let stale = (s.len() - RECENT..s.len()).filter(|&i| old[i] && copies(i) + 1 >= times).count();
    if stale * 4 < RECENT * 3 {
        return None;
    }
    let from = (0..s.len()).find(|&i| (i..s.len()).take(3).all(|k| old[k] && copies(k) > 0)).unwrap_or(s.len() - 1);
    Some(if from == 0 { 0 } else { s[from - 1].0 })
}

/// Most of the last sentences were all written several times before.
fn same_again(s: &[(usize, String)], times: usize) -> Option<usize> {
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

// ---------------------------------------------------------------- from step to step

/// What the model said before its tool calls, to notice when it says the same again.
#[derive(Default)]
pub struct Said {
    last: VecDeque<String>,
    known: HashSet<String>,
}

impl Said {
    /// How many of its last messages said (nearly) this. A word it never used before makes a message new.
    pub fn again(&mut self, text: &str) -> usize {
        let p = plain(text);
        if p.is_empty() {
            return 0;
        }
        let words: Vec<&str> = p.split(' ').collect();
        let mut old = true;
        for w in &words {
            old &= !self.known.insert(w.to_string());
        }
        let n = if old { self.last.iter().filter(|l| near(&l.split(' ').collect::<Vec<_>>(), &words)).count() } else { 0 };
        self.last.push_back(p);
        if self.last.len() > 16 {
            self.last.pop_front();
        }
        n
    }
}

/// Whether the steps of a reply still bring anything new.
#[derive(Default)]
pub struct Rounds {
    seen: HashMap<String, u32>,
    idle: u32,
}

#[derive(Debug, PartialEq)]
pub enum Rut {
    /// several steps in a row brought nothing new
    Idle,
    /// the same failure once more, this many times now
    Same(u32),
}

/// A result without what changes from run to run by itself: times and line numbers.
fn steady(result: &str) -> String {
    let moves = |w: &&str| w.contains(|c: char| c.is_ascii_digit()) && (w.contains(['.', ':']) || w.trim_end_matches(|c: char| !c.is_alphanumeric()).ends_with('s'));
    result.split_whitespace().filter(|w| !moves(w)).collect::<Vec<_>>().join(" ")
}

impl Rounds {
    /// One finished step: (tool, arguments, result) of each call, and how often it had announced the same before.
    pub fn step(&mut self, calls: &[(&str, &str, &str)], announced: usize) -> Option<Rut> {
        // waiting for a command and using an app look the same each time without being stuck
        let calls: Vec<_> = calls.iter().filter(|(n, ..)| *n != "check_command" && !n.starts_with("pc_")).collect();
        if calls.is_empty() {
            return None;
        }
        let (mut fresh, mut worked, mut same) = (false, false, 0);
        for (name, args, result) in calls {
            let failed = result.starts_with("Error") || result.starts_with("timed out")
                || (result.starts_with("exit code") && result.lines().next() != Some("exit code 0"));
            let skipped = result.starts_with("NOT RUN");
            let r = steady(result);
            let n = self.seen.entry(format!("{name} {args} {r}")).or_default();
            *n += 1;
            fresh |= *n == 1 && !skipped;
            worked |= !failed && !skipped;
            if failed && r.split(' ').count() >= 6 {
                let n = self.seen.entry(format!("{name} failed {r}")).or_default();
                *n += 1;
                same = same.max(*n);
            }
        }
        if !fresh || (!worked && announced >= 4) { self.idle += 1 } else { self.idle = 0 }
        if self.idle >= 3 {
            self.idle = 0;
            return Some(Rut::Idle);
        }
        (same >= 4 && same % 4 == 0).then_some(Rut::Same(same))
    }
}

/// Orbem's own remarks in a reply are for the user. The model must not read them as its own words.
pub fn without_notices(text: &str) -> String {
    if !text.contains("_(Orbem: ") {
        return text.to_string();
    }
    text.split("\n\n").filter(|p| !(p.trim_start().starts_with("_(Orbem: ") && p.trim_end().ends_with(")_"))).collect::<Vec<_>>().join("\n\n")
}

// ---------------------------------------------------------------- what the model is told

pub const IDLE: &str = "Your last steps brought nothing new: the same calls with the same results. Repeating them will not change that. \
Use what you already know and do something you have not done yet in this task.";
pub const SAME_ERROR: &str = "This is the same failure as before, so your changes do not touch its cause. Stop changing the same spot. Read the \
whole error, find where it really comes from (another file, a setting, a version, a stale build), and test that one idea first.";
/// Persistence mode, instead of giving up: a really different attempt.
pub const RESTART: &str = "You are still going in circles, so drop this approach completely. In at most 5 short lines, write what is confirmed \
and which ideas failed. Then go on with a clearly different approach. If this one part can't be solved, leave it, finish everything else I \
asked for, and tell me about it at the end.";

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
    fn stops_reworded_and_short_loops() {
        // never the same sentence twice in a row, and nothing new either
        let a = ["now", "again", "once more", "carefully"];
        let mut text = String::from("I will fix the login page of the shop now, again, once more, carefully, and first check the server log for the error.\n\n");
        for i in 0..40 {
            text += &format!("Let me check the server log for the login error {}. I will {} fix the login page of the shop first.\n\n", a[i % 4], a[(i / 2) % 4]);
        }
        let (at, keep) = run(&text, Some(ANSWER)).expect("a loop");
        assert!(at < 1_700 && keep < 700, "stopped after {at}, kept {keep}");
        let (at, keep) = run(&"Let me continue.\n\n".repeat(60), Some(ANSWER)).expect("a loop");
        assert!(at < 500 && keep < 20, "stopped after {at}, kept {keep}");
    }

    #[test]
    fn hears_the_same_announcement_again() {
        let mut s = Said::default();
        assert_eq!(s.again("Let me check the config file for the port."), 0);
        assert_eq!(s.again("Let me check the main file for the port."), 0, "another file is news");
        assert_eq!(s.again("Now let me check the config file for the port."), 0, "one new word");
        assert!(s.again("Now, let me check the config file for the port:") >= 2);
        assert_eq!(s.again(""), 0);
        assert_eq!(s.again("Continuing."), 0);
        assert_eq!(s.again("Continuing…"), 1);
    }

    #[test]
    fn sees_steps_that_bring_nothing_new() {
        let mut r = Rounds::default();
        let a = ("read_file", "{\"path\":\"a\"}", "text of a");
        let b = ("read_file", "{\"path\":\"b\"}", "text of b");
        // reading two files in turns, over and over
        let got: Vec<_> = (0..8).map(|i| r.step(&[if i % 2 == 0 { a } else { b }], 0)).collect();
        assert_eq!(got.iter().position(|g| g == &Some(Rut::Idle)), Some(4), "{got:?}");
        // edits between runs are new each time, but the failure stays the same
        let mut r = Rounds::default();
        let mut seen = vec![];
        for i in 0..8 {
            assert_eq!(r.step(&[("edit_file", &format!("{{\"n\":{i}}}"), "Edited a.rs")], 0), None);
            seen.push(r.step(&[("run_command", "{}", &format!("exit code 1\nerror: cannot find type Foo in a.rs:{i} after 0.{i}s of building"))], 0));
        }
        assert_eq!(seen[3], Some(Rut::Same(4)));
        assert_eq!(seen[7], Some(Rut::Same(8)));
        // fewer failing tests each time is progress
        let mut r = Rounds::default();
        assert!((0..8).all(|i| r.step(&[("run_command", "{}", &format!("exit code 1\ntest result: FAILED. {} tests did not pass in the suite", 20 - i))], 0).is_none()));
        // waiting for a background command is not a loop
        let mut r = Rounds::default();
        assert!((0..20).all(|_| r.step(&[("check_command", "{}", "still running")], 0).is_none()));
    }

    #[test]
    fn its_own_remarks_stay_out_of_the_prompt() {
        assert_eq!(without_notices("Hello.\n\n_(Orbem: it was repeating itself, so it's trying something else.)_\n\nBye."), "Hello.\n\nBye.");
        assert_eq!(without_notices("Plain text"), "Plain text");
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

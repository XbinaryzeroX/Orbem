//! Finished work: what Orbem Code already did in each folder, so that new chats don't do it again and
//! a later fix doesn't quietly put back the code an earlier fix replaced.
//!
//! One JSON file per folder in <data folder>/worklog. An entry is one reply that changed files or ran
//! commands; a change is one edit of one file, kept as the lines it removed and added.

use crate::db::now_ms;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

const MAX_ENTRIES: usize = 60;
const MAX_CHANGES: usize = 200;
const MAX_LINES: usize = 60;
/// Back and forth this often within one reply: no more "make the same call again".
const MOST_TURNS: u32 = 2;

#[derive(Serialize, Deserialize, Clone, Default, Debug)]
#[serde(default)]
pub struct Entry {
    /// the reply's id, the same as its undo checkpoint
    pub id: String,
    pub conv: String,
    pub at: i64,
    pub asked: String,
    pub did: String,
    pub files: Vec<String>,
    pub ran: Vec<String>,
    /// the folder's check command: passed, failed, or not run
    pub checked: Option<bool>,
    pub undone: bool,
}

#[derive(Serialize, Deserialize, Clone, Default, Debug)]
#[serde(default)]
pub struct Change {
    pub id: u64,
    pub reply: String,
    pub conv: String,
    pub at: i64,
    pub file: String,
    pub why: String,
    pub created: bool,
    /// fingerprint of the whole file before this change; empty when the change created it
    pub before: String,
    pub removed: Vec<String>,
    pub added: Vec<String>,
    /// how many reversals led to this change
    pub turns: u32,
    /// reversed on purpose later: no longer protected
    pub over: bool,
}

#[derive(Serialize, Deserialize, Clone, Default, Debug)]
#[serde(default)]
pub struct Log {
    pub folder: String,
    pub entries: Vec<Entry>,
    pub changes: Vec<Change>,
    /// the id of the newest change
    pub next: u64,
}

/// One writer at a time (a reply, an undo and the settings page can overlap).
static LOCK: Mutex<()> = Mutex::new(());

fn locked() -> std::sync::MutexGuard<'static, ()> {
    LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

/// FNV-1a: small, and the same on every version of Orbem (Rust's own hasher doesn't promise that).
fn fingerprint(s: &str) -> String {
    let h = s.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ u64::from(b)).wrapping_mul(0x100_0000_01b3));
    format!("{h:016x}")
}
fn unix(s: &str) -> String {
    s.replace("\r\n", "\n")
}
fn same_name(a: &str, b: &str) -> bool {
    if cfg!(windows) { a.eq_ignore_ascii_case(b) } else { a == b }
}
fn clip(s: &str, most: usize) -> String {
    if s.chars().count() <= most { s.to_string() } else { format!("{}…", s.chars().take(most - 1).collect::<String>().trim_end()) }
}
/// One line of plain words, without Markdown signs.
fn plain(s: &str, most: usize) -> String {
    let s: String = s.chars().filter(|c| !matches!(c, '*' | '`' | '#')).collect();
    clip(&s.split_whitespace().collect::<Vec<_>>().join(" "), most)
}
fn when(at: i64) -> String {
    match (now_ms() - at).max(0) / 86_400_000 {
        0 => "today".into(),
        1 => "yesterday".into(),
        n => format!("{n} days ago"),
    }
}

/// The lines that went away and the lines that are new, trimmed, without blank ones.
fn difference(old: &str, new: &str) -> (Vec<String>, Vec<String>) {
    let lines = |s: &str| s.lines().map(|l| l.trim().to_string()).filter(|l| !l.is_empty()).collect::<Vec<_>>();
    let (old, new) = (lines(old), lines(new));
    let minus = |a: &[String], b: &[String]| {
        let mut left = std::collections::HashMap::<&str, usize>::new();
        for l in b {
            *left.entry(l).or_default() += 1;
        }
        a.iter().filter(|l| match left.get_mut(l.as_str()) {
            Some(n) if *n > 0 => { *n -= 1; false }
            _ => true,
        }).cloned().collect::<Vec<_>>()
    };
    (minus(&old, &new), minus(&new, &old))
}
/// Lines that say something: a lone bracket comes and goes with every edit.
fn telling(lines: &[String]) -> Vec<&String> {
    lines.iter().filter(|l| l.chars().filter(|c| c.is_alphanumeric()).count() >= 3).collect()
}
/// Nearly all of `part` is in `all`.
fn mostly_in(part: &[&String], all: &[String]) -> bool {
    part.iter().filter(|l| all.contains(l)).count() * 5 >= part.len() * 4
}

// ---------------------------------------------------------------- the files

fn load(path: &Path) -> Option<Log> {
    serde_json::from_str(&std::fs::read_to_string(path).ok()?).ok()
}
fn all(dir: &Path) -> Vec<(PathBuf, Log)> {
    std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "json"))
        .filter_map(|p| load(&p).map(|l| (p, l))).collect()
}
/// Write the whole file or nothing. A log with nothing in it goes away.
fn save(path: &Path, log: &Log) -> Result<(), String> {
    let err = |e: std::io::Error| format!("work log: {e}");
    if log.entries.is_empty() && log.changes.is_empty() {
        return match std::fs::remove_file(path) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(err(e)),
            _ => Ok(()),
        };
    }
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(err)?;
    }
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, serde_json::to_string_pretty(log).map_err(|e| e.to_string())?).map_err(err)?;
    std::fs::rename(&tmp, path).map_err(err)
}
/// The log of one folder. Found by the folder's name inside the file, so logs from earlier versions count.
fn open(dir: &Path, folder: &str) -> (PathBuf, Log) {
    all(dir).into_iter().find(|(_, l)| same_name(&l.folder, folder)).unwrap_or_else(|| {
        let key = if cfg!(windows) { folder.to_ascii_lowercase() } else { folder.to_string() };
        (dir.join(format!("{}.json", fingerprint(&key))), Log { folder: folder.to_string(), ..Default::default() })
    })
}

/// Every folder's finished work, newest first (Settings → Finished work).
pub fn list(dir: &Path) -> Vec<Log> {
    let _guard = locked();
    let mut logs: Vec<Log> = all(dir).into_iter().map(|(_, mut l)| {
        l.entries.sort_by_key(|e| std::cmp::Reverse(e.at));
        l.changes.clear(); // the page doesn't show them
        l
    }).filter(|l| !l.entries.is_empty()).collect();
    logs.sort_by_key(|l| std::cmp::Reverse(l.entries[0].at));
    logs
}
/// Forget one reply's work in a folder, or (without an id) everything about the folder.
pub fn forget(dir: &Path, folder: &str, id: Option<&str>) -> Result<(), String> {
    let _guard = locked();
    let (path, mut log) = open(dir, folder);
    log.entries.retain(|e| id.is_some_and(|id| e.id != id));
    log.changes.retain(|c| id.is_some_and(|id| c.reply != id));
    save(&path, &log)
}
/// A chat was deleted: its work goes too. None: every chat was deleted.
pub fn forget_chat(dir: &Path, conv: Option<&str>) -> Result<(), String> {
    let _guard = locked();
    for (path, mut log) in all(dir) {
        let before = (log.entries.len(), log.changes.len());
        log.entries.retain(|e| conv.is_some_and(|c| e.conv != c));
        log.changes.retain(|x| conv.is_some_and(|c| x.conv != c));
        if before != (log.entries.len(), log.changes.len()) {
            save(&path, &log)?;
        }
    }
    Ok(())
}
/// The user took a reply's file changes back: keep the entry as a warning, stop protecting its code.
pub fn undone(dir: &Path, reply: &str) -> Result<(), String> {
    let _guard = locked();
    for (path, mut log) in all(dir) {
        let Some(e) = log.entries.iter_mut().find(|e| e.id == reply) else { continue };
        e.undone = true;
        log.changes.retain(|c| c.reply != reply);
        save(&path, &log)?;
    }
    Ok(())
}

// ---------------------------------------------------------------- one reply

/// One reply's view of its folder's log, and what the reply did so far.
pub struct Book {
    pub dir: PathBuf,
    pub folder: PathBuf,
    pub conv: String,
    pub reply: String,
    files: Vec<String>,
    ran: Vec<String>,
    checked: Option<bool>,
    /// calls that were held back once: the same call again goes through
    warned: HashSet<String>,
}

impl Book {
    pub fn new(dir: PathBuf, folder: PathBuf, conv: &str, reply: &str) -> Book {
        Book { dir, folder, conv: conv.into(), reply: reply.into(), files: vec![], ran: vec![], checked: None, warned: HashSet::new() }
    }
    fn open(&self) -> (PathBuf, Log) {
        open(&self.dir, &self.folder.display().to_string())
    }
    fn name(&self, file: &Path) -> String {
        file.strip_prefix(&self.folder).unwrap_or(file).display().to_string()
    }

    /// Would this edit put back what an earlier change replaced? Then the text for the model, instead of
    /// running it. `call` identifies the exact call: asked a second time, it is meant and goes through.
    pub fn holds_back(&mut self, file: &Path, old: &str, new: &str, call: &str) -> Option<String> {
        let name = self.name(file);
        let _guard = locked();
        let (_, log) = self.open();
        let c = self.reverses(&log, &name, old, new)?;
        let own = c.reply == self.reply;
        let time = if own { "earlier in this reply".to_string() } else { when(c.at) };
        if own && c.turns >= MOST_TURNS {
            return Some(format!("NOT RUN: you keep switching {name} between the same two versions, and neither one solves everything. Leave the \
                file as it is now. Work out what each version was meant to fix and write one change that does both, or use ask_user to tell \
                the user what conflicts."));
        }
        if !self.warned.insert(call.to_string()) {
            return None;
        }
        let show = |sign: char, lines: &[String]| lines.iter().take(12).map(|l| format!("{sign}{}\n", clip(l, 160))).collect::<String>();
        let diff = show('-', &c.removed) + &show('+', &c.added);
        Some(if c.turns == 0 {
            format!("NOT RUN yet: this would undo finished work. {name} was changed {time} for \"{}\":\n{diff}\nKeep that fix and solve the new \
                problem in another way. If undoing it really is right (the user asked for it, or you checked that it was wrong), make the same \
                call again.", c.why)
        } else {
            format!("NOT RUN yet: this goes back and forth. {name} was changed ({time}, \"{}\"), and now you are about to reverse that \
                again:\n{diff}\nEach version breaks what the other one fixed. Before you edit: say in one line what each version is for, then \
                make one change that keeps both working, and test both. If reversing it really is right, make the same call again.", c.why)
        })
    }

    /// The newest change that going from `old` to `new` would take back.
    fn reverses(&self, log: &Log, name: &str, old: &str, new: &str) -> Option<Change> {
        let (removed, added) = difference(old, new);
        if removed.is_empty() && added.is_empty() {
            return None;
        }
        let after = fingerprint(&unix(new));
        log.changes.iter().rev().filter(|c| !c.over && !c.created && same_name(&c.file, name)).find(|c| {
            // the file exactly as it was before that change. Within one reply that is often just tidying
            // up (a debug line goes in and out again), so there it only counts if old code comes back.
            if c.reply != self.reply && !c.before.is_empty() && c.before == after {
                return true;
            }
            let (back, gone) = (telling(&c.removed), telling(&c.added));
            !back.is_empty() && mostly_in(&back, &added) && mostly_in(&gone, &removed)
        }).cloned()
    }

    /// An edit went through: remember it with its reason.
    pub fn changed(&mut self, file: &Path, old: Option<&str>, new: &str, why: &str) -> Result<(), String> {
        let name = self.name(file);
        if !self.files.iter().any(|f| same_name(f, &name)) {
            self.files.push(name.clone());
        }
        let _guard = locked();
        let (path, mut log) = self.open();
        let turns = match old.and_then(|o| self.reverses(&log, &name, o, new)) {
            Some(c) => {
                if let Some(x) = log.changes.iter_mut().find(|x| x.id == c.id) {
                    x.over = true;
                }
                c.turns + 1
            }
            None => 0,
        };
        let (mut removed, mut added) = old.map(|o| difference(o, new)).unwrap_or_default();
        // half of a big rewrite would look like all of it: keep only its fingerprint
        if removed.len() > MAX_LINES || added.len() > MAX_LINES {
            (removed, added) = (vec![], vec![]);
        }
        log.next += 1;
        log.changes.push(Change { id: log.next, reply: self.reply.clone(), conv: self.conv.clone(), at: now_ms(), file: name, why: plain(why, 160),
            created: old.is_none(), before: old.map(|o| fingerprint(&unix(o))).unwrap_or_default(), removed, added, turns, over: false });
        let extra = log.changes.len().saturating_sub(MAX_CHANGES);
        log.changes.drain(..extra);
        save(&path, &log)
    }
    pub fn ran(&mut self, cmd: &str) {
        let cmd = plain_command(cmd);
        // looking around is not work
        let first = cmd.split_whitespace().next().unwrap_or("").to_ascii_lowercase();
        let looks = ["ls", "dir", "cat", "type", "pwd", "echo", "cd", "gc", "gci", "get-childitem", "get-content", "get-location", "test-path",
            "select-string", "write-output", "write-host", "where", "where.exe", "get-command", "get-process"].contains(&first.as_str());
        if !cmd.is_empty() && !looks && !self.ran.contains(&cmd) {
            self.ran.push(cmd);
            if self.ran.len() > 5 {
                self.ran.remove(0);
            }
        }
    }
    pub fn checked(&mut self, ok: bool) {
        self.checked = Some(ok);
    }

    pub fn changed_files(&self) -> usize {
        self.files.len()
    }

    /// The reply is over: write down what it was asked and what it did.
    pub fn finish(&self, asked: &str, answer: &str) -> Result<(), String> {
        if self.files.is_empty() && self.ran.is_empty() {
            return Ok(());
        }
        let _guard = locked();
        let (path, mut log) = self.open();
        let did = plain(answer, 321);
        log.entries.push(Entry { id: self.reply.clone(), conv: self.conv.clone(), at: now_ms(), asked: plain(asked, 200),
            did: if did.is_empty() { "Stopped before it could say what it did".into() } else { did },
            files: self.files.clone(), ran: self.ran.clone(), checked: self.checked, undone: false });
        let extra = log.entries.len().saturating_sub(MAX_ENTRIES);
        log.entries.drain(..extra);
        save(&path, &log)
    }

    /// For the system prompt: what other chats finished in this folder.
    pub fn earlier(&self) -> Option<String> {
        let _guard = locked();
        let (_, log) = self.open();
        let mut lines: Vec<String> = log.entries.iter().rev().filter(|e| e.conv != self.conv).take(12).map(line).collect();
        if lines.is_empty() {
            return None;
        }
        lines.reverse();
        Some(format!("FINISHED WORK in this folder, recorded by Orbem from earlier chats (oldest first):\n{}\nThis is done. Don't do it again, and \
            don't undo it while you work on something else. Look at the current files before you decide that something is missing or broken. When \
            you change a file listed here, keep what was fixed working and test that too.", lines.join("\n")))
    }
    /// For a compacted reply: what it did itself so far.
    pub fn so_far(&self) -> Option<String> {
        let _guard = locked();
        let (_, log) = self.open();
        let mut lines: Vec<String> = self.files.iter().map(|f| {
            let mut why: Vec<&str> = log.changes.iter().filter(|c| c.reply == self.reply && !c.over && same_name(&c.file, f)).map(|c| c.why.as_str()).collect();
            why.dedup();
            let from = why.len().saturating_sub(4);
            format!("- {f}: {}", why[from..].join("; "))
        }).collect();
        lines.extend(self.ran.iter().map(|c| format!("- ran fine: {c}")));
        if lines.is_empty() {
            return None;
        }
        Some(format!("\n\n## Done so far (recorded by Orbem, don't repeat or undo)\n{}", lines.join("\n")))
    }
    /// Next to a file the model reads: the last fixes other replies made in it.
    pub fn fixes_in(&self, file: &Path) -> Option<String> {
        let name = self.name(file);
        let _guard = locked();
        let (_, log) = self.open();
        let mut seen: Vec<String> = vec![];
        for c in log.changes.iter().rev().filter(|c| !c.over && !c.created && c.reply != self.reply && !c.why.is_empty() && same_name(&c.file, &name)) {
            let s = format!("{} ({})", c.why, when(c.at));
            if !seen.contains(&s) {
                seen.push(s);
            }
            if seen.len() == 2 {
                break;
            }
        }
        (!seen.is_empty()).then(|| format!("\n\n[Earlier fixes in this file, keep them working: {}]", seen.join("; ")))
    }
}

fn plain_command(cmd: &str) -> String {
    clip(&cmd.split_whitespace().collect::<Vec<_>>().join(" "), 180)
}
/// One finished reply as a line for the model.
fn line(e: &Entry) -> String {
    let mut s = format!("- {}: {}", when(e.at), clip(&e.asked, 160));
    if e.undone {
        s.push_str(" → the user took this back, so don't do it again without asking");
        return s;
    }
    s.push_str(&format!(" → {}", clip(&e.did, 200)));
    if !e.files.is_empty() {
        let more = e.files.len().saturating_sub(6);
        let names = e.files.iter().take(6).cloned().collect::<Vec<_>>().join(", ");
        s.push_str(&if more > 0 { format!(" [files: {names} and {more} more]") } else { format!(" [files: {names}]") });
    }
    if !e.ran.is_empty() {
        s.push_str(&format!(" [ran fine: {}]", e.ran.iter().rev().take(2).rev().map(|c| clip(c, 100)).collect::<Vec<_>>().join(", ")));
    }
    if e.checked == Some(false) {
        s.push_str(" [check still failed]");
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Tmp(PathBuf);
    impl Tmp {
        fn new() -> Tmp {
            Tmp(std::env::temp_dir().join(format!("orbem-worklog-{}", uuid::Uuid::new_v4())))
        }
        fn book(&self, conv: &str, reply: &str) -> Book {
            Book::new(self.0.join("worklog"), self.0.join("project"), conv, reply)
        }
        fn file(&self) -> PathBuf {
            self.0.join("project").join("save.rs")
        }
        fn log(&self) -> Log {
            open(&self.0.join("worklog"), &self.0.join("project").display().to_string()).1
        }
    }
    impl Drop for Tmp {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    const A: &str = "fn save() {\n    file.write_all(&buf)?;\n}\n";
    const B: &str = "fn save() {\n    write_atomic(&path, &buf)?;\n}\n";

    #[test]
    fn a_later_chat_cannot_quietly_undo_a_fix() {
        let t = Tmp::new();
        let mut one = t.book("c1", "r1");
        assert!(one.holds_back(&t.file(), A, B, "x").is_none());
        one.changed(&t.file(), Some(A), B, "Stop half-written saves").unwrap();
        one.finish("Saves get corrupted", "**Fixed** the save.").unwrap();

        let mut two = t.book("c2", "r2");
        let told = two.holds_back(&t.file(), B, A, "call").unwrap();
        assert!(told.starts_with("NOT RUN yet: this would undo finished work.") && told.contains("Stop half-written saves"));
        assert!(told.contains("-file.write_all(&buf)?;\n+write_atomic(&path, &buf)?;"));
        // another edit of the same file is fine
        assert!(two.holds_back(&t.file(), B, &B.replace("save()", "save_all()"), "other").is_none());
        // asked again: it is meant, and the old fix is no longer protected
        assert!(two.holds_back(&t.file(), B, A, "call").is_none());
        two.changed(&t.file(), Some(B), A, "Back to plain writes").unwrap();
        let log = t.log();
        assert_eq!((log.changes[0].over, log.changes[1].turns, log.next), (true, 1, 2));
    }

    #[test]
    fn switching_back_and_forth_ends() {
        let t = Tmp::new();
        let mut b = t.book("c1", "r1");
        b.changed(&t.file(), Some(A), B, "one").unwrap();
        assert!(b.holds_back(&t.file(), B, A, "1").unwrap().contains("earlier in this reply"));
        b.changed(&t.file(), Some(B), A, "two").unwrap();
        assert!(b.holds_back(&t.file(), A, B, "2").unwrap().contains("back and forth"));
        b.changed(&t.file(), Some(A), B, "three").unwrap();
        for _ in 0..3 {
            assert!(b.holds_back(&t.file(), B, A, "3").unwrap().starts_with("NOT RUN: you keep switching"));
        }
        // a new chat may still decide otherwise
        assert!(t.book("c2", "r2").holds_back(&t.file(), B, A, "4").unwrap().contains("make the same call again"));
    }

    #[test]
    fn tidying_up_in_the_same_reply_is_fine() {
        let t = Tmp::new();
        let mut b = t.book("c1", "r1");
        let debug = A.replace("}\n", "    println!(\"saved {}\", n);\n}\n");
        b.changed(&t.file(), Some(A), &debug, "Add a debug line").unwrap();
        assert!(b.holds_back(&t.file(), &debug, A, "1").is_none());
        // in a later chat the same lines are finished work; Windows line endings don't matter
        assert!(t.book("c2", "r2").holds_back(&t.file(), &debug, &A.replace('\n', "\r\n"), "2").is_some());
    }

    #[test]
    fn new_chats_hear_about_it_and_the_same_chat_does_not() {
        let t = Tmp::new();
        let mut b = t.book("c1", "r1");
        b.changed(&t.file(), Some(A), B, "Stop half-written saves").unwrap();
        b.ran("cargo test save");
        b.ran("ls -la");
        b.checked(false);
        assert!(b.so_far().unwrap().contains("- save.rs: Stop half-written saves\n- ran fine: cargo test save"));
        b.finish("Saves get\ncorrupted", &"long ".repeat(200)).unwrap();
        assert!(b.earlier().is_none() && b.fixes_in(&t.file()).is_none());
        let other = t.book("c2", "r2");
        let s = other.earlier().unwrap();
        assert!(s.contains("- today: Saves get corrupted → long") && s.contains("[files: save.rs] [ran fine: cargo test save] [check still failed]"), "{s}");
        assert_eq!(other.fixes_in(&t.file()).unwrap(), "\n\n[Earlier fixes in this file, keep them working: Stop half-written saves (today)]");
    }

    #[test]
    fn only_looking_leaves_no_entry() {
        let t = Tmp::new();
        let mut b = t.book("c1", "r1");
        b.ran("Get-ChildItem -Recurse");
        b.finish("What is in here?", "Three files.").unwrap();
        assert!(!t.0.join("worklog").exists());
    }

    #[test]
    fn undo_forget_and_deleted_chats() {
        let t = Tmp::new();
        let dir = t.0.join("worklog");
        for (conv, reply) in [("c1", "r1"), ("c2", "r2"), ("c3", "r3")] {
            let mut b = t.book(conv, reply);
            b.changed(&t.0.join("project").join(format!("{reply}.rs")), Some(A), B, "fix").unwrap();
            b.finish(&format!("ask {reply}"), "done").unwrap();
        }
        undone(&dir, "r1").unwrap();
        assert!(t.log().entries[0].undone && t.log().changes.iter().all(|c| c.reply != "r1"));
        assert!(t.book("new", "r9").earlier().unwrap().contains("ask r1 → the user took this back"));
        forget_chat(&dir, Some("c2")).unwrap();
        let folder = t.0.join("project").display().to_string();
        assert_eq!(list(&dir)[0].entries.iter().map(|e| e.id.as_str()).collect::<HashSet<_>>(), HashSet::from(["r1", "r3"]));
        forget(&dir, &folder, Some("r3")).unwrap();
        assert_eq!(list(&dir)[0].entries.len(), 1);
        forget(&dir, &folder, None).unwrap();
        assert!(list(&dir).is_empty() && std::fs::read_dir(&dir).unwrap().next().is_none());
    }

    #[test]
    fn reads_logs_from_earlier_versions() {
        // the shape v0.3.3 wrote, under a file name made another way
        let t = Tmp::new();
        let dir = t.0.join("worklog");
        std::fs::create_dir_all(&dir).unwrap();
        let folder = t.0.join("project").display().to_string();
        std::fs::write(dir.join("0123456789abcdef.json"), serde_json::json!({"folder": folder, "next": 7,
            "entries": [{"id": "r0", "conv": "c0", "at": now_ms() - 3 * 86_400_000, "asked": "Fix it", "did": "Fixed", "files": ["save.rs"], "ran": [], "checked": null, "undone": false}],
            "changes": [{"id": 7, "reply": "r0", "conv": "c0", "at": 0, "file": "save.rs", "why": "fix", "created": false, "before": "00ff00ff00ff00ff",
                "removed": ["file.write_all(&buf)?;"], "added": ["write_atomic(&path, &buf)?;"], "turns": 0, "over": false}]}).to_string()).unwrap();
        let mut b = t.book("c1", "r1");
        assert!(b.earlier().unwrap().contains("- 3 days ago: Fix it → Fixed [files: save.rs]"));
        assert!(b.holds_back(&t.file(), B, A, "x").is_some());
        b.changed(&t.file(), Some(B), &B.replace("save()", "save_all()"), "Rename").unwrap();
        assert_eq!((t.log().next, std::fs::read_dir(&dir).unwrap().count()), (8, 1));
    }
}

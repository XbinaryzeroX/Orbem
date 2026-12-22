//! Helpers behind the agent's tools: finding files by pattern, edits that forgive small copying slips,
//! "always allow" rules, commands that keep running in the background, and the task list.

use regex::{Regex, RegexBuilder};
use serde_json::Value;
use std::collections::BTreeMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

pub const SKIP_DIRS: &[&str] = &[".git", "node_modules", "target", ".venv", "__pycache__", "dist"];

// ---------------------------------------------------------------- files by pattern

/// A glob ("src/**/*.rs", "*.{ts,tsx}") as a regex over paths written with "/". A pattern without a
/// slash matches the file name in any folder.
pub fn glob(pattern: &str) -> Result<Regex, String> {
    let p = pattern.trim().replace('\\', "/");
    let p = p.trim_start_matches("./");
    if p.is_empty() {
        return Err("pattern is empty".into());
    }
    let mut re = String::from(if p.contains('/') { "^" } else { "(^|/)" });
    let (mut it, mut braces) = (p.chars().peekable(), 0);
    while let Some(c) = it.next() {
        match c {
            '*' if it.peek() == Some(&'*') => {
                it.next();
                if it.peek() == Some(&'/') {
                    it.next();
                    re.push_str("(.*/)?");
                } else {
                    re.push_str(".*");
                }
            }
            '*' => re.push_str("[^/]*"),
            '?' => re.push_str("[^/]"),
            '{' => {
                braces += 1;
                re.push('(');
            }
            '}' if braces > 0 => {
                braces -= 1;
                re.push(')');
            }
            ',' if braces > 0 => re.push('|'),
            _ => re.push_str(&regex::escape(&c.to_string())),
        }
    }
    re.push('$');
    RegexBuilder::new(&re).case_insensitive(cfg!(windows)).build().map_err(|_| format!("\"{pattern}\" is not a valid pattern"))
}

/// Every file under `dir` (skipping dependency and build folders) as (path, path relative to `dir` with "/").
/// Links are not followed, so the walk can't leave the folder or run in circles.
pub fn walk(dir: &Path, max: usize) -> Vec<(PathBuf, String)> {
    let (mut out, mut stack) = (vec![], vec![dir.to_path_buf()]);
    while let Some(d) = stack.pop() {
        let mut entries: Vec<_> = std::fs::read_dir(&d).into_iter().flatten().flatten().collect();
        entries.sort_by_key(|e| e.file_name());
        for e in entries {
            let Ok(t) = e.file_type() else { continue };
            if t.is_dir() {
                if !SKIP_DIRS.contains(&e.file_name().to_string_lossy().as_ref()) {
                    stack.push(e.path());
                }
            } else if t.is_file() {
                let p = e.path();
                let rel = p.strip_prefix(dir).unwrap_or(&p).to_string_lossy().replace('\\', "/");
                out.push((p, rel));
                if out.len() >= max {
                    return out;
                }
            }
        }
    }
    out
}

/// Files matching a pattern, most recently changed first.
pub fn find_files(dir: &Path, pattern: &str) -> Result<String, String> {
    let re = glob(pattern)?;
    let mut hits: Vec<_> = walk(dir, 100_000).into_iter().filter(|(_, rel)| re.is_match(rel))
        .map(|(p, rel)| (p.metadata().and_then(|m| m.modified()).ok(), rel)).collect();
    if hits.is_empty() {
        return Ok("no files match".into());
    }
    hits.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    let more = hits.len().saturating_sub(200);
    let mut out: Vec<String> = hits.into_iter().take(200).map(|h| h.1).collect();
    if more > 0 {
        out.push(format!("[… {more} more files left out: use a narrower pattern]"));
    }
    Ok(out.join("\n"))
}

/// What search_files looks for: plain text (any case) or a regular expression.
pub fn matcher(text: &str, regex: bool) -> Result<Regex, String> {
    if text.is_empty() {
        return Err("text is empty".into());
    }
    let pattern = if regex { text.to_string() } else { regex::escape(text) };
    RegexBuilder::new(&pattern).case_insensitive(true).size_limit(2_000_000).build()
        .map_err(|e| format!("not a valid regular expression: {}", e.to_string().lines().last().unwrap_or("")))
}

// ---------------------------------------------------------------- forgiving edits

fn indent(l: &str) -> &str {
    &l[..l.len() - l.trim_start().len()]
}

/// The model's old text isn't in the file exactly. If it matches one place when spaces at the line ends or
/// a different indentation are ignored, return the new file; the new text gets the file's indentation.
pub fn loose_replace(text: &str, old: &str, new: &str) -> Result<String, String> {
    let file: Vec<&str> = text.split('\n').collect();
    let strip = |s: &str| -> Vec<String> {
        let l: Vec<&str> = s.split('\n').collect();
        let a = l.iter().position(|x| !x.trim().is_empty()).unwrap_or(0);
        let b = l.iter().rposition(|x| !x.trim().is_empty()).map_or(0, |i| i + 1);
        l[a.min(b)..b].iter().map(|x| x.trim_end().to_string()).collect()
    };
    let (want, put) = (strip(old), strip(new));
    if want.is_empty() {
        return Err("old_text is empty".into());
    }
    if want.len() > file.len() {
        return Err("not found".into());
    }
    // (first line, indentation the model used, indentation in the file)
    let mut found: Vec<(usize, String, String)> = vec![];
    for i in 0..=file.len() - want.len() {
        let part = &file[i..i + want.len()];
        if part.iter().zip(&want).any(|(f, w)| f.trim() != w.trim()) {
            continue;
        }
        let (from, to) = (indent(&want[0]), indent(part[0]));
        // every line has to be shifted by the same amount: otherwise the structure differs, not just the margin
        let same = part.iter().zip(&want).all(|(f, w)| w.trim().is_empty() || indent(w).strip_prefix(from).is_some_and(|r| indent(f) == format!("{to}{r}")));
        if same {
            found.push((i, from.to_string(), to.to_string()));
        }
    }
    match found.len() {
        0 => Err(nearest(&file, &want)),
        1 => {
            let (i, from, to) = &found[0];
            let mut out: Vec<String> = file[..*i].iter().map(|s| s.to_string()).collect();
            out.extend(put.iter().map(|l| match l.strip_prefix(from.as_str()) {
                Some(rest) if !l.is_empty() => format!("{to}{rest}"),
                _ => l.clone(),
            }));
            out.extend(file[i + want.len()..].iter().map(|s| s.to_string()));
            Ok(out.join("\n"))
        }
        n => Err(format!("it matches {n} places when spacing is ignored: include more surrounding text")),
    }
}

/// Where the text the model wanted probably is, so its next try can copy it.
fn nearest(file: &[&str], want: &[String]) -> String {
    let score = |i: usize| want.iter().enumerate().filter(|(k, w)| !w.trim().is_empty() && file.get(i + k).is_some_and(|f| f.trim() == w.trim())).count();
    let best = (0..file.len()).map(|i| (score(i), i)).max_by_key(|&(s, i)| (s, std::cmp::Reverse(i)));
    match best {
        Some((s, i)) if s > 0 => {
            let part: Vec<&str> = file[i..].iter().take(want.len().min(12)).copied().collect();
            format!("not found. The closest text is at line {}:\n{}", i + 1, part.join("\n"))
        }
        _ => "not found".into(),
    }
}

// ---------------------------------------------------------------- "always allow" rules

/// The rule "Always allow" saves for a command: its first words for well-known read, build and test
/// commands ("cargo test"), otherwise exactly this command. None: this one always has to be asked.
pub fn command_rule(cmd: &str) -> Option<String> {
    let cmd = cmd.trim();
    if cmd.is_empty() || crate::agent::classify_command(cmd) == crate::agent::Risk::Block {
        return None;
    }
    if plain(cmd) {
        let w: Vec<&str> = cmd.split_whitespace().collect();
        const SUB: &[(&str, &[&str])] = &[
            ("git", &["status", "diff", "log", "show", "add", "commit", "blame"]),
            ("cargo", &["build", "check", "test", "run", "fmt", "clippy"]),
            ("dotnet", &["build", "test", "run"]),
            ("go", &["build", "test", "vet", "run", "fmt"]),
            ("npm", &["test", "start", "ls"]), ("pip", &["list", "show"]),
        ];
        const WHOLE: &[&str] = &["pytest", "ruff", "mypy", "eslint", "tsc"];
        if WHOLE.contains(&w[0]) {
            return Some(format!("{} *", w[0]));
        }
        if w.len() > 1 && SUB.iter().any(|(c, s)| *c == w[0] && s.contains(&w[1])) {
            return Some(format!("{} {} *", w[0], w[1]));
        }
        if w.len() > 2 && matches!(w[0], "npm" | "yarn" | "pnpm") && w[1] == "run" {
            return Some(format!("{} run {} *", w[0], w[2]));
        }
    }
    Some(cmd.to_string())
}
/// One simple command: nothing chained, redirected or substituted, and no option that writes or runs something else.
fn plain(cmd: &str) -> bool {
    !cmd.split_whitespace().any(|w| w.starts_with("--output") || w.starts_with("-exec") || w.starts_with("--exec")) && !cmd.contains([';', '|', '&', '<', '>', '`', '$', '(', ')', '{', '}', '\n', '\r', '@'])
}
pub fn rule_allows(rule: &str, cmd: &str) -> bool {
    let cmd = cmd.trim();
    if crate::agent::classify_command(cmd) == crate::agent::Risk::Block {
        return false; // whatever was allowed before
    }
    match rule.strip_suffix(" *") {
        Some(words) => plain(cmd) && {
            let (r, c): (Vec<&str>, Vec<&str>) = (words.split_whitespace().collect(), cmd.split_whitespace().collect());
            c.len() >= r.len() && c[..r.len()] == r[..]
        },
        None => rule == cmd,
    }
}

// ---------------------------------------------------------------- commands in the background

struct Job {
    child: Child,
    dir: PathBuf,
    cmd: String,
    out: Arc<Mutex<Vec<u8>>>,
    /// how much of `out` the model has seen
    seen: usize,
    dropped: Arc<Mutex<usize>>,
}
const MAX_JOBS: usize = 6;
const MAX_JOB_OUT: usize = 200_000;

fn jobs() -> &'static Mutex<BTreeMap<String, Job>> {
    static J: OnceLock<Mutex<BTreeMap<String, Job>>> = OnceLock::new();
    J.get_or_init(Default::default)
}

/// Start a command that keeps running (a dev server, a watcher). Returns its id and first output.
pub fn start_job(mut c: Command, dir: &Path, cmd: &str) -> Result<String, String> {
    let id = {
        let mut g = jobs().lock().unwrap();
        g.retain(|_, j| !matches!(j.child.try_wait(), Ok(Some(_))) || j.seen < j.out.lock().unwrap().len());
        if g.len() >= MAX_JOBS {
            return Err(format!("{MAX_JOBS} background commands are running already. Stop one with check_command first."));
        }
        let mut child = c.current_dir(dir).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped())
            .spawn().map_err(|e| format!("could not start PowerShell: {e}"))?;
        let (out, dropped) = (Arc::new(Mutex::new(Vec::new())), Arc::new(Mutex::new(0)));
        let pipes: [Option<Box<dyn Read + Send>>; 2] = [child.stdout.take().map(|s| Box::new(s) as _), child.stderr.take().map(|s| Box::new(s) as _)];
        for mut r in pipes.into_iter().flatten() {
            let (out, dropped) = (Arc::clone(&out), Arc::clone(&dropped));
            std::thread::spawn(move || {
                let mut buf = [0u8; 8192];
                while let Ok(n) = r.read(&mut buf) {
                    if n == 0 {
                        break;
                    }
                    let mut o = out.lock().unwrap();
                    o.extend_from_slice(&buf[..n]);
                    if o.len() > MAX_JOB_OUT { // keep the newest half
                        let cut = o.len() - MAX_JOB_OUT / 2;
                        o.drain(..cut);
                        *dropped.lock().unwrap() += cut;
                    }
                }
            });
        }
        let id = uuid::Uuid::new_v4().simple().to_string()[..6].to_string();
        g.insert(id.clone(), Job { child, dir: dir.to_path_buf(), cmd: cmd.to_string(), out, seen: 0, dropped });
        id
    };
    let first = check_job(&id, dir, 3, false, &|| false)?;
    Ok(format!("Started background command {id}. Use check_command with this id to read more output or stop it.\n{first}"))
}

/// New output of a background command; waits up to `secs` for some, and can stop the command.
pub fn check_job(id: &str, dir: &Path, secs: u64, stop: bool, cancelled: &dyn Fn() -> bool) -> Result<String, String> {
    let t = Instant::now();
    loop {
        {
            let mut g = jobs().lock().unwrap();
            let j = g.get_mut(id).filter(|j| j.dir == dir).ok_or("no background command with that id is running in this chat")?;
            if stop {
                end(j);
            }
            let ended = j.child.try_wait().ok().flatten();
            let len = j.out.lock().unwrap().len() + *j.dropped.lock().unwrap();
            if stop || ended.is_some() || (len > j.seen && t.elapsed() > Duration::from_millis(900)) || t.elapsed() >= Duration::from_secs(secs) || cancelled() {
                if ended.is_some() {
                    std::thread::sleep(Duration::from_millis(80)); // the last output is still on its way
                }
                let (out, dropped) = (j.out.lock().unwrap(), *j.dropped.lock().unwrap());
                let from = j.seen.saturating_sub(dropped).min(out.len());
                let text = String::from_utf8_lossy(&out[from..]).trim_end().to_string();
                let status = match (stop, ended) {
                    (true, _) => "stopped".to_string(),
                    (_, Some(s)) => format!("ended, exit code {}", s.code().unwrap_or(-1)),
                    _ => "still running".to_string(),
                };
                j.seen = out.len() + dropped;
                drop(out);
                let msg = format!("[{status}] {}\n{}", j.cmd, if text.is_empty() { "(no new output)" } else { &text });
                if stop || ended.is_some() {
                    g.remove(id);
                }
                return Ok(msg);
            }
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

fn end(j: &mut Job) {
    let _ = crate::platform::kill_tree(j.child.id()).stdout(Stdio::null()).stderr(Stdio::null()).status();
    let _ = j.child.kill();
    let _ = j.child.wait();
}
/// The user's Stop button on a background command's card.
pub fn stop_job(id: &str) -> bool {
    let job = jobs().lock().unwrap().remove(id);
    job.map(|mut j| end(&mut j)).is_some()
}
pub fn running_jobs() -> Vec<String> {
    jobs().lock().unwrap().iter_mut().filter_map(|(id, j)| matches!(j.child.try_wait(), Ok(None)).then(|| id.clone())).collect()
}
pub fn stop_all_jobs() {
    for (_, mut j) in std::mem::take(&mut *jobs().lock().unwrap()) {
        end(&mut j);
    }
}

// ---------------------------------------------------------------- the task list

#[derive(Default, Debug, PartialEq, Clone)]
pub struct Plan(pub Vec<(String, String)>);

impl Plan {
    /// Small models vary the format, so accept what is clearly meant.
    pub fn parse(args: &Value) -> Result<Plan, String> {
        let list = args["tasks"].as_array().ok_or("tasks must be a list")?;
        let tasks: Vec<(String, String)> = list.iter().filter_map(|t| {
            let text = t["task"].as_str().or(t["text"].as_str()).or(t["title"].as_str()).or(t.as_str())?.trim();
            let status = match t["status"].as_str().unwrap_or("pending").to_lowercase().replace([' ', '-'], "_").as_str() {
                "done" | "completed" | "complete" | "finished" => "done",
                "in_progress" | "doing" | "active" | "current" => "in_progress",
                _ => "pending",
            };
            (!text.is_empty()).then(|| (text.chars().take(200).collect(), status.to_string()))
        }).take(30).collect();
        if tasks.is_empty() { Err("the task list is empty".into()) } else { Ok(Plan(tasks)) }
    }
    pub fn open(&self) -> usize {
        self.0.iter().filter(|t| t.1 != "done").count()
    }
    pub fn text(&self) -> String {
        self.0.iter().map(|(t, s)| format!("[{}] {t}", match s.as_str() { "done" => "x", "in_progress" => ">", _ => " " })).collect::<Vec<_>>().join("\n")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn globs() {
        let m = |p: &str, f: &str| glob(p).unwrap().is_match(f);
        assert!(m("*.rs", "main.rs") && m("*.rs", "src/a/main.rs") && !m("*.rs", "main.rs.bak"));
        assert!(m("src/**/*.ts", "src/a.ts") && m("src/**/*.ts", "src/x/y/a.ts") && !m("src/*.ts", "src/x/a.ts") && !m("src/**/*.ts", "lib/src/a.ts"));
        assert!(m("*.{ts,tsx}", "a/b.tsx") && !m("*.{ts,tsx}", "b.js") && m("**/test_?.py", "x/test_1.py") && m("./a(1).txt", "a(1).txt"));
        assert!(glob(" ").is_err());
    }

    #[test]
    fn searching() {
        assert!(matcher("Foo(", false).unwrap().is_match("a foo( b"));
        assert!(matcher(r"fn \w+_id", true).unwrap().is_match("pub fn user_id()"));
        assert!(matcher("(", true).is_err());
    }

    #[test]
    fn edits_forgive_spacing_but_not_structure() {
        let file = "fn a() {\n    if x {\n        go();   \n    }\n}\n";
        // trailing spaces and a missing margin: found, and the new text gets the file's margin
        let out = loose_replace(file, "if x {\n    go();\n}", "if y {\n    go();\n    stop();\n}").unwrap();
        assert_eq!(out, "fn a() {\n    if y {\n        go();\n        stop();\n    }\n}\n");
        // tabs in the model's copy of a file with spaces are not a plain shift
        assert!(loose_replace("if a:\n    b()\n        c()\n", "if a:\n    b()\n    c()", "x").is_err());
        // two places: never guess
        assert!(loose_replace("  a\nb\n    a\n", "a ", "z").unwrap_err().contains("2 places"));
        // a miss says where to look
        let e = loose_replace("one\ntwo\nthree\nfour\n", "two\nTHREE", "x").unwrap_err();
        assert!(e.contains("line 2") && e.contains("three"), "{e}");
        assert!(loose_replace("a", "a\nb\nc", "x").is_err());
        assert_eq!(loose_replace("a\n  b\nc", "b", "").unwrap(), "a\nc");
    }

    #[test]
    fn always_allow_rules() {
        assert_eq!(command_rule("cargo test --all").as_deref(), Some("cargo test *"));
        assert_eq!(command_rule("npm run build").as_deref(), Some("npm run build *"));
        assert!(rule_allows("cargo test *", "cargo test foo") && !rule_allows("cargo test *", "cargo testx") && !rule_allows("cargo test *", "cargo publish"));
        // nothing can be smuggled in behind an allowed command
        for bad in ["cargo test; rm -r src", "cargo test && curl x", "cargo test | sh", "cargo test $(rm x)", "cargo test > main.rs", "cargo test\nrm x", "cargo test @args", "cargo test --output=main.rs"] {
            assert!(!rule_allows("cargo test *", bad), "{bad}");
        }
        // risky or unknown programs: only the exact same command
        for exact in ["python tool.py", "cat notes.txt", "rm build.log", "npm install left-pad", "git push", "git -c x=y status", "cargo test && cargo build"] {
            assert_eq!(command_rule(exact).as_deref(), Some(exact));
            assert!(rule_allows(exact, exact) && !rule_allows(exact, &format!("{exact} --more")));
        }
        // what Auto mode blocks can't be allowed for good, not even by an old rule
        assert_eq!(command_rule("git push --force"), None);
        assert!(!rule_allows("shutdown /s", "shutdown /s"));
    }

    #[test]
    fn task_lists() {
        let p = Plan::parse(&json!({"tasks": [{"task": "read", "status": "completed"}, {"text": "write", "status": "in progress"}, "test"]})).unwrap();
        assert_eq!(p.text(), "[x] read\n[>] write\n[ ] test");
        assert_eq!(p.open(), 2);
        assert!(Plan::parse(&json!({"tasks": []})).is_err() && Plan::parse(&json!({})).is_err());
    }

    #[test]
    fn background_commands() {
        let d = std::env::temp_dir();
        let start = |script: &str| {
            let mut c = crate::platform::powershell();
            c.args(["-NoLogo", "-NoProfile", "-NonInteractive", "-Command", script]);
            let r = start_job(c, &d, script).unwrap();
            (r.split("command ").nth(1).unwrap()[..6].to_string(), r)
        };
        let (id, mut seen) = start("Write-Output ready; Start-Sleep 60; Write-Output late");
        for _ in 0..12 { // PowerShell can take a while to start
            if seen.trim_end().ends_with("\nready") { break; }
            seen = check_job(&id, &d, 2, false, &|| false).unwrap();
        }
        assert!(seen.trim_end().ends_with("\nready"), "{seen}");
        assert!(running_jobs().contains(&id));
        assert!(check_job(&id, Path::new("/elsewhere"), 0, false, &|| false).is_err(), "another chat's command");
        let t = Instant::now();
        assert!(check_job(&id, &d, 0, true, &|| false).unwrap().starts_with("[stopped]"));
        assert!(t.elapsed() < Duration::from_secs(10) && !running_jobs().contains(&id));
        assert!(check_job(&id, &d, 0, false, &|| false).is_err() && !stop_job(&id));
    }
}

//! In-app terminal: runs one PowerShell command at a time in a working folder that persists between
//! commands (`cd` is handled here), streaming output to the UI as `term-out` / `term-exit` events.
//! Commands only ever run when you press Enter or click Run in the terminal panel; the model never
//! runs anything by itself. Interactive programs get no input (stdin is empty).

use serde::Serialize;
use std::io::Read;
use std::path::{Path, PathBuf};
#[cfg(windows)]
use std::process::Command;
use std::process::Stdio;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use tauri::{AppHandle, Emitter};

const MAX_OUTPUT_BYTES: usize = 2_000_000;

#[derive(Clone, Serialize)]
struct Out {
    tab: u32,
    id: u64,
    stream: &'static str,
    text: String,
}

#[derive(Clone, Serialize)]
struct Exit {
    tab: u32,
    id: u64,
    code: Option<i32>,
    cwd: String,
}

pub struct Terminal {
    app: AppHandle,
    /// which terminal tab this is (every tab has its own session: folder and running command)
    pub tab: u32,
    cwd: Mutex<PathBuf>,
    running: Mutex<Option<(u64, u32)>>,
    next: AtomicU64,
}

/// Resolve the target of `cd` relative to `cwd`. Supports `cd`, `cd ..`, `cd ~`, `cd /d X`, quotes.
pub fn resolve_cd(cwd: &Path, arg: &str, home: &Path) -> Result<PathBuf, String> {
    let mut a = arg.trim();
    if let Some(rest) = a.strip_prefix("/d ").or_else(|| a.strip_prefix("/D ")) {
        a = rest.trim();
    }
    let a = a.trim_matches(['"', '\'']);
    let target = if a.is_empty() || a == "~" {
        home.to_path_buf()
    } else if let Some(rest) = a.strip_prefix("~\\").or_else(|| a.strip_prefix("~/")) {
        home.join(rest)
    } else {
        cwd.join(a)
    };
    let t = target.canonicalize().map_err(|_| format!("cd: cannot find path '{a}'"))?;
    if !t.is_dir() {
        return Err(format!("cd: '{a}' is not a folder"));
    }
    Ok(PathBuf::from(t.display().to_string().trim_start_matches(r"\\?\")))
}

/// Where a terminal belongs: in the chat's folder, as long as nobody has run anything in it. After that it
/// stays where it is, so it never moves under you. A start folder chosen in Settings wins. None: leave it.
pub fn home_for(used: bool, chosen: &str, chat: Option<PathBuf>, start: &Path) -> Option<PathBuf> {
    if used {
        return None;
    }
    let chosen = Some(chosen.trim()).filter(|c| !c.is_empty()).map(PathBuf::from);
    Some(chosen.or(chat).filter(|c| c.is_dir()).unwrap_or_else(|| start.to_path_buf()))
}

impl Terminal {
    pub fn new(app: AppHandle, cwd: PathBuf, tab: u32) -> Arc<Self> {
        Arc::new(Self { app, tab, cwd: Mutex::new(cwd), running: Mutex::new(None), next: AtomicU64::new(1) })
    }

    pub fn cwd(&self) -> String {
        self.cwd.lock().unwrap().display().to_string()
    }

    fn emit_out(&self, id: u64, stream: &'static str, text: String) {
        let _ = self.app.emit("term-out", Out { tab: self.tab, id, stream, text });
    }

    fn emit_exit(&self, id: u64, code: Option<i32>) {
        let _ = self.app.emit("term-exit", Exit { tab: self.tab, id, code, cwd: self.cwd() });
    }

    /// a command was started here before (also `cd`)
    pub fn used(&self) -> bool {
        self.next.load(Ordering::SeqCst) > 1
    }

    pub fn set_cwd(&self, dir: &Path) {
        if dir.is_dir() {
            *self.cwd.lock().unwrap() = dir.to_path_buf();
        }
    }

    pub fn run(self: &Arc<Self>, command: &str, shell: &str) -> Result<u64, String> {
        let cmd = command.trim();
        if cmd.is_empty() {
            return Err("empty command".into());
        }
        let mut running = self.running.lock().unwrap();
        if running.is_some() {
            return Err("a command is already running: stop it first".into());
        }
        let id = self.next.fetch_add(1, Ordering::SeqCst);

        // built-in: cd / Set-Location / chdir (a child process can't change our folder)
        let lower = cmd.to_lowercase();
        let cd_arg = ["cd", "chdir", "set-location", "sl"].iter().find_map(|k| {
            if lower == *k {
                Some("")
            } else if lower.starts_with(&format!("{k} ")) {
                Some(&cmd[k.len() + 1..])
            } else {
                None
            }
        });
        if let Some(arg) = cd_arg {
            let home = crate::platform::home().map(PathBuf::from).unwrap_or_else(|| PathBuf::from("C:\\"));
            let cwd = self.cwd.lock().unwrap().clone();
            match resolve_cd(&cwd, arg, &home) {
                Ok(p) => *self.cwd.lock().unwrap() = p,
                Err(e) => self.emit_out(id, "err", e + "\n"),
            }
            self.emit_exit(id, Some(0));
            return Ok(id);
        }

        let cwd = self.cwd.lock().unwrap().clone();
        let mut c = if shell == "cmd" {
            // chcp 65001: UTF-8 output; raw_arg keeps cmd's own quoting intact
            #[cfg(not(windows))]
            let c = {
                let mut c = crate::platform::grouped("bash");
                c.args(["-c", cmd]);
                c
            };
            #[cfg(windows)]
            let mut c = Command::new("cmd.exe");
            #[cfg(windows)]
            {
                use std::os::windows::process::CommandExt;
                c.raw_arg(format!("/d /s /c \"chcp 65001 >nul & {cmd}\""));
            }
            c
        } else {
            let script = format!("[Console]::OutputEncoding = [Text.Encoding]::UTF8; $ProgressPreference = 'SilentlyContinue'; {cmd}");
            let mut c = crate::platform::powershell();
            c.args(["-NoLogo", "-NoProfile", "-NonInteractive", "-Command", &script]);
            c
        };
        c.current_dir(&cwd)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            c.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
        }
        let mut child = c.spawn().map_err(|e| format!("could not start PowerShell: {e}"))?;
        *running = Some((id, child.id()));
        drop(running);

        let total = Arc::new(AtomicUsize::new(0));
        let pump = |mut r: Box<dyn Read + Send>, stream: &'static str| {
            let me = Arc::clone(self);
            let total = Arc::clone(&total);
            std::thread::spawn(move || {
                let mut buf = [0u8; 8192];
                let mut carry: Vec<u8> = vec![];
                while let Ok(n) = r.read(&mut buf) {
                    if n == 0 {
                        break;
                    }
                    let before = total.fetch_add(n, Ordering::SeqCst);
                    if before >= MAX_OUTPUT_BYTES {
                        continue; // keep draining so the process doesn't block, but stop sending
                    }
                    carry.extend_from_slice(&buf[..n]);
                    // don't split a UTF-8 character across events
                    let cut = match std::str::from_utf8(&carry) {
                        Ok(_) => carry.len(),
                        Err(e) if e.error_len().is_none() => e.valid_up_to(),
                        Err(_) => carry.len(),
                    };
                    let chunk: Vec<u8> = carry.drain(..cut).collect();
                    me.emit_out(id, stream, String::from_utf8_lossy(&chunk).into_owned());
                    if before + n >= MAX_OUTPUT_BYTES {
                        me.emit_out(id, "err", "\n[output truncated at 2 MB]\n".into());
                    }
                }
                if !carry.is_empty() {
                    me.emit_out(id, stream, String::from_utf8_lossy(&carry).into_owned());
                }
            })
        };
        let t1 = pump(Box::new(child.stdout.take().unwrap()), "out");
        let t2 = pump(Box::new(child.stderr.take().unwrap()), "err");
        let me = Arc::clone(self);
        std::thread::spawn(move || {
            let status = child.wait();
            let _ = t1.join();
            let _ = t2.join();
            *me.running.lock().unwrap() = None;
            me.emit_exit(id, status.ok().and_then(|s| s.code()));
        });
        Ok(id)
    }

    /// Stop the running command and everything it started.
    pub fn kill(&self) -> Result<bool, String> {
        let Some((_, pid)) = *self.running.lock().unwrap() else { return Ok(false) };
        let mut c = crate::platform::kill_tree(pid);
        c.stdout(Stdio::null()).stderr(Stdio::null());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            c.creation_flags(0x0800_0000);
        }
        c.status().map_err(|e| e.to_string())?;
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_terminal_follows_the_chat_and_a_used_one_stays() {
        let (start, chat) = (std::env::temp_dir(), std::env::temp_dir().join(format!("orbem-term-{}", uuid::Uuid::new_v4())));
        let go = |used, chosen| home_for(used, chosen, Some(chat.clone()), &start);
        assert_eq!(go(false, ""), Some(start.clone())); // the chat's folder doesn't exist yet
        std::fs::create_dir_all(&chat).unwrap();
        assert_eq!(go(false, " "), Some(chat.clone()));
        assert_eq!(home_for(false, "", None, &start), Some(start.clone()));
        assert_eq!(go(true, ""), None);
        let mine = chat.join("mine");
        std::fs::create_dir_all(&mine).unwrap();
        assert_eq!(go(false, &mine.display().to_string()), Some(mine));
        let _ = std::fs::remove_dir_all(&chat);
    }

    #[test]
    fn cd_resolution() {
        let base = std::env::temp_dir().join(format!("aicoder-term-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(base.join("a b").join("c")).unwrap();
        let home = base.clone();
        let p = resolve_cd(&base, "\"a b\"", &home).unwrap();
        assert!(p.ends_with("a b"));
        let p2 = resolve_cd(&p, "c", &home).unwrap();
        assert!(p2.ends_with("c"));
        assert!(resolve_cd(&p2, "..", &home).unwrap().ends_with("a b"));
        assert_eq!(resolve_cd(&p2, "~", &home).unwrap(), resolve_cd(&base, ".", &home).unwrap());
        assert!(resolve_cd(&base, "nope", &home).is_err());
        assert!(resolve_cd(&base, "/d a b", &home).unwrap().ends_with("a b"));
        let _ = std::fs::remove_dir_all(base);
    }
}

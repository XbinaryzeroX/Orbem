//! Get models: finds the GGUF files behind a Hugging Face link and downloads them into the AI-Models folder.
//! Downloads continue where they stopped, and every file is checked before the model shows up in the menu.

use serde::Serialize;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::io::{Read, Seek, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant};

const HUB: &str = "https://huggingface.co";

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Part {
    pub path: String,
    pub size: u64,
    pub sha256: String,
}

/// One version of a model (a quality level), with all of its files.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Choice {
    pub name: String,
    pub size: u64,
    pub files: Vec<Part>,
    /// already in the AI-Models folder
    pub have: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Found {
    pub repo: String,
    pub choices: Vec<Choice>,
    /// the model's image reader, downloaded along with any choice
    pub vision: Option<Part>,
    /// when the link itself has no GGUF files: pages that have this model as GGUF
    pub others: Vec<String>,
}

#[derive(Debug, PartialEq)]
struct Link {
    repo: String,
    rev: String,
    path: String,
}

fn parse_link(text: &str) -> Result<Link, String> {
    let bad = || "Paste a Hugging Face model link, like https://huggingface.co/owner/model-GGUF".to_string();
    let t = text.trim().split(['?', '#']).next().unwrap_or("");
    let t = t.strip_prefix("https://").or_else(|| t.strip_prefix("http://")).unwrap_or(t);
    let t = ["huggingface.co/", "www.huggingface.co/", "hf.co/"].iter().find_map(|h| t.strip_prefix(h)).unwrap_or(t);
    let p: Vec<&str> = t.split('/').filter(|s| !s.is_empty()).collect();
    let clean = |s: &str| s != ".." && s != "." && s.chars().all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c));
    if p.len() < 2 || !p.iter().all(|s| clean(s)) || ["datasets", "spaces", "docs", "blog"].contains(&p[0]) {
        return Err(bad());
    }
    let (rev, path) = match p.get(2) {
        None => ("main", String::new()),
        Some(&("tree" | "blob" | "resolve")) if p.len() > 3 => (p[3], p[4..].join("/")),
        Some(&("tree" | "blob" | "resolve")) => ("main", String::new()),
        _ => return Err(bad()),
    };
    Ok(Link { repo: format!("{}/{}", p[0], p[1]), rev: rev.into(), path })
}

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder().timeout_connect(Some(Duration::from_secs(20))).timeout_recv_response(Some(Duration::from_secs(40)))
        .http_status_as_error(false).user_agent("Orbem").build().into()
}

fn refused(status: u16) -> String {
    match status {
        401 | 403 => "Hugging Face doesn't let everyone download this model. Open its page in a browser to see what it asks for.".into(),
        404 => "Hugging Face has no model at that link.".into(),
        429 => "Hugging Face is limiting downloads right now. Try again in a few minutes.".into(),
        s => format!("Hugging Face answered with error {s}. Try again later."),
    }
}

pub fn find(text: &str, folder: &Path) -> Result<Found, String> {
    find_at(HUB, text, folder)
}

fn find_at(hub: &str, text: &str, folder: &Path) -> Result<Found, String> {
    let l = parse_link(text)?;
    let mut files = vec![];
    let mut next = Some(format!("{hub}/api/models/{}/tree/{}?recursive=true", l.repo, l.rev));
    while let Some(url) = next.take().filter(|_| files.len() < 20_000) {
        let mut r = agent().get(&url).call().map_err(|e| format!("Couldn't reach Hugging Face: {e}"))?;
        if !r.status().is_success() {
            return Err(refused(r.status().as_u16()));
        }
        // long lists come in pages: Link: <address>; rel="next"
        next = r.headers().get("link").and_then(|v| v.to_str().ok()).filter(|v| v.contains("rel=\"next\""))
            .and_then(|v| Some(v.split_once('<')?.1.split_once('>')?.0.to_string())).filter(|u| u.starts_with(&format!("{hub}/")));
        let v: Value = serde_json::from_str(&r.body_mut().read_to_string().map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
        files.extend(v.as_array().cloned().unwrap_or_default());
    }
    let mut found = group(&l, &files);
    if found.choices.is_empty() && l.path.is_empty() {
        found.others = others(hub, &l.repo);
    }
    if found.choices.is_empty() && found.others.is_empty() {
        return Err("There are no GGUF files at that link. Look for a version of the model with GGUF in its name.".into());
    }
    for c in &mut found.choices {
        c.have = target(folder, c).is_dir();
    }
    Ok(found)
}

/// Most model pages hold the original weights; other pages offer the same model as GGUF.
fn others(hub: &str, repo: &str) -> Vec<String> {
    let name = base(repo);
    let ask = || -> Option<Vec<String>> {
        let mut r = agent().get(&format!("{hub}/api/models?search={name}&filter=gguf&sort=downloads&limit=20")).call().ok()?;
        let v: Value = serde_json::from_str(&r.body_mut().read_to_string().ok()?).ok()?;
        Some(v.as_array()?.iter().filter_map(|m| m["id"].as_str()).filter(|id| *id != repo && parse_link(id).is_ok()).map(str::to_string).collect())
    };
    let mut v = ask().unwrap_or_default();
    // the makers' own page first
    let owner = repo.split('/').next().unwrap_or("");
    v.sort_by_key(|id| !id.starts_with(&format!("{owner}/")));
    v.truncate(6);
    v
}

fn base(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

fn group(l: &Link, files: &[Value]) -> Found {
    let mut by: BTreeMap<String, Choice> = BTreeMap::new();
    let mut readers: Vec<Part> = vec![];
    for f in files {
        let path = f["path"].as_str().unwrap_or("");
        let part = Part { path: path.into(), size: f["lfs"]["size"].as_u64().or_else(|| f["size"].as_u64()).unwrap_or(0),
            sha256: f["lfs"]["oid"].as_str().unwrap_or("").into() };
        let low = base(path).to_ascii_lowercase();
        if f["type"] != "file" || !low.ends_with(".gguf") {
            continue;
        }
        if low.starts_with("mmproj") {
            readers.push(part);
            continue;
        }
        let split = crate::models::split_part(base(path));
        if ["mtp-", "dflash", "-draft", "imatrix"].iter().any(|k| low.contains(k)) {
            continue;
        }
        // a link to a folder or a file shows only that
        let here = l.path.is_empty() || path == l.path || path.starts_with(&format!("{}/", l.path))
            || (split.is_some() && l.path.ends_with(".gguf") && cut(path) == cut(&l.path));
        if !here {
            continue;
        }
        let c = by.entry(cut(path)).or_insert_with(|| Choice { name: base(&cut(path)).into(), size: 0, files: vec![], have: false });
        c.size += part.size;
        c.files.push(part);
    }
    let mut choices: Vec<Choice> = by.into_values().filter(|c| {
        // every part of a split model has to be there
        crate::models::split_part(base(&c.files[0].path)).is_none_or(|(_, n)| c.files.len() == n as usize)
    }).collect();
    // the same file name in two folders: the folder tells them apart
    let names: Vec<String> = choices.iter().map(|c| c.name.clone()).collect();
    for c in &mut choices {
        if names.iter().filter(|n| **n == c.name).count() > 1 {
            c.name = cut(&c.files[0].path).replace('/', "-");
        }
    }
    choices.sort_by_key(|c| c.size);
    // half precision is plenty for images; otherwise the smallest
    readers.sort_by_key(|p| (!base(&p.path).to_ascii_lowercase().contains("-f16"), p.size));
    Found { repo: l.repo.clone(), choices, vision: readers.into_iter().next(), others: vec![] }
}

/// The path without ".gguf" and without "-00001-of-00002".
fn cut(path: &str) -> String {
    let stem = &path[..path.len().saturating_sub(5)];
    match crate::models::split_part(base(path)) {
        Some(_) => stem[..stem.len() - 15].to_string(),
        None => stem.to_string(),
    }
}

pub fn target(folder: &Path, c: &Choice) -> PathBuf {
    folder.join(&c.name)
}

// ---------------------------------------------------------------- downloading

#[derive(Debug, Clone, Default, Serialize)]
pub struct Progress {
    pub name: String,
    /// downloading | checking | done | stopped | error
    pub state: String,
    pub done: u64,
    pub total: u64,
    pub per_second: u64,
    pub error: Option<String>,
    /// the model file, once it can be used
    pub path: Option<String>,
}

struct Job {
    stop: Arc<AtomicBool>,
    now: Arc<Mutex<Progress>>,
}
static JOB: Mutex<Option<Job>> = Mutex::new(None);

pub fn progress() -> Option<Progress> {
    JOB.lock().unwrap().as_ref().map(|j| j.now.lock().unwrap().clone())
}

pub fn stop() {
    if let Some(j) = JOB.lock().unwrap().as_ref() {
        j.stop.store(true, Ordering::SeqCst);
    }
}

/// Starts one download in the background; `tell` hears about every change.
pub fn start(link: &str, name: &str, folder: PathBuf, tell: impl Fn(&Progress) + Send + 'static) -> Result<(), String> {
    let busy = |job: &Option<Job>| job.as_ref().is_some_and(|j| matches!(j.now.lock().unwrap().state.as_str(), "downloading" | "checking"));
    const BUSY: &str = "Another model is still downloading. Wait for it, or stop it first.";
    if busy(&JOB.lock().unwrap()) {
        return Err(BUSY.into());
    }
    // ask again instead of trusting sizes and checksums that went through the page
    let l = parse_link(link)?;
    let found = find_at(HUB, link, &folder)?;
    let c = found.choices.into_iter().find(|c| c.name == name).ok_or("That version is no longer there. Search again.")?;
    let files: Vec<Part> = c.files.iter().cloned().chain(found.vision).collect();
    let total = files.iter().map(|f| f.size).sum();
    std::fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
    let now = Arc::new(Mutex::new(Progress { name: c.name.clone(), state: "downloading".into(), total, ..Default::default() }));
    let stop = Arc::new(AtomicBool::new(false));
    let mut job = JOB.lock().unwrap();
    if busy(&job) {
        return Err(BUSY.into());
    }
    *job = Some(Job { stop: stop.clone(), now: now.clone() });
    drop(job);
    std::thread::spawn(move || {
        let r = run(HUB, &l, &c, &files, &folder, &stop, &|p| {
            *now.lock().unwrap() = p.clone();
            tell(p);
        });
        let mut p = now.lock().unwrap().clone();
        p.per_second = 0;
        match r {
            Ok(path) => { p.state = "done".into(); p.done = p.total; p.path = Some(path.display().to_string()); }
            Err(_) if stop.load(Ordering::SeqCst) => p.state = "stopped".into(),
            Err(e) => { p.state = "error".into(); p.error = Some(e); }
        }
        *now.lock().unwrap() = p.clone();
        tell(&p);
    });
    Ok(())
}

fn run(hub: &str, l: &Link, c: &Choice, files: &[Part], folder: &Path, stop: &AtomicBool, tell: &dyn Fn(&Progress)) -> Result<PathBuf, String> {
    let dest = target(folder, c);
    let first = |d: &Path| d.join(base(&c.files[0].path));
    if dest.exists() {
        return Ok(first(&dest));
    }
    // a hidden folder: the model menu doesn't look inside, so a half-finished model never shows up there
    let work = folder.join(format!(".part-{}", c.name));
    std::fs::create_dir_all(&work).map_err(|e| e.to_string())?;
    let total: u64 = files.iter().map(|f| f.size).sum();
    let have: u64 = files.iter().map(|f| std::fs::metadata(work.join(base(&f.path))).map_or(0, |m| m.len().min(f.size))).sum();
    if let Some(free) = free_space(folder) {
        // leave some room, so the system disk isn't filled to the last byte
        if free < (total - have) + (2 << 30) {
            return Err(format!("Not enough disk space: this needs {:.1} GB and 2 GB to spare, and {:.1} GB is free.",
                (total - have) as f64 / 1e9, free as f64 / 1e9));
        }
    }
    let mut p = Progress { name: c.name.clone(), state: "downloading".into(), total, ..Default::default() };
    for f in files {
        let before = p.done;
        file(hub, l, f, &work.join(base(&f.path)), stop, &mut p, before, tell)?;
        p.done = before + f.size;
    }
    std::fs::rename(&work, &dest).map_err(|e| format!("The download is complete, but it could not be moved into place: {e}"))?;
    Ok(first(&dest))
}

#[allow(clippy::too_many_arguments)]
fn file(hub: &str, l: &Link, f: &Part, to: &Path, stop: &AtomicBool, p: &mut Progress, before: u64, tell: &dyn Fn(&Progress)) -> Result<(), String> {
    let url = format!("{hub}/{}/resolve/{}/{}", l.repo, l.rev, f.path);
    let mut out = std::fs::OpenOptions::new().create(true).truncate(false).read(true).write(true).open(to).map_err(|e| e.to_string())?;
    let mut hash = Sha256::new();
    let mut at = 0u64;
    let mut buf = vec![0u8; 1 << 20];
    // what is already on disk counts, after reading it back for the checksum
    p.state = "checking".into();
    let mut last = Instant::now();
    tell(p);
    while at < f.size {
        let n = out.read(&mut buf).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        let n = n.min((f.size - at) as usize);
        hash.update(&buf[..n]);
        at += n as u64;
        if stop.load(Ordering::SeqCst) {
            return Err("stopped".into());
        }
        if last.elapsed() > Duration::from_millis(400) {
            last = Instant::now();
            p.done = before + at;
            tell(p);
        }
    }
    p.state = "downloading".into();
    let mut misses = 0;
    let (mut mark, mut mark_at) = (Instant::now(), at);
    while at < f.size {
        out.seek(std::io::SeekFrom::Start(at)).map_err(|e| e.to_string())?;
        let from = at;
        let why = match pieces(&url, at) {
            Err((e, true)) => return Err(e), // asking again won't help
            Err((e, false)) => e,
            Ok(rx) => loop {
                if stop.load(Ordering::SeqCst) {
                    return Err("stopped".into());
                }
                match rx.recv_timeout(Duration::from_secs(45)) {
                    Ok(b) => {
                        let b = &b[..b.len().min((f.size - at) as usize)];
                        out.write_all(b).map_err(|e| format!("Couldn't write to the disk: {e}"))?;
                        hash.update(b);
                        at += b.len() as u64;
                        if mark.elapsed() > Duration::from_millis(700) {
                            p.done = before + at;
                            p.per_second = ((at - mark_at) as f64 / mark.elapsed().as_secs_f64()) as u64;
                            (mark, mark_at) = (Instant::now(), at);
                            tell(p);
                        }
                        if at >= f.size {
                            break String::new();
                        }
                    }
                    Err(_) => break "the connection was lost".into(),
                }
            },
        };
        if at < f.size {
            misses = if at > from { 1 } else { misses + 1 };
            if misses > 5 {
                return Err(format!("The download stopped: {why}. Press Download again to go on from here."));
            }
            for _ in 0..misses * 10 {
                if stop.load(Ordering::SeqCst) {
                    return Err("stopped".into());
                }
                std::thread::sleep(Duration::from_millis(if cfg!(test) { 2 } else { 200 }));
            }
        }
    }
    out.set_len(f.size).map_err(|e| e.to_string())?;
    out.sync_all().map_err(|e| e.to_string())?;
    drop(out);
    let got: String = hash.finalize().iter().map(|b| format!("{b:02x}")).collect();
    if !f.sha256.is_empty() && got != f.sha256 {
        let _ = std::fs::remove_file(to);
        return Err(format!("{} arrived damaged, so it was removed. Press Download to get it again.", base(&f.path)));
    }
    Ok(())
}

/// The file from byte `at` on, read in a thread of its own so a silent connection can be given up.
/// Err(_, true): not worth another try.
pub(crate) fn pieces(url: &str, at: u64) -> Result<mpsc::Receiver<Vec<u8>>, (String, bool)> {
    let r = agent().get(url).header("Range", format!("bytes={at}-")).call().map_err(|e| (e.to_string(), false))?;
    let status = r.status().as_u16();
    // 200 means the server ignored the range and starts over
    if status != 206 && !(status == 200 && at == 0) {
        return Err((refused(status), matches!(status, 200 | 401 | 403 | 404)));
    }
    let mut body = r.into_body().into_reader();
    let (tx, rx) = mpsc::sync_channel(8);
    std::thread::spawn(move || {
        let mut buf = vec![0u8; 1 << 18];
        while let Ok(n) = body.read(&mut buf) {
            if n == 0 || tx.send(buf[..n].to_vec()).is_err() {
                break;
            }
        }
    });
    Ok(rx)
}

pub(crate) fn free_space(dir: &Path) -> Option<u64> {
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        let w: Vec<u16> = dir.as_os_str().encode_wide().chain([0]).collect();
        let mut free = 0u64;
        unsafe { windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW(windows::core::PCWSTR(w.as_ptr()), Some(&mut free), None, None) }.ok()?;
        Some(free)
    }
    #[cfg(not(windows))]
    {
        let o = std::process::Command::new("df").arg("-Pk").arg(dir).output().ok()?;
        String::from_utf8_lossy(&o.stdout).lines().nth(1)?.split_whitespace().nth(3)?.parse::<u64>().ok().map(|k| k * 1024)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::net::TcpListener;

    #[test]
    fn reads_links() {
        let ok = |s: &str| parse_link(s).map(|l| (l.repo, l.rev, l.path)).unwrap();
        let t = |a: &str, b: &str, c: &str| (a.to_string(), b.to_string(), c.to_string());
        assert_eq!(ok("https://huggingface.co/a/b-GGUF"), t("a/b-GGUF", "main", ""));
        assert_eq!(ok(" a/b "), t("a/b", "main", ""));
        assert_eq!(ok("https://huggingface.co/a/b/tree/main/unsloth/UD-Q6"), t("a/b", "main", "unsloth/UD-Q6"));
        assert_eq!(ok("https://hf.co/a/b/blob/v2/x.gguf?download=true"), t("a/b", "v2", "x.gguf"));
        for bad in ["", "hello", "https://example.com/a/b/c", "https://huggingface.co/datasets/a", "a/../b", "https://huggingface.co/a/b/tree/main/../../x", "a/b c"] {
            assert!(parse_link(bad).is_err(), "{bad}");
        }
    }

    fn entry(path: &str, size: u64) -> Value {
        json!({"type": "file", "path": path, "size": 130, "lfs": {"oid": "ab", "size": size}})
    }

    #[test]
    fn groups_files_into_choices() {
        let files = [entry("M-Q8_0.gguf", 900), entry("M-Q4_K_M.gguf", 400), entry("big/M-UD-Q6-00001-of-00002.gguf", 300), entry("big/M-UD-Q6-00002-of-00002.gguf", 350),
            entry("half/M-Q2-00001-of-00002.gguf", 5), entry("mmproj-F32.gguf", 90), entry("mmproj-F16.gguf", 50), entry("mtp-M.gguf", 9), json!({"type": "file", "path": "README.md", "size": 3})];
        let l = |p: &str| Link { repo: "a/b".into(), rev: "main".into(), path: p.into() };
        let f = group(&l(""), &files);
        assert_eq!(f.choices.iter().map(|c| (c.name.as_str(), c.size, c.files.len())).collect::<Vec<_>>(), [("M-Q4_K_M", 400, 1), ("M-UD-Q6", 650, 2), ("M-Q8_0", 900, 1)]);
        assert_eq!(f.vision.unwrap().path, "mmproj-F16.gguf");
        let twins = group(&l(""), &[entry("v1/M-Q4.gguf", 1), entry("v2/M-Q4.gguf", 2)]).choices;
        assert_eq!((twins[0].name.as_str(), twins[1].name.as_str()), ("v1-M-Q4", "v2-M-Q4"));
        assert_eq!(group(&l("big"), &files).choices.len(), 1);
        assert_eq!(group(&l("big/M-UD-Q6-00002-of-00002.gguf"), &files).choices[0].files.len(), 2, "one part brings the others");
        assert_eq!(group(&l("M-Q8_0.gguf"), &files).choices[0].name, "M-Q8_0");
    }

    /// Serves `data`, cutting the connection after `cut` bytes each time.
    fn server(data: Vec<u8>, cut: usize) -> (String, Arc<Mutex<Vec<usize>>>) {
        let li = TcpListener::bind("127.0.0.1:0").unwrap();
        let hub = format!("http://{}", li.local_addr().unwrap());
        let asked = Arc::new(Mutex::new(vec![]));
        let log = asked.clone();
        std::thread::spawn(move || {
            for s in li.incoming() {
                let mut s = s.unwrap();
                let mut head = vec![];
                let mut b = [0u8; 1];
                while !head.ends_with(b"\r\n\r\n") && s.read(&mut b).unwrap_or(0) == 1 { head.push(b[0]); }
                let head = String::from_utf8_lossy(&head).to_ascii_lowercase();
                let at: usize = head.split("bytes=").nth(1).and_then(|r| r.split('-').next()?.parse().ok()).unwrap_or(0);
                log.lock().unwrap().push(at);
                let rest = &data[at.min(data.len())..];
                let _ = write!(s, "HTTP/1.1 206 Partial Content\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", rest.len());
                let _ = s.write_all(&rest[..rest.len().min(cut)]);
            }
        });
        (hub, asked)
    }

    #[test]
    fn downloads_go_on_after_a_lost_connection_and_are_checked() {
        let d = std::env::temp_dir().join(format!("orbem-get-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&d).unwrap();
        let data: Vec<u8> = (0..700_000u32).map(|i| (i % 251) as u8).collect();
        let sum: String = Sha256::digest(&data).iter().map(|b| format!("{b:02x}")).collect();
        let (hub, asked) = server(data.clone(), 300_000);
        let l = parse_link("a/b").unwrap();
        let part = |sha: &str| Part { path: "q/M-Q4.gguf".into(), size: 700_000, sha256: sha.into() };
        let choice = |p: Part| Choice { name: "M-Q4".into(), size: p.size, files: vec![p], have: false };
        let go = |p: Part, stop: bool| run(&hub, &l, &choice(p.clone()), &[p], &d, &AtomicBool::new(stop), &|_| {});
        // stopped before it began: nothing appears in the model menu
        assert!(go(part(&sum), true).is_err());
        assert!(!d.join("M-Q4").exists());
        // part of the file is there from an earlier try
        std::fs::write(d.join(".part-M-Q4").join("M-Q4.gguf"), &data[..100_000]).unwrap();
        asked.lock().unwrap().clear();
        let path = go(part(&sum), false).unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), data);
        assert_eq!(path, d.join("M-Q4").join("M-Q4.gguf"));
        assert_eq!(*asked.lock().unwrap(), [100_000, 400_000], "no byte is fetched twice");
        assert!(!d.join(".part-M-Q4").exists());
        // a wrong checksum is never installed
        std::fs::remove_dir_all(d.join("M-Q4")).unwrap();
        assert!(go(part(&"0".repeat(64)), false).unwrap_err().contains("damaged"));
        assert!(!d.join("M-Q4").exists());
        assert!(free_space(&d).unwrap() > 0);
        let _ = std::fs::remove_dir_all(d);
    }
}

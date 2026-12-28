//! What the PC assistant knows about this computer. Nothing is taught to the model: it looks things up here when
//! asked, so the answer is always current. File names are kept in memory only, never written to disk or sent anywhere.
//! What is inside files stays closed, except in folders the user picks.

use crate::{agent, docs};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant, UNIX_EPOCH};

const MOST_FILES: usize = 2_000_000;
const SHOWN: usize = 12;

// ---------------------------------------------------------------- the list of file names

#[derive(Default)]
pub struct Index {
    dirs: Vec<String>,
    items: Vec<Item>,
}
struct Item {
    dir: u32,
    name: Box<str>,
    size: u64,
    /// seconds since 1970
    changed: u32,
    folder: bool,
}

/// Folders without files of the user's own: Windows, programs, caches, version control and hidden ones.
fn skipped(name: &str, parent: &Path) -> bool {
    const NAMES: [&str; 15] = ["windows", "windows.old", "program files", "program files (x86)", "programdata", "appdata", "node_modules",
        "__pycache__", "site-packages", "venv", "system volume information", "recovery", "msocache", "perflogs", "proc"];
    let n = name.to_lowercase();
    n.starts_with(['.', '$']) || NAMES.contains(&n.as_str()) || (n == "target" && parent.join("Cargo.toml").is_file())
}

impl Index {
    pub fn build(roots: &[PathBuf], stop: &AtomicBool) -> Index {
        let mut ix = Index::default();
        let mut todo: std::collections::VecDeque<PathBuf> = roots.iter().cloned().collect();
        while let Some(dir) = todo.pop_front() {
            if ix.items.len() >= MOST_FILES || stop.load(Ordering::SeqCst) {
                break;
            }
            let Ok(rd) = std::fs::read_dir(&dir) else { continue };
            let at = ix.dirs.len() as u32;
            ix.dirs.push(dir.display().to_string());
            for e in rd.flatten() {
                let (Ok(kind), Ok(name)) = (e.file_type(), e.file_name().into_string()) else { continue };
                // links and junctions lead to places that are listed anyway
                if kind.is_symlink() || (kind.is_dir() && skipped(&name, &dir)) || name.eq_ignore_ascii_case("desktop.ini") {
                    continue;
                }
                let Ok(m) = e.metadata() else { continue };
                let changed = m.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs() as u32);
                if kind.is_dir() {
                    todo.push_back(e.path());
                }
                ix.items.push(Item { dir: at, name: name.into(), size: if kind.is_dir() { 0 } else { m.len() }, changed, folder: kind.is_dir() });
            }
        }
        ix.items.shrink_to_fit();
        ix
    }
    pub fn len(&self) -> usize {
        self.items.len()
    }
    fn path(&self, i: &Item) -> PathBuf {
        Path::new(&self.dirs[i.dir as usize]).join(&*i.name)
    }
    fn line(&self, i: &Item) -> String {
        if i.folder { format!("{} (folder, changed {})", self.path(i).display(), day(i.changed)) }
        else { format!("{} ({}, changed {})", self.path(i).display(), size(i.size), day(i.changed)) }
    }

    /// The best matches for a few words: names first, then the folders they are in, newest first.
    fn find(&self, query: &str) -> Vec<&Item> {
        let q = Query::new(query);
        if q.words.is_empty() && q.kinds.is_empty() {
            return vec![];
        }
        let mut hits: Vec<(usize, u32, &Item)> = self.items.iter().filter_map(|i| Some((q.score(i, &self.dirs[i.dir as usize])?, i.changed, i))).collect();
        let best = hits.iter().map(|h| h.0 / 10).max().unwrap_or(0); // how many words were found
        hits.retain(|h| h.0 / 10 == best);
        hits.sort_by_key(|h| std::cmp::Reverse((h.0, h.1)));
        hits.into_iter().take(SHOWN).map(|h| h.2).collect()
    }
}

/// "my tax pdf from 2025" → the words that matter, and the kinds of file meant.
struct Query {
    /// as it was asked, in lower case
    all: String,
    words: Vec<String>,
    kinds: Vec<&'static str>,
    folder: bool,
}
impl Query {
    fn new(q: &str) -> Query {
        const NOISE: [&str; 26] = ["my", "the", "a", "an", "file", "files", "that", "this", "with", "from", "in", "of", "for", "on", "and", "about", "called", "named",
            "find", "where", "is", "it", "to", "all", "some", "i"];
        let (mut words, mut kinds, mut folder) = (vec![], vec![], false);
        for w in q.to_lowercase().split(|c: char| !c.is_alphanumeric() && c != '_').filter(|w| !w.is_empty()) {
            let k: &[&'static str] = match w {
                "photo" | "photos" | "picture" | "pictures" | "image" | "images" | "screenshot" | "screenshots" => &["jpg", "jpeg", "png", "heic", "webp", "gif", "bmp"],
                "video" | "videos" | "movie" | "movies" | "clip" => &["mp4", "mkv", "mov", "avi", "webm"],
                "song" | "songs" | "music" | "audio" => &["mp3", "flac", "wav", "m4a", "ogg"],
                "spreadsheet" | "spreadsheets" | "excel" => &["xlsx", "xls", "csv", "ods"],
                "document" | "documents" | "doc" | "docs" | "letter" => &["docx", "doc", "pdf", "odt", "txt", "md", "rtf"],
                "presentation" | "slides" | "powerpoint" => &["pptx", "ppt", "odp"],
                "pdf" | "pdfs" => &["pdf"],
                "folder" | "folders" | "directory" => { folder = true; continue }
                _ => &[],
            };
            if !k.is_empty() {
                kinds.extend(k);
                if w.starts_with("screenshot") {
                    words.push("screenshot".to_string());
                }
            } else if !NOISE.contains(&w) {
                words.push(w.to_string());
            }
        }
        Query { all: q.trim().to_lowercase(), words, kinds, folder }
    }
    /// 10 for each word found, plus up to 5 for how well the name fits. None: no match.
    fn score(&self, i: &Item, dir: &str) -> Option<usize> {
        let name = i.name.to_lowercase();
        if name == self.all {
            return Some(self.words.len().max(1) * 10 + 5);
        }
        let stem = name.rsplit_once('.').filter(|_| !i.folder).map_or(name.as_str(), |(s, _)| s);
        if self.folder && !i.folder {
            return None;
        }
        if !self.kinds.is_empty() && (i.folder || !name.rsplit_once('.').is_some_and(|(_, e)| self.kinds.contains(&e))) {
            return None;
        }
        if self.words.is_empty() {
            return Some(0);
        }
        let mut in_name = 0;
        let mut found = 0;
        let mut dir_low = None;
        let mut starts = true; // every word is the beginning of a word in the name ("house", but not "warehouse")
        for w in &self.words {
            // "invoices" also finds "invoice"
            let short = w.strip_suffix('s').filter(|s| s.len() > 3).unwrap_or(w);
            if name.contains(short) {
                in_name += 1;
                starts &= name.split(|c: char| !c.is_alphanumeric()).any(|p| p.starts_with(short));
                found += 1;
            } else if dir_low.get_or_insert_with(|| dir.to_lowercase()).contains(short) || (w.len() == 4 && w.starts_with("20") && day(i.changed).starts_with(w.as_str())) {
                found += 1;
            }
        }
        if in_name == 0 {
            return None;
        }
        let whole = self.words.join(" ");
        Some(found * 10 + if stem == whole { 4 } else if stem.starts_with(&whole) { 3 } else if in_name < self.words.len() { 0 } else { 1 + starts as usize })
    }
}

fn index() -> &'static Mutex<Index> {
    static I: OnceLock<Mutex<Index>> = OnceLock::new();
    I.get_or_init(Default::default)
}
static RUNNING: AtomicBool = AtomicBool::new(false);
static STOP: AtomicBool = AtomicBool::new(false);

/// Folders the user picked: they count also where other folders are left out.
fn picked() -> &'static Mutex<Vec<String>> {
    static P: OnceLock<Mutex<Vec<String>>> = OnceLock::new();
    P.get_or_init(Default::default)
}
static AGAIN: AtomicBool = AtomicBool::new(false);

/// Keep the list of names current while the assistant is on: now, then every 20 minutes.
pub fn watch(folders: &[String]) {
    *picked().lock().unwrap() = folders.to_vec();
    AGAIN.store(true, Ordering::SeqCst);
    STOP.store(false, Ordering::SeqCst);
    if RUNNING.swap(true, Ordering::SeqCst) {
        return;
    }
    std::thread::spawn(|| {
        background_priority();
        while !STOP.load(Ordering::SeqCst) {
            AGAIN.store(false, Ordering::SeqCst);
            // the user's own folders first: they are ready in a moment, the rest of the drives follows
            if known_files() == 0 {
                let home: Vec<PathBuf> = crate::platform::home().map(PathBuf::from).into_iter().chain(left_out()).collect();
                let new = Index::build(&home, &STOP);
                *index().lock().unwrap() = new;
            }
            let new = Index::build(&roots(), &STOP);
            if !STOP.load(Ordering::SeqCst) {
                *index().lock().unwrap() = new;
            }
            let t = Instant::now();
            while t.elapsed() < Duration::from_secs(20 * 60) && !STOP.load(Ordering::SeqCst) && !AGAIN.load(Ordering::SeqCst) {
                std::thread::sleep(Duration::from_millis(500));
            }
        }
        *index().lock().unwrap() = Index::default();
        RUNNING.store(false, Ordering::SeqCst);
    });
}
pub fn forget() {
    STOP.store(true, Ordering::SeqCst);
}
pub fn known_files() -> usize {
    index().lock().unwrap().len()
}

fn background_priority() {
    #[cfg(windows)]
    unsafe {
        use windows::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_LOWEST};
        let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_LOWEST);
    }
}

/// Picked folders inside a place that is skipped otherwise.
fn left_out() -> Vec<PathBuf> {
    picked().lock().unwrap().iter().map(PathBuf::from)
        .filter(|f| f.ancestors().any(|a| a.file_name().is_some_and(|n| skipped(&n.to_string_lossy(), a.parent().unwrap_or(a))))).collect()
}
/// Every built-in drive, and what the user picked elsewhere.
fn roots() -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = vec![];
    #[cfg(windows)]
    for l in b'A'..=b'Z' {
        use windows::Win32::Storage::FileSystem::GetDriveTypeW;
        let root = format!("{}:\\", l as char);
        let w: Vec<u16> = root.encode_utf16().chain([0]).collect();
        if unsafe { GetDriveTypeW(windows::core::PCWSTR(w.as_ptr())) } == 3 {
            v.push(root.into());
        }
    }
    if v.is_empty() {
        v.extend(crate::platform::home().map(PathBuf::from));
    }
    v.extend(left_out());
    v
}

// ---------------------------------------------------------------- what the assistant can ask

/// The files last listed, by number: a small model gets a number right, but not a long path.
fn listed() -> &'static Mutex<Vec<PathBuf>> {
    static L: OnceLock<Mutex<Vec<PathBuf>>> = OnceLock::new();
    L.get_or_init(Default::default)
}
/// "3", "#3" or a path → the path. A path that doesn't exist is taken for a listed file with that name.
pub fn resolve(what: &str) -> String {
    let w = what.trim().trim_matches('"');
    let l = listed().lock().unwrap();
    if let Some(p) = w.trim_start_matches('#').parse::<usize>().ok().and_then(|n| l.get(n.wrapping_sub(1))) {
        return p.display().to_string();
    }
    if w.contains(['\\', '/']) && !w.contains("://") && !Path::new(w).exists() {
        let name = w.rsplit(['\\', '/']).next().unwrap_or(w);
        let same: Vec<&PathBuf> = l.iter().filter(|p| p.file_name().is_some_and(|n| n.to_string_lossy().eq_ignore_ascii_case(name))).collect();
        if let [one] = same[..] {
            return one.display().to_string();
        }
    }
    w.to_string()
}

/// Files, folders and apps by name.
pub fn find(query: &str, apps: &[String]) -> String {
    let ix = index().lock().unwrap();
    let low = query.trim().to_lowercase();
    let mut out = String::new();
    let mine: Vec<&String> = apps.iter().filter(|a| { let a = a.to_lowercase(); a.contains(&low) || (a.len() > 3 && low.contains(&a)) }).take(5).collect();
    if !low.is_empty() && !mine.is_empty() {
        out.push_str(&format!("Apps: {}\n", mine.iter().map(|a| a.as_str()).collect::<Vec<_>>().join(", ")));
    }
    let hits = ix.find(query);
    if !hits.is_empty() {
        out.push_str("Files and folders, best first. Use the number to open or read one:\n");
        for (n, h) in hits.iter().enumerate() {
            out.push_str(&format!("{}. {}\n", n + 1, ix.line(h)));
        }
        *listed().lock().unwrap() = hits.iter().map(|h| ix.path(h)).collect();
    }
    if out.is_empty() {
        out = if ix.len() == 0 { "The list of files is still being made. Try again in a minute.".into() }
            else { format!("Nothing found for \"{query}\" among {} files and folders. Try fewer or other words.", ix.len()) };
    }
    out
}

fn largest() -> String {
    let ix = index().lock().unwrap();
    let mut v: Vec<&Item> = ix.items.iter().filter(|i| !i.folder).collect();
    v.sort_by_key(|i| std::cmp::Reverse(i.size));
    if v.is_empty() {
        return "The list of files is still being made. Try again in a minute.".into();
    }
    v.truncate(SHOWN);
    *listed().lock().unwrap() = v.iter().map(|i| ix.path(i)).collect();
    format!("Largest files (not counting Windows, programs and app data):\n{}", v.iter().enumerate().map(|(n, i)| format!("{}. {}", n + 1, ix.line(i))).collect::<Vec<_>>().join("\n"))
}

pub const TOPICS: [&str; 9] = ["hardware", "disk_space", "memory", "running_apps", "installed_apps", "startup_apps", "network", "battery", "largest_files"];

/// Facts about the PC, read when asked.
pub fn info(what: &str, apps: &[String], cancel: &AtomicBool) -> String {
    match what {
        "largest_files" => return largest(),
        "installed_apps" if !apps.is_empty() => return format!("{} apps in the Start menu: {}", apps.len(), apps.join(", ")),
        _ => {}
    }
    let script = match what {
        "hardware" => HARDWARE,
        "disk_space" => "Get-CimInstance Win32_LogicalDisk -Filter 'DriveType=3' | ForEach-Object { '{0} {1:N0} GB free of {2:N0} GB ({3:N0}% full) {4}' -f $_.DeviceID,($_.FreeSpace/1GB),($_.Size/1GB),(100-100*$_.FreeSpace/$_.Size),$_.VolumeName }",
        "memory" => "$o=Get-CimInstance Win32_OperatingSystem; 'RAM: {0:N1} GB in use of {1:N1} GB' -f (($o.TotalVisibleMemorySize-$o.FreePhysicalMemory)/1MB),($o.TotalVisibleMemorySize/1MB); 'Using the most:'; \
            Get-Process | Group-Object ProcessName | ForEach-Object { [pscustomobject]@{n=$_.Name;m=($_.Group | Measure-Object WorkingSet64 -Sum).Sum} } | Sort-Object m -Descending | Select-Object -First 10 | ForEach-Object { '- {0}: {1:N1} GB' -f $_.n,($_.m/1GB) }; \
            'Processor load: ' + (Get-CimInstance Win32_Processor | Measure-Object LoadPercentage -Average).Average + '%'",
        "running_apps" => "Get-Process | Where-Object MainWindowTitle | ForEach-Object { '- {0}: {1}' -f $_.ProcessName,$_.MainWindowTitle }",
        "startup_apps" => "Get-CimInstance Win32_StartupCommand | Sort-Object Name | ForEach-Object { '- ' + $_.Name }; 'They can be switched off in ms-settings:startupapps'",
        "network" => "Get-NetConnectionProfile -ErrorAction SilentlyContinue | ForEach-Object { '{0} over {1}, internet: {2}' -f $_.Name,$_.InterfaceAlias,$_.IPv4Connectivity }; Get-NetAdapter -Physical | ForEach-Object { '- {0} ({1}): {2} {3}' -f $_.Name,$_.InterfaceDescription,$_.Status,$_.LinkSpeed }",
        "battery" => "$b=Get-CimInstance Win32_Battery; if ($b) { 'Battery: ' + $b.EstimatedChargeRemaining + '%' } else { 'No battery: this is a desktop PC' }",
        _ => return format!("Error: unknown topic. Use one of: {}", TOPICS.join(", ")),
    };
    ask_windows(script, cancel)
}

const HARDWARE: &str = "$o=Get-CimInstance Win32_OperatingSystem; $c=Get-CimInstance Win32_Processor | Select-Object -First 1; $b=Get-CimInstance Win32_ComputerSystem; \
    'Computer: ' + $env:COMPUTERNAME + ' (' + $b.Manufacturer + ' ' + $b.Model + ')'; $o.Caption + ', version ' + $o.Version + ', started ' + $o.LastBootUpTime.ToString('yyyy-MM-dd HH:mm'); \
    'Processor: {0}, {1} cores' -f $c.Name.Trim(),$c.NumberOfCores; 'RAM: {0:N0} GB' -f ($b.TotalPhysicalMemory/1GB); \
    Get-CimInstance Win32_VideoController | ForEach-Object { 'Graphics: ' + $_.Name }; \
    Get-CimInstance Win32_DiskDrive | ForEach-Object { 'Drive: {0}, {1:N0} GB' -f $_.Model,($_.Size/1GB) }";

fn ask_windows(script: &str, cancel: &AtomicBool) -> String {
    if !cfg!(windows) {
        return "Error: this works only on Windows for now.".into();
    }
    let out = agent::run_command(&std::env::temp_dir(), script, Duration::from_secs(20), cancel);
    match out.strip_prefix("exit code 0") {
        Some(t) if !t.trim().is_empty() => t.trim().to_string(),
        Some(_) => "Windows didn't list anything for this.".into(),
        None => format!("Error: {out}"),
    }
}

/// The few lines about the PC that are in every conversation. Read once.
pub fn overview() -> &'static str {
    static O: OnceLock<String> = OnceLock::new();
    O.get_or_init(|| {
        let mut t = ask_windows(HARDWARE, &AtomicBool::new(false));
        if t.starts_with("Error") {
            t.clear();
        }
        if let Some(h) = crate::platform::home() {
            t.push_str(&format!("\nThe user's folder: {}", PathBuf::from(h).display()));
        }
        t
    })
}

// ---------------------------------------------------------------- inside files: only in folders the user picked

fn secret(path: &Path) -> bool {
    let n = path.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
    ["password", "passwd", "secret", "credential", "wallet", "id_rsa", "id_ed25519", "login data", "cookies", "recovery code", "seed phrase"].iter().any(|k| n.contains(k))
        || n.starts_with(".env") || [".kdbx", ".pem", ".key", ".pfx", ".p12", ".ppk", ".gpg", ".asc"].iter().any(|e| n.ends_with(e))
}
/// The real path of a file the assistant may read.
fn allowed(path: &str, folders: &[String]) -> Result<PathBuf, String> {
    let p = Path::new(path.trim().trim_matches('"')).canonicalize().map_err(|_| format!("{path} does not exist"))?;
    if !folders.iter().filter_map(|f| Path::new(f.trim()).canonicalize().ok()).any(|f| p.starts_with(f)) {
        return Err("this file is not in a folder the user let you read. They can add folders in Orbem: Settings, PC assistant. You can still open it for them with pc_open.".into());
    }
    if secret(&p) {
        return Err("this looks like a file with passwords or keys, which you never read".into());
    }
    Ok(p)
}
fn text_of(p: &Path) -> Result<String, String> {
    let len = std::fs::metadata(p).map_err(|e| e.to_string())?.len();
    if len > 20 << 20 {
        return Err("the file is too large to read".into());
    }
    let b = std::fs::read(p).map_err(|e| e.to_string())?;
    if p.extension().is_some_and(|e| e.eq_ignore_ascii_case("pdf")) {
        return docs::pdf_text(&b);
    }
    if b.iter().take(4_000).any(|&c| c == 0) {
        return Err("this is not a text file".into());
    }
    Ok(String::from_utf8_lossy(&b).into_owned())
}
pub fn read(path: &str, folders: &[String]) -> Result<String, String> {
    let p = allowed(path, folders)?;
    let t = text_of(&p)?;
    let short: String = t.chars().take(12_000).collect();
    let more = if short.len() < t.len() { "\n[the file goes on]" } else { "" };
    Ok(agent::untrusted(&p.file_name().unwrap_or_default().to_string_lossy(), &format!("{short}{more}")))
}
/// Text files in the picked folders that contain these words.
pub fn search_inside(text: &str, folders: &[String], cancel: &AtomicBool) -> Result<String, String> {
    const KINDS: [&str; 22] = ["txt", "md", "csv", "json", "log", "html", "htm", "xml", "yaml", "yml", "toml", "ini", "py", "js", "ts", "rs", "cs", "cpp", "h", "java", "ps1", "pdf"];
    let want = text.trim().to_lowercase();
    if want.is_empty() {
        return Err("what should I look for?".into());
    }
    if folders.is_empty() {
        return Err("the user hasn't picked folders you may read. They can do that in Orbem: Settings, PC assistant. find_on_pc still finds files by name.".into());
    }
    let ix = Index::build(&folders.iter().map(PathBuf::from).collect::<Vec<_>>(), cancel);
    let t = Instant::now();
    let mut out = vec![];
    let mut all = true;
    for i in ix.items.iter().filter(|i| !i.folder && i.size < 3 << 20 && i.name.rsplit_once('.').is_some_and(|(_, e)| KINDS.contains(&e.to_lowercase().as_str()))) {
        if out.len() >= SHOWN || t.elapsed() > Duration::from_secs(12) || cancel.load(Ordering::SeqCst) {
            all = false;
            break;
        }
        let p = ix.path(i);
        let Some(text) = (!secret(&p)).then(|| text_of(&p).ok()).flatten() else { continue };
        if let Some(l) = text.lines().find(|l| l.to_lowercase().contains(&want)) {
            out.push(format!("{}: {}", p.display(), l.trim().chars().take(160).collect::<String>()));
        }
    }
    if out.is_empty() {
        return Ok(format!("No file contains \"{text}\"{}", if all { "." } else { " in the part I got through in 12 seconds." }));
    }
    Ok(agent::untrusted("files", &out.join("\n")))
}

// ---------------------------------------------------------------- small helpers

fn size(b: u64) -> String {
    match b {
        0..1_000 => format!("{b} bytes"),
        1_000..1_000_000 => format!("{} KB", b / 1_000),
        1_000_000..1_000_000_000 => format!("{:.1} MB", b as f64 / 1e6),
        _ => format!("{:.1} GB", b as f64 / 1e9),
    }
}
/// yyyy-mm-dd (UTC) for a time in seconds.
fn day(secs: u32) -> String {
    let z = (secs / 86_400) as i64 + 719_468;
    let era = z / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    format!("{:04}-{m:02}-{:02}", yoe + era * 400 + (m <= 2) as i64, doy - (153 * mp + 2) / 5 + 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(files: &[(&str, &str)]) -> PathBuf {
        let d = std::env::temp_dir().join(format!("orbem-mypc-{}", uuid::Uuid::new_v4()));
        for (p, t) in files {
            let f = d.join(p);
            std::fs::create_dir_all(f.parent().unwrap()).unwrap();
            std::fs::write(f, t).unwrap();
        }
        d
    }
    fn names(ix: &Index, q: &str) -> Vec<String> {
        ix.find(q).iter().map(|i| i.name.to_string()).collect()
    }

    #[test]
    fn finds_files_the_way_people_ask() {
        let d = folder(&[("Taxes/2025/tax return.pdf", "x"), ("Taxes/tax notes.txt", "x"), ("Pictures/beach.jpg", "x"), ("Work/Budget 2026.xlsx", "x"), ("Work/budget.txt", "x"),
            ("app/node_modules/budget/index.js", "x"), (".secret/budget.txt", "x"), ("Rust/Cargo.toml", "x"), ("Rust/target/budget.txt", "x"), ("target/budget old.txt", "x")]);
        let ix = Index::build(&[d.clone()], &AtomicBool::new(false));
        assert_eq!(names(&ix, "my tax pdf from 2025"), ["tax return.pdf"]);
        assert_eq!(names(&ix, "the spreadsheet with the budget in it"), ["Budget 2026.xlsx"]);
        let all = names(&ix, "budget");
        assert_eq!(all[0], "budget.txt", "the exact name first");
        assert_eq!(all.len(), 3, "not in node_modules, hidden folders or build output: {all:?}");
        assert_eq!(names(&ix, "beach photos"), ["beach.jpg"]);
        assert_eq!(names(&ix, "pictures folder"), Vec::<String>::new(), "a kind of file, not a name");
        assert_eq!(names(&ix, "work folder"), ["Work"]);
        let e = folder(&[("warehouse.txt", "x"), ("a/house.txt", "x"), ("a/old house.txt", "x")]);
        assert_eq!(names(&Index::build(&[e.clone()], &AtomicBool::new(false)), "house.txt"), ["house.txt", "old house.txt", "warehouse.txt"]);
        std::fs::remove_dir_all(e).unwrap();
        assert!(names(&ix, "").is_empty() && names(&ix, "zebra").is_empty());
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn reads_only_picked_folders_and_never_secrets() {
        let d = folder(&[("ok/notes.txt", "The door code is on the fridge"), ("ok/passwords.txt", "hunter2 fridge"), ("ok/.env", "KEY=fridge"), ("other/diary.txt", "fridge")]);
        let ok = vec![d.join("ok").display().to_string()];
        let at = |p: &str| d.join(p).display().to_string();
        assert!(read(&at("ok/notes.txt"), &ok).unwrap().contains("door code"));
        for bad in ["ok/passwords.txt", "ok/.env", "other/diary.txt", "ok/../other/diary.txt", "ok/none.txt"] {
            assert!(read(&at(bad), &ok).is_err(), "{bad}");
        }
        assert!(read(&at("ok/notes.txt"), &[]).is_err());
        let found = search_inside("FRIDGE", &ok, &AtomicBool::new(false)).unwrap();
        assert!(found.contains("notes.txt") && !found.contains("hunter2") && !found.contains("KEY") && !found.contains("diary"), "{found}");
        assert!(search_inside("x", &[], &AtomicBool::new(false)).is_err());
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn a_number_or_a_miscopied_path_finds_the_listed_file() {
        let d = folder(&[("deep/er/plan.txt", "x"), ("a/x.txt", "x"), ("b/x.txt", "x")]);
        let (plan, a, b) = (d.join("deep").join("er").join("plan.txt"), d.join("a").join("x.txt"), d.join("b").join("x.txt"));
        *listed().lock().unwrap() = vec![a.clone(), plan.clone(), b];
        assert_eq!(resolve("2"), plan.display().to_string());
        assert_eq!(resolve("#1"), a.display().to_string());
        assert_eq!(resolve("/wrong/plan.txt"), plan.display().to_string());
        assert_eq!(resolve("/wrong/x.txt"), "/wrong/x.txt", "two have that name: no guessing");
        assert_eq!((resolve("9"), resolve("Spotify"), resolve("https://a.b/plan.txt")), ("9".into(), "Spotify".into(), "https://a.b/plan.txt".into()));
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn dates_and_sizes() {
        assert_eq!((day(0), day(951_782_400), day(1_798_416_000)), ("1970-01-01".into(), "2000-02-29".into(), "2026-12-28".into()));
        assert_eq!((size(12), size(4_200), size(3_066_386_464)), ("12 bytes".into(), "4 KB".into(), "3.1 GB".into()));
    }

    /// The real PC. By hand: cargo test live_my_pc -- --ignored --nocapture
    #[test]
    #[ignore]
    fn live_my_pc() {
        let t = Instant::now();
        let ix = Index::build(&roots(), &AtomicBool::new(false));
        println!("{} files and folders in {:.1}s", ix.len(), t.elapsed().as_secs_f64());
        let bytes: usize = ix.dirs.iter().map(|d| d.len() + 24).sum::<usize>() + ix.items.iter().map(|i| i.name.len() + std::mem::size_of::<Item>()).sum::<usize>();
        let t = Instant::now();
        let n = ix.find("orbem").len();
        println!("{} MB in memory; a search takes {} ms ({n} shown)", bytes / 1_000_000, t.elapsed().as_millis());
        for w in TOPICS.iter().filter(|w| !matches!(**w, "largest_files" | "installed_apps" | "running_apps")) {
            let t = Instant::now();
            let r = info(w, &[], &AtomicBool::new(false));
            assert!(!r.starts_with("Error"), "{w}: {r}");
            println!("{w}: {} lines in {:.1}s", r.lines().count(), t.elapsed().as_secs_f64());
        }
    }
}

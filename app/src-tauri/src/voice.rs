//! Live voice on this PC: whisper.cpp turns speech into text and Piper turns text into speech, both on the
//! CPU, so the graphics card stays free for the chat model. Piper stays loaded during a conversation:
//! starting it takes several times longer than speaking a sentence.

use serde::Serialize;
use serde_json::json;
use sha2::{Digest, Sha256};
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Mutex};
use std::time::Duration;

const WHISPER: &str = "whisper.cpp/bin/Release/whisper-cli.exe";
const WHISPER_MODEL: &str = "whisper.cpp/models/ggml-base.en.bin";
/// Much better at everyday speech than the small Whisper (7% of words wrong instead of 19% in our test), used when it is there.
const PARAKEET: &str = "whisper.cpp/bin/Release/parakeet-cli.exe";
const PARAKEET_MODEL: &str = "whisper.cpp/models/ggml-parakeet-tdt-0.6b-v3-q8_0.bin";
const PIPER: &str = "piper/bin/piper/piper.exe";
/// 904 speakers in one file, so every companion has a voice of its own (LibriTTS-R, CC BY 4.0).
const VOICES: &str = "piper/voices/en_US-libritts_r-medium.onnx";
/// The single voice earlier versions used: still fine when the one above is missing.
const ONE_VOICE: &str = "piper/voices/en_US-lessac-medium.onnx";

/// Where the voice files can be: the project's tools folder, or the app's data folder (one-click setup).
pub fn places(project_root: &str, data: &Path) -> [PathBuf; 2] {
    [Path::new(project_root).join("tools"), data.join("voice-tools")]
}
fn find(places: &[PathBuf], file: &str) -> Option<PathBuf> {
    // Piper needs a voice's settings file next to it
    let whole = |p: &PathBuf| p.is_file() && (p.extension().is_none_or(|e| e != "onnx") || p.with_extension("onnx.json").is_file());
    places.iter().map(|d| file.split('/').fold(d.clone(), |p, s| p.join(s))).find(whole)
}

#[derive(Serialize, Debug, PartialEq)]
pub struct Ready {
    /// speech recognition works
    pub stt: bool,
    /// speaking works
    pub tts: bool,
    /// each companion has a voice of its own
    pub voices: bool,
    /// one-click setup can get what is missing: its size in bytes, or 0
    pub missing: u64,
    pub setting_up: bool,
}
pub fn ready(places: &[PathBuf]) -> Ready {
    let has = |f| find(places, f).is_some();
    Ready { stt: has(WHISPER) && has(WHISPER_MODEL), tts: has(PIPER) && (has(VOICES) || has(ONE_VOICE)), voices: has(PIPER) && has(VOICES),
        missing: if cfg!(windows) { missing(places).iter().map(|p| p.size).sum() } else { 0 }, setting_up: BUSY.load(Ordering::SeqCst) }
}

fn quiet(exe: &Path) -> Command {
    let mut c = Command::new(exe);
    if let Some(dir) = exe.parent() {
        c.current_dir(dir);
    }
    c.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    c
}

// ---------------------------------------------------------------- listening

/// How much of whisper's 30-second window a recording needs (1500 steps, 50 a second). Its time goes
/// almost entirely into this, and most of what people say to a companion takes a few seconds.
fn window(wav_bytes: usize) -> usize {
    let seconds = wav_bytes.saturating_sub(44) as f64 / 32_000.0; // 16 kHz, 16 bit, mono
    ((seconds * 50.0) as usize + 128).clamp(512, 1500)
}

/// Speech → text. `wav` is a 16 kHz mono recording. `hint`: a name to listen for; it helps only the small model.
pub fn transcribe(places: &[PathBuf], tmp: &Path, wav: &[u8], hint: Option<&str>) -> Result<String, String> {
    let (Some(exe), Some(model)) = (find(places, WHISPER), find(places, WHISPER_MODEL)) else { return Err("speech recognition is not set up yet".into()) };
    std::fs::create_dir_all(tmp).map_err(|e| e.to_string())?;
    let file = tmp.join(format!("in-{}.wav", uuid::Uuid::new_v4()));
    std::fs::write(&file, wav).map_err(|e| e.to_string())?;
    let threads = (std::thread::available_parallelism().map_or(4, |n| n.get()) / 2).clamp(2, 8);
    let t = threads.to_string();
    let good = (find(places, PARAKEET), find(places, PARAKEET_MODEL));
    let mut c;
    if let (Some(exe), Some(model)) = good {
        c = quiet(&exe);
        c.arg("-m").arg(model).args(["-np", "-ng", "-t", &t, "-f"]).arg(&file);
    } else {
        c = quiet(&exe);
        c.arg("-m").arg(&model).arg("-f").arg(&file).args(["-nt", "-np", "-l", "en", "-t", &t]);
        if let Some(h) = hint {
            // a shorter window is quicker, but gets more words wrong
            c.arg("--prompt").arg(format!("{h}.")).args(["-ac", &window(wav.len()).to_string()]);
        }
    }
    let out = c.output();
    let _ = std::fs::remove_file(&file);
    let out = out.map_err(|e| format!("speech recognition failed to start: {e}"))?;
    Ok(words(&String::from_utf8_lossy(&out.stdout)))
}
/// Whisper describes sounds in brackets, like [BLANK_AUDIO] or (keyboard clicking): that is not speech.
fn words(text: &str) -> String {
    let (mut out, mut depth) = (String::new(), 0u32);
    for c in text.chars() {
        match c {
            '[' | '(' => depth += 1,
            ']' | ')' => depth = depth.saturating_sub(1),
            _ if depth == 0 => out.push(c),
            _ => {}
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

// ---------------------------------------------------------------- speaking

/// A running Piper: one line of JSON in, one line with the finished file's name out.
struct Speaker {
    child: Child,
    stdin: ChildStdin,
    done: mpsc::Receiver<()>,
    what: (PathBuf, PathBuf, String),
}
impl Drop for Speaker {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
static SPEAKER: Mutex<Option<Speaker>> = Mutex::new(None);

impl Speaker {
    fn start(what: &(PathBuf, PathBuf, String), tmp: &Path) -> Result<Speaker, String> {
        let mut child = quiet(&what.0).arg("--model").arg(&what.1).arg("--output_dir").arg(tmp)
            .args(["--json-input", "--quiet", "--length_scale", &what.2]).spawn().map_err(|e| format!("speech failed to start: {e}"))?;
        let (stdin, stdout) = (child.stdin.take().ok_or("no input")?, child.stdout.take().ok_or("no output")?);
        let (tx, done) = mpsc::channel();
        std::thread::spawn(move || {
            for l in BufReader::new(stdout).lines().map_while(Result::ok) {
                if !l.trim().is_empty() && tx.send(()).is_err() {
                    break;
                }
            }
        });
        Ok(Speaker { child, stdin, done, what: what.clone() })
    }
    fn say(&mut self, line: &str) -> Result<(), String> {
        self.stdin.write_all(line.as_bytes()).and_then(|_| self.stdin.flush()).map_err(|e| format!("speech stopped: {e}"))?;
        self.done.recv_timeout(Duration::from_secs(30)).map_err(|_| "speech produced no audio".to_string())
    }
}

/// Text → speech, as the bytes of a WAV file. `speed` < 1 is faster, > 1 slower (Piper's length scale).
/// `speaker` picks one of the voices in VOICES.
pub fn speak(places: &[PathBuf], tmp: &Path, text: &str, speed: f32, speaker: Option<u32>) -> Result<Vec<u8>, String> {
    let exe = find(places, PIPER).ok_or("the voice is not set up yet")?;
    let many = find(places, VOICES);
    let speaker = speaker.filter(|_| many.is_some());
    // Read-aloud style calls without a speaker keep the single voice when it is there
    let voice = if speaker.is_some() { many } else { find(places, ONE_VOICE).or(many) }.ok_or("the voice is not set up yet")?;
    std::fs::create_dir_all(tmp).map_err(|e| e.to_string())?;
    let what = (exe, voice, format!("{:.2}", speed.clamp(0.6, 1.6)));
    let wav = tmp.join(format!("out-{}.wav", uuid::Uuid::new_v4()));
    let mut line = json!({"text": text.split_whitespace().collect::<Vec<_>>().join(" "), "output_file": wav.display().to_string()});
    if let Some(n) = speaker {
        line["speaker_id"] = json!(n.min(903));
    }
    let line = format!("{line}\n");
    let mut held = SPEAKER.lock().unwrap_or_else(|e| e.into_inner());
    if held.as_ref().is_some_and(|s| s.what != what) {
        *held = None;
    }
    // a second try with a fresh Piper, in case the running one died
    let mut result = Err(String::new());
    for _ in 0..2 {
        if held.is_none() {
            *held = Some(Speaker::start(&what, tmp)?);
        }
        result = held.as_mut().unwrap().say(&line);
        if result.is_ok() {
            break;
        }
        *held = None;
    }
    drop(held);
    let data = std::fs::read(&wav);
    let _ = std::fs::remove_file(&wav);
    result?;
    data.map_err(|_| "speech produced no audio".into())
}
/// The conversation is over: give Piper's memory back.
pub fn rest() {
    *SPEAKER.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

// ---------------------------------------------------------------- one-click setup

struct Piece {
    /// the file that shows it is there
    have: &'static str,
    url: &'static str,
    size: u64,
    sha256: &'static str,
    /// a zip: unpack it into this folder
    unzip: Option<&'static str>,
}
const PIECES: [Piece; 5] = [
    Piece { have: WHISPER, url: "https://github.com/ggml-org/whisper.cpp/releases/download/b5130/whisper-bin-x64.zip", size: 8_573_270,
        sha256: "f9ec6c52a2e949b62ab51fa21d0d497958f9e41c3010c157c4e42932d5316f3c", unzip: Some("whisper.cpp/bin") },
    Piece { have: WHISPER_MODEL, url: "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-base.en.bin", size: 147_964_211,
        sha256: "a03779c86df3323075f5e796cb2ce5029f00ec8869eee3fdfb897afe36c6d002", unzip: None },
    Piece { have: PIPER, url: "https://github.com/rhasspy/piper/releases/download/2023.11.14-2/piper_windows_amd64.zip", size: 22_477_236,
        sha256: "f3c58906402b24f3a96d92145f58acba6d86c9b5db896d207f78dc80811efcea", unzip: Some("piper/bin") },
    // the settings first: a voice counts as there once both files are
    Piece { have: "piper/voices/en_US-libritts_r-medium.onnx.json", url: "https://huggingface.co/rhasspy/piper-voices/resolve/main/en/en_US/libritts_r/medium/en_US-libritts_r-medium.onnx.json",
        size: 20_123, sha256: "b471dc60d2d8335e819c393d196d6fbf792817f40051257b269878505bc9afb3", unzip: None },
    Piece { have: VOICES, url: "https://huggingface.co/rhasspy/piper-voices/resolve/main/en/en_US/libritts_r/medium/en_US-libritts_r-medium.onnx",
        size: 78_580_914, sha256: "10bb85e071d616fcf4071f369f1799d0491492ab3c5d552ec19fb548fac13195", unzip: None },
];
fn missing(places: &[PathBuf]) -> Vec<&'static Piece> {
    // a voice and its settings have to be side by side, so a new voice always brings its own
    let new_voice = find(places, VOICES).is_none();
    let from = |p: &Piece| if p.have.starts_with(VOICES) && new_voice { places.len().saturating_sub(1) } else { 0 };
    PIECES.iter().filter(|p| (p.have == VOICES && new_voice) || (p.have != VOICES && find(&places[from(p)..], p.have).is_none())).collect()
}

static BUSY: AtomicBool = AtomicBool::new(false);
static STOP: AtomicBool = AtomicBool::new(false);

#[derive(Serialize, Clone, Default, Debug)]
pub struct Progress {
    pub done: u64,
    pub total: u64,
    pub finished: bool,
    pub error: Option<String>,
}
pub fn stop_setup() {
    STOP.store(true, Ordering::SeqCst);
}
/// Download what is missing into the app's data folder. Every file is checked before it is used.
pub fn setup(places: [PathBuf; 2], tell: impl Fn(&Progress) + Send + 'static) -> Result<(), String> {
    if !cfg!(windows) {
        return Err("One-click voice setup is for Windows".into());
    }
    if BUSY.swap(true, Ordering::SeqCst) {
        return Ok(());
    }
    STOP.store(false, Ordering::SeqCst);
    std::thread::spawn(move || {
        let todo = missing(&places);
        let mut p = Progress { total: todo.iter().map(|x| x.size).sum(), ..Default::default() };
        let room = crate::fetch::free_space(places[1].parent().unwrap_or(&places[1]));
        let result = if room.is_some_and(|r| r < p.total * 2) { Err("There isn't enough free disk space for the voices.".to_string()) }
            else { todo.iter().try_for_each(|x| get(x, &places[1], &mut p, &tell)) };
        BUSY.store(false, Ordering::SeqCst);
        p.finished = true;
        p.error = result.err();
        tell(&p);
    });
    Ok(())
}
fn get(x: &Piece, dir: &Path, p: &mut Progress, tell: &dyn Fn(&Progress)) -> Result<(), String> {
    let place = |f: &str| f.split('/').fold(dir.to_path_buf(), |p, s| p.join(s));
    let to = if x.unzip.is_some() { dir.join(x.url.rsplit('/').next().unwrap_or("piece.zip")) } else { place(x.have) };
    let err = |e: std::io::Error| format!("{}: {e}", to.display());
    std::fs::create_dir_all(to.parent().unwrap_or(dir)).map_err(err)?;
    let part = to.with_extension("part");
    let start = p.done;
    download(x.url, &part, x.size, &mut |n| {
        p.done = start + n;
        tell(p);
    })?;
    if hash(&part).map_err(err)? != x.sha256 {
        let _ = std::fs::remove_file(&part);
        return Err("A voice file arrived damaged, so it was thrown away. Try again.".into());
    }
    std::fs::rename(&part, &to).map_err(err)?;
    if let Some(folder) = x.unzip {
        let into = place(folder);
        std::fs::create_dir_all(&into).map_err(err)?;
        // Windows brings its own tar, which reads zip files
        let tar = Path::new(&std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into())).join("System32").join("tar.exe");
        let out = quiet(&tar).arg("-xf").arg(&to).arg("-C").arg(&into).output().map_err(|e| format!("could not unpack the voice files: {e}"))?;
        let _ = std::fs::remove_file(&to);
        if !out.status.success() || !place(x.have).is_file() {
            return Err("The voice files could not be unpacked.".into());
        }
    }
    p.done = start + x.size;
    tell(p);
    Ok(())
}
/// Go on where an earlier try stopped; give up after four tries without progress.
fn download(url: &str, part: &Path, size: u64, tell: &mut dyn FnMut(u64)) -> Result<(), String> {
    let mut tries = 0;
    loop {
        let mut at = std::fs::metadata(part).map_or(0, |m| m.len());
        if at > size {
            let _ = std::fs::remove_file(part);
            at = 0;
        }
        if at == size {
            return Ok(());
        }
        let from = at;
        let mut why = "the connection was lost".to_string();
        match crate::fetch::pieces(url, at) {
            Ok(rx) => {
                let mut f = std::fs::OpenOptions::new().create(true).append(true).open(part).map_err(|e| format!("{}: {e}", part.display()))?;
                while let Ok(b) = rx.recv_timeout(Duration::from_secs(30)) {
                    if STOP.load(Ordering::SeqCst) {
                        return Err("Stopped".into());
                    }
                    f.write_all(&b).map_err(|e| format!("{}: {e}", part.display()))?;
                    at += b.len() as u64;
                    tell(at.min(size));
                }
            }
            Err((e, last)) => {
                why = e;
                if last {
                    tries = 4;
                }
            }
        }
        if at == size {
            return Ok(());
        }
        tries = if at > from { 1 } else { tries + 1 };
        if tries >= 4 {
            return Err(format!("Couldn't download the voices: {why}. What arrived is kept, so trying again goes on from there."));
        }
        std::thread::sleep(Duration::from_millis(700 * tries));
    }
}
fn hash(p: &Path) -> std::io::Result<String> {
    let (mut f, mut h, mut buf) = (std::fs::File::open(p)?, Sha256::new(), vec![0u8; 1 << 18]);
    loop {
        match f.read(&mut buf)? {
            0 => return Ok(h.finalize().iter().map(|b| format!("{b:02x}")).collect()),
            n => h.update(&buf[..n]),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn listens_only_as_long_as_needed() {
        let s = |n: f64| window(44 + (n * 32_000.0) as usize);
        assert_eq!((s(0.5), s(3.0), s(12.0), s(30.0), s(90.0)), (512, 512, 728, 1500, 1500));
    }
    #[test]
    fn sounds_are_not_words() {
        assert_eq!(words(" [BLANK_AUDIO]\n"), "");
        assert_eq!(words(" (keyboard clicking) Hello\n there. [ Silence ]"), "Hello there.");
    }
    #[test]
    fn finds_files_in_either_place() {
        let d = std::env::temp_dir().join(format!("orbem-voice-{}", uuid::Uuid::new_v4()));
        let p = places(&d.join("project").display().to_string(), &d.join("data"));
        let put = |root: &Path, f: &str| {
            let to = f.split('/').fold(root.to_path_buf(), |p, s| p.join(s));
            std::fs::create_dir_all(to.parent().unwrap()).unwrap();
            std::fs::write(to, "x").unwrap();
        };
        assert!(!ready(&p).stt && !ready(&p).tts);
        if cfg!(windows) {
            assert_eq!(ready(&p).missing, PIECES.iter().map(|x| x.size).sum::<u64>());
        }
        put(&p[0], WHISPER);
        put(&p[1], WHISPER_MODEL); // a mix of both places works
        put(&p[1], PIPER);
        put(&p[0], &format!("{VOICES}.json")); // settings in the other place are no use
        assert_eq!(missing(&p).iter().map(|x| x.have).collect::<Vec<_>>(), [&format!("{VOICES}.json"), VOICES]);
        put(&p[1], VOICES);
        assert!(ready(&p).stt && !ready(&p).tts, "a voice without its settings file can't speak");
        put(&p[1], &format!("{VOICES}.json"));
        let r = ready(&p);
        assert!(r.tts && r.voices && r.missing == 0);
        let _ = std::fs::remove_dir_all(&d);
    }
    /// A local server that hangs up halfway through the first answer, then goes on where asked.
    #[cfg(windows)]
    fn flaky_server(body: Vec<u8>) -> String {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/voice.zip", l.local_addr().unwrap());
        std::thread::spawn(move || {
            for (i, c) in l.incoming().enumerate() {
                let mut c = c.unwrap();
                let mut head = String::new();
                let mut r = BufReader::new(c.try_clone().unwrap());
                while r.read_line(&mut head).unwrap_or(0) > 2 {}
                let at: usize = head.to_lowercase().split("range: bytes=").nth(1).and_then(|t| t.split('-').next()?.parse().ok()).unwrap_or(0);
                let _ = write!(c, "HTTP/1.1 206 Partial Content\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len() - at);
                let end = if i == 0 { body.len() / 2 } else { body.len() };
                let _ = c.write_all(&body[at.min(end)..end]);
            }
        });
        url
    }
    #[cfg(windows)]
    #[test]
    fn setup_goes_on_after_a_lost_connection_and_checks_what_arrives() {
        let d = std::env::temp_dir().join(format!("orbem-voice-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(d.join("src").join("piper")).unwrap();
        std::fs::write(d.join("src").join("piper").join("piper.exe"), vec![7u8; 90_000]).unwrap();
        let made = Command::new("C:\\Windows\\System32\\tar.exe").current_dir(d.join("src")).args(["-a", "-cf", "../made.zip", "piper"]).status().unwrap();
        assert!(made.success());
        let zip = std::fs::read(d.join("made.zip")).unwrap();
        let sha: &'static str = Box::leak(hash(&d.join("made.zip")).unwrap().into_boxed_str());
        let url: &'static str = Box::leak(flaky_server(zip.clone()).into_boxed_str());
        let to = d.join("data with space");
        let seen = std::cell::RefCell::new(vec![]);
        let mut p = Progress { total: zip.len() as u64, ..Default::default() };
        let piece = |sha256| Piece { have: PIPER, url, size: zip.len() as u64, sha256, unzip: Some("piper/bin") };
        // not the file we expect: nothing is unpacked or kept
        assert!(get(&piece("00"), &to, &mut p, &|_| {}).unwrap_err().contains("damaged"));
        assert!(find(&[to.clone()], PIPER).is_none() && std::fs::read_dir(&to).unwrap().next().is_none());
        p.done = 0;
        get(&piece(sha), &to, &mut p, &|p| seen.borrow_mut().push(p.done)).unwrap();
        assert_eq!(std::fs::read(find(&[to.clone()], PIPER).unwrap()).unwrap().len(), 90_000);
        assert!(!to.join("voice.zip").exists() && seen.borrow().is_sorted() && p.done == p.total);
        let _ = std::fs::remove_dir_all(&d);
    }
    /// Uses the real engine in the project's tools folder.
    #[test]
    #[ignore]
    fn live_every_companion_speaks_and_is_understood() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("..");
        let tmp = std::env::temp_dir().join(format!("orbem-voice-{}", uuid::Uuid::new_v4()));
        let p = places(&root.display().to_string(), &tmp);
        assert!(ready(&p).voices && ready(&p).stt);
        speak(&p, &tmp, "Hi.", 1.0, Some(0)).unwrap();
        let mut seen = std::collections::HashSet::new();
        for n in [590, 600, 800, 150] {
            let t = std::time::Instant::now();
            let wav = speak(&p, &tmp, "Hello there, shall we get started?", 1.0, Some(n)).unwrap();
            println!("speaker {n}: {} ms", t.elapsed().as_millis());
            assert!(wav.starts_with(b"RIFF") && seen.insert(wav.clone()));
            let t = std::time::Instant::now();
            // whisper wants 16 kHz: keep 16 of every 22.05 samples
            let pcm: Vec<i16> = wav[44..].chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]])).collect();
            let low: Vec<u8> = (0..(pcm.len() as f64 / 22_050.0 * 16_000.0) as usize).flat_map(|i| pcm[(i as f64 * 22_050.0 / 16_000.0) as usize].to_le_bytes()).collect();
            let mut w = wav[..44].to_vec();
            w[4..8].copy_from_slice(&(36 + low.len() as u32).to_le_bytes());
            w[24..28].copy_from_slice(&16_000u32.to_le_bytes());
            w[28..32].copy_from_slice(&32_000u32.to_le_bytes());
            w[40..44].copy_from_slice(&(low.len() as u32).to_le_bytes());
            w.extend(low);
            let heard = transcribe(&p, &tmp, &w, None).unwrap().to_lowercase();
            println!("  heard in {} ms: {heard}", t.elapsed().as_millis());
            assert!(heard.contains("shall we get started"), "{heard}");
        }
        rest();
        let _ = std::fs::remove_dir_all(&tmp);
    }
}

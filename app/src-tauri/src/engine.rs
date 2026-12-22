//! Model integration: owns the local inference process (`python -m aicoder.serve` from the project's
//! virtual environment), which loads the model the same way training and evaluation do. Requests and
//! events are JSON lines over stdin/stdout. This module streams tokens to the UI, handles Stop
//! (cancellation), saves finished replies to SQLite and keeps a status the UI can display.

use crate::db::Message;
use crate::settings::Settings;
use crate::AppState;
use serde::Serialize;
use serde_json::{json, Value};
use std::collections::VecDeque;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager};

#[derive(Debug, Clone, Serialize, Default)]
pub struct ModelStatus {
    /// stopped | starting | loading | ready | generating | error
    pub state: String,
    pub backend: String,
    pub model: Option<String>,
    pub model_path: Option<String>,
    pub adapter: Option<String>,
    /// where inference actually runs, as reported by PyTorch after loading
    pub device: Option<String>,
    pub quantization: Option<String>,
    pub vram_allocated_gb: Option<f64>,
    pub vram_total_gb: Option<f64>,
    /// llama.cpp: what the model takes in RAM, and how many layers it has
    pub ram_gb: Option<f64>,
    pub layers: Option<u64>,
    pub load_seconds: Option<f64>,
    pub torch: Option<String>,
    pub error: Option<String>,
    /// last lines the inference process wrote to stderr (shown with errors)
    pub log_tail: Vec<String>,
    pub log_path: String,
}

pub(crate) struct ActiveGen {
    gen_id: String,
    conversation_id: String,
    buf: String,
    /// thinking-mode reasoning (shown collapsed, saved in meta.reasoning, not sent back to the model)
    think: String,
    meta: Value,
}

pub(crate) struct Inner {
    pub(crate) epoch: u64,
    pub(crate) child: Option<Child>,
    pub(crate) stdin: Option<ChildStdin>,
    /// set when the llama.cpp backend (llama-server) is running: its local port
    pub(crate) llama_port: Option<u16>,
    /// Stop for llama.cpp generations (the Python engine cancels over stdin instead)
    pub(crate) cancel_flag: Arc<std::sync::atomic::AtomicBool>,
    pub(crate) status: ModelStatus,
    pub(crate) active: Option<ActiveGen>,
    pub(crate) tail: VecDeque<String>,
    /// llama.cpp: the chat whose processed history (prompt cache) slot 0 holds right now
    pub(crate) slot_conv: Option<String>,
    /// llama.cpp: the model file running, for naming saved prompt caches
    pub(crate) slot_model: String,
}

pub struct Engine {
    app: AppHandle,
    pub(crate) log_path: PathBuf,
    pub(crate) inner: Mutex<Inner>,
}

#[derive(Clone, Serialize)]
struct TokenEvent<'a> {
    conversation_id: &'a str,
    gen_id: &'a str,
    text: &'a str,
}

#[derive(Clone, Serialize)]
struct DoneEvent {
    conversation_id: String,
    gen_id: String,
    reason: String,
    message: Option<Message>,
    error: Option<String>,
}

fn display_model_name(model_path: &str) -> String {
    // .../models--ibm-granite--granite-4.2-8b/snapshots/<rev>  ->  ibm-granite/granite-4.2-8b
    let p = Path::new(model_path);
    for anc in p.ancestors() {
        if let Some(n) = anc.file_name().and_then(|n| n.to_str()) {
            if let Some(rest) = n.strip_prefix("models--") {
                return rest.replacen("--", "/", 1);
            }
        }
    }
    p.file_name().and_then(|n| n.to_str()).unwrap_or(model_path).to_string()
}

fn adapter_name(adapter_path: &str) -> String {
    // .../runs/pilot-short-001/adapter -> pilot-short-001
    let p = Path::new(adapter_path);
    let leaf = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
    if leaf == "adapter" {
        if let Some(run) = p.parent().and_then(|x| x.file_name()).and_then(|n| n.to_str()) {
            return run.to_string();
        }
    }
    leaf.to_string()
}

impl Engine {
    pub fn new(app: AppHandle, log_path: PathBuf) -> Arc<Self> {
        Arc::new(Self {
            app,
            inner: Mutex::new(Inner {
                epoch: 0,
                child: None,
                stdin: None,
                llama_port: None,
                slot_conv: None,
                slot_model: String::new(),
                cancel_flag: Arc::new(std::sync::atomic::AtomicBool::new(false)),
                status: ModelStatus {
                    state: "stopped".into(),
                    log_path: log_path.display().to_string(),
                    ..Default::default()
                },
                active: None,
                tail: VecDeque::new(),
            }),
            log_path,
        })
    }

    pub(crate) fn app(&self) -> &AppHandle {
        &self.app
    }

    pub fn status(&self) -> ModelStatus {
        let g = self.inner.lock().unwrap();
        let mut s = g.status.clone();
        s.log_tail = g.tail.iter().cloned().collect();
        s
    }

    /// Append a note of Orbem's own to the inference log.
    pub(crate) fn log_line(&self, line: &str) {
        use std::io::Write as _;
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&self.log_path) {
            let _ = writeln!(f, "{line}");
        }
    }

    pub(crate) fn emit_status(&self) {
        let _ = self.app.emit("model-status", self.status());
    }

    pub(crate) fn set_error(&self, msg: String) {
        {
            let mut g = self.inner.lock().unwrap();
            g.status.state = "error".into();
            g.status.error = Some(msg);
        }
        self.emit_status();
    }

    /// Start (or restart) the inference process and ask it to load the model in `s`.
    pub fn start(self: &Arc<Self>, s: &Settings) {
        self.stop_process("model restarted");
        if s.model_choice == "gguf" {
            return crate::llama::start(self, s);
        }
        // a diffusion model runs in the same Python process as Granite, loaded with kind = diffusion
        let diffusion = s.model_choice == "diffusion";
        let s_diff;
        let s = if diffusion {
            s_diff = Settings { model_path: s.diffusion_path.clone(), use_adapter: false, ..s.clone() };
            &s_diff
        } else {
            s
        };
        let adapter = (s.use_adapter && !s.adapter_path.trim().is_empty()).then(|| s.adapter_path.clone());
        let epoch;
        {
            let mut g = self.inner.lock().unwrap();
            g.epoch += 1;
            epoch = g.epoch;
            g.tail.clear();
            g.status = ModelStatus {
                state: "starting".into(),
                backend: format!(
                    "Python inference process: {} -m aicoder.serve (PyTorch + Transformers{})",
                    s.python_path,
                    if diffusion { ", diffusion decoding" } else { "" }
                ),
                model: Some(display_model_name(&s.model_path)),
                model_path: Some(s.model_path.clone()),
                adapter: adapter.as_deref().map(adapter_name),
                log_path: self.log_path.display().to_string(),
                ..Default::default()
            };
        }
        self.emit_status();

        // clear, specific errors before spawning anything
        if !Path::new(&s.python_path).is_file() {
            return self.set_error(format!(
                "Python not found at {}. Set the project's .venv python.exe in Settings.",
                s.python_path
            ));
        }
        if !Path::new(&s.project_root).join("src").join("aicoder").join("serve.py").is_file() {
            return self.set_error(format!(
                "aicoder project not found at {} (expected src\\aicoder\\serve.py). Set the project folder in Settings.",
                s.project_root
            ));
        }
        if !Path::new(&s.model_path).join("config.json").is_file() {
            return self.set_error(format!(
                "Model folder not found or has no config.json: {}. Set the model folder in Settings.",
                s.model_path
            ));
        }
        if let Some(a) = &adapter {
            if !Path::new(a).join("adapter_config.json").is_file() {
                return self.set_error(format!(
                    "Adapter folder has no adapter_config.json: {a}. Fix the path or turn the adapter off in Settings."
                ));
            }
        }

        let mut cmd = Command::new(&s.python_path);
        cmd.args(["-m", "aicoder.serve"])
            .current_dir(&s.project_root)
            .env("PYTHONUNBUFFERED", "1")
            .env("PYTHONIOENCODING", "utf-8")
            .env("HF_HUB_OFFLINE", "1") // never download: use only the files already on disk
            .env("TRANSFORMERS_OFFLINE", "1")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            cmd.creation_flags(CREATE_NO_WINDOW);
        }
        let mut child = match cmd.spawn() {
            Ok(c) => c,
            Err(e) => return self.set_error(format!("could not start the inference process: {e}")),
        };
        let stdout = child.stdout.take().unwrap();
        let stderr = child.stderr.take().unwrap();
        let mut stdin = child.stdin.take().unwrap();
        let load = json!({
            "op": "load",
            "model_path": s.model_path,
            "adapter_path": adapter,
            "max_vram_fraction": s.max_vram_fraction,
            "kind": if diffusion { "diffusion" } else { "autoregressive" },
        });
        let _ = writeln!(stdin, "{load}").and_then(|_| stdin.flush());
        {
            let mut g = self.inner.lock().unwrap();
            g.child = Some(child);
            g.stdin = Some(stdin);
        }

        let me = Arc::clone(self);
        std::thread::spawn(move || {
            for line in BufReader::new(stdout).lines() {
                let Ok(line) = line else { break };
                match serde_json::from_str::<Value>(&line) {
                    Ok(v) => me.handle(epoch, v),
                    Err(_) => me.push_log(epoch, format!("[stdout] {line}")),
                }
            }
            me.on_exit(epoch);
        });
        let me = Arc::clone(self);
        std::thread::spawn(move || me.pump_stderr(epoch, stderr));
    }

    pub(crate) fn pump_stderr(&self, epoch: u64, mut stderr: impl Read) {
        let mut log = std::fs::OpenOptions::new().create(true).append(true).open(&self.log_path).ok();
        if let Some(f) = log.as_mut() {
            let _ = writeln!(f, "\n===== inference process started ({}) =====", crate::db::now_ms());
        }
        let mut buf = [0u8; 4096];
        let mut pending = String::new();
        while let Ok(n) = stderr.read(&mut buf) {
            if n == 0 {
                break;
            }
            if let Some(f) = log.as_mut() {
                let _ = f.write_all(&buf[..n]);
            }
            pending.push_str(&String::from_utf8_lossy(&buf[..n]));
            // progress bars redraw with \r: keep only the latest state of each line
            while let Some(i) = pending.find('\n') {
                let line: String = pending.drain(..=i).collect();
                let line = line.trim_end().rsplit('\r').next().unwrap_or("").trim().to_string();
                if !line.is_empty() {
                    self.push_log(epoch, line);
                }
            }
        }
    }

    fn push_log(&self, epoch: u64, line: String) {
        let mut g = self.inner.lock().unwrap();
        if g.epoch != epoch {
            return;
        }
        g.tail.push_back(line);
        while g.tail.len() > 30 {
            g.tail.pop_front();
        }
    }

    pub(crate) fn on_exit(&self, epoch: u64) {
        std::thread::sleep(Duration::from_millis(300)); // let the stderr pump catch the last lines
        let (msg, active) = {
            let mut g = self.inner.lock().unwrap();
            if g.epoch != epoch {
                return; // we stopped it on purpose
            }
            let code = g.child.as_mut().and_then(|c| c.try_wait().ok().flatten()).map(|s| s.to_string());
            g.child = None;
            g.stdin = None;
            let last = g.tail.back().cloned().unwrap_or_default();
            let loading = g.llama_port.is_some() && matches!(g.status.state.as_str(), "starting" | "loading");
            let msg = format!(
                "The inference process exited unexpectedly ({}). Last output: {last}{}",
                code.unwrap_or_else(|| "no exit code".into()),
                if loading { ". If you just changed Settings → GPU, CPU & RAM, choose Reset there" } else { "" }
            );
            g.status.state = "error".into();
            g.status.error = Some(msg.clone());
            (msg, g.active.take())
        };
        if let Some(a) = active {
            self.finish_with_error(a, msg);
        }
        self.emit_status();
    }

    pub(crate) fn handle(&self, epoch: u64, v: Value) {
        let ev = v["ev"].as_str().unwrap_or("").to_string();
        let id = v["id"].as_str().map(str::to_string);
        let mut g = self.inner.lock().unwrap();
        if g.epoch != epoch {
            return;
        }
        match ev.as_str() {
            "ready" => {}
            "loading" => {
                g.status.state = "loading".into();
                drop(g);
                self.emit_status();
            }
            "loaded" => {
                let st = &mut g.status;
                st.state = "ready".into();
                st.error = None;
                st.device = v["device"].as_str().map(str::to_string);
                st.quantization = v["quantization"].as_str().map(str::to_string);
                st.vram_allocated_gb = v["vram_allocated_gb"].as_f64();
                st.vram_total_gb = v["vram_total_gb"].as_f64();
                st.ram_gb = v["ram_gb"].as_f64();
                st.layers = v["layers"].as_u64();
                st.load_seconds = v["load_seconds"].as_f64();
                st.torch = v["torch"].as_str().map(str::to_string);
                drop(g);
                self.emit_status();
            }
            "load_error" => {
                g.status.state = "error".into();
                g.status.error = Some(format!("Model failed to load: {}", v["error"].as_str().unwrap_or("unknown error")));
                drop(g);
                self.emit_status();
            }
            "start" => {
                if let Some(a) = g.active.as_mut().filter(|a| Some(&a.gen_id) == id.as_ref()) {
                    a.meta["prompt_tokens"] = v["prompt_tokens"].clone();
                    a.meta["dropped_messages"] = v["dropped_messages"].clone();
                }
            }
            "token" | "think" => {
                let text = v["text"].as_str().unwrap_or("");
                if let Some(a) = g.active.as_mut().filter(|a| Some(&a.gen_id) == id.as_ref()) {
                    let event = if ev == "token" {
                        a.buf.push_str(text);
                        "gen-token"
                    } else {
                        a.think.push_str(text);
                        "gen-think"
                    };
                    let payload = TokenEvent { conversation_id: &a.conversation_id, gen_id: &a.gen_id, text };
                    let _ = self.app.emit(event, payload);
                }
            }
            // an agent tool call (new or updated): kept in the reply's meta.tools, shown as a card
            "tool" => {
                if let Some(a) = g.active.as_mut().filter(|a| Some(&a.gen_id) == id.as_ref()) {
                    let call = v["call"].clone();
                    let cid = call["id"].clone();
                    let offset = a.buf.encode_utf16().count();
                    if !a.meta["tools"].is_array() {
                        a.meta["tools"] = json!([]);
                    }
                    let list = a.meta["tools"].as_array_mut().unwrap();
                    match list.iter_mut().find(|c| c["id"] == cid) {
                        Some(c) => {
                            for (k, val) in call.as_object().into_iter().flatten() {
                                c[k] = val.clone();
                            }
                        }
                        None => {
                            let mut c = call.clone();
                            c["offset"] = json!(offset);
                            list.push(c);
                        }
                    }
                    let full = list.iter().find(|c| c["id"] == cid).cloned().unwrap_or(call);
                    let _ = self.app.emit("gen-tool", json!({"gen_id": a.gen_id, "conversation_id": a.conversation_id, "call": full}));
                }
            }
            // a diffusion model's whole current draft: it replaces what was shown so far
            "replace" => {
                let text = v["text"].as_str().unwrap_or("");
                if let Some(a) = g.active.as_mut().filter(|a| Some(&a.gen_id) == id.as_ref()) {
                    a.buf = text.to_string();
                    let payload = TokenEvent { conversation_id: &a.conversation_id, gen_id: &a.gen_id, text };
                    let _ = self.app.emit("gen-replace", payload);
                }
            }
            // the model went round in circles: take the repeated end away again
            "trim" => {
                if let Some(a) = g.active.as_mut().filter(|a| Some(&a.gen_id) == id.as_ref()) {
                    let think = v["think"] == true;
                    let buf = if think { &mut a.think } else { &mut a.buf };
                    let mut keep = buf.len().saturating_sub(v["cut"].as_u64().unwrap_or(0) as usize);
                    while !buf.is_char_boundary(keep) {
                        keep -= 1;
                    }
                    buf.truncate(keep);
                    let text = buf.clone();
                    let payload = TokenEvent { conversation_id: &a.conversation_id, gen_id: &a.gen_id, text: &text };
                    let _ = self.app.emit(if think { "gen-think-replace" } else { "gen-replace" }, payload);
                }
            }
            "mid-summary" => {
                if let Some(a) = g.active.as_mut().filter(|a| Some(&a.gen_id) == id.as_ref()) {
                    a.meta["mid_summary"] = json!({
                        "text": v["text"], "bytes": a.buf.len(),
                        "tools": a.meta["tools"].as_array().map_or(0, Vec::len)
                    });
                }
            }
            "done" => {
                if g.active.as_ref().map(|a| &a.gen_id) != id.as_ref() {
                    return;
                }
                let mut a = g.active.take().unwrap();
                g.status.state = "ready".into();
                drop(g);
                for k in ["reason", "tokens", "seconds", "tok_s", "ttft_s", "prompt_tokens", "last_output", "error",
                    "continuations", "compactions", "max_new_tokens"] {
                    if let Some(value) = v.get(k) { a.meta[k] = value.clone(); }
                }
                self.finish(a, v["reason"].as_str().unwrap_or("eos").to_string(), v["error"].as_str().map(str::to_string));
                self.emit_status();
            }
            "error" => {
                let msg = v["error"].as_str().unwrap_or("unknown error").to_string();
                if id.is_some() && g.active.as_ref().map(|a| &a.gen_id) == id.as_ref() {
                    let a = g.active.take().unwrap();
                    g.status.state = "ready".into();
                    drop(g);
                    self.finish_with_error(a, msg);
                    self.emit_status();
                } else {
                    g.tail.push_back(format!("[error] {msg}"));
                }
            }
            _ => {}
        }
    }

    fn finish_with_error(&self, mut a: ActiveGen, error: String) {
        a.meta["reason"] = json!("error");
        a.meta["error"] = json!(error);
        self.finish(a, "error".into(), Some(error));
    }

    /// Save the reply (also partial ones, e.g. after Stop) and tell the UI.
    fn finish(&self, mut a: ActiveGen, reason: String, error: Option<String>) {
        let mut message = None;
        let mut error = error;
        if !a.think.trim().is_empty() {
            a.meta["reasoning"] = json!(a.think.trim());
        }
        // the reply changed files: it can be undone
        if self.log_path.parent().is_some_and(|d| d.join("checkpoints").join(&a.gen_id).join("manifest.json").is_file()) {
            a.meta["checkpoint"] = json!(a.gen_id);
        }
        if !a.buf.trim().is_empty() || !a.think.trim().is_empty() || a.meta["tools"].is_array() {
            let state = self.app.state::<AppState>();
            let db = state.db.lock().unwrap();
            match db.add_message(&a.conversation_id, "assistant", &a.buf, &a.meta) {
                Ok(m) => message = Some(m),
                Err(e) => error = Some(format!("reply could not be saved: {e}")),
            }
        }
        let _ = self.app.emit(
            "gen-done",
            DoneEvent { conversation_id: a.conversation_id, gen_id: a.gen_id, reason, message, error },
        );
    }

    fn write_line(g: &mut Inner, v: &Value) -> Result<(), String> {
        let stdin = g.stdin.as_mut().ok_or("the inference process is not running")?;
        writeln!(stdin, "{v}").and_then(|_| stdin.flush()).map_err(|e| format!("inference process pipe: {e}"))
    }

    /// Start generating a reply for `conversation_id` from `messages` (the whole history).
    pub fn generate(self: &Arc<Self>, conversation_id: &str, messages: Vec<Value>, s: &Settings) -> Result<String, String> {
        let gen_id = uuid::Uuid::new_v4().to_string();
        {
            let mut g = self.inner.lock().unwrap();
            match g.status.state.as_str() {
                "ready" => {}
                "generating" => return Err("a reply is already being generated: stop it first".into()),
                "error" => return Err(format!("the model is not available: {}", g.status.error.clone().unwrap_or_default())),
                other => return Err(format!("the model is not ready yet ({other})")),
            }
            let eff = crate::settings::effort_params(s);
            if g.llama_port.is_none() {
                let req = json!({
                    "op": "generate",
                    "id": gen_id,
                    "messages": messages,
                    "max_new_tokens": eff.max_new_tokens,
                    "temperature": s.temperature,
                    "top_p": 0.95,
                    "context_tokens": s.context_tokens,
                    "enable_thinking": eff.thinking,
                });
                Self::write_line(&mut g, &req)?;
            }
            let gguf = g.llama_port.is_some();
            if gguf {
                g.cancel_flag = Arc::new(std::sync::atomic::AtomicBool::new(false));
            }
            let meta = json!({
                "model": g.status.model,
                "adapter": g.status.adapter,
                "device": g.status.device,
                "temperature": s.temperature,
                "max_new_tokens": if gguf { s.gguf_reply_tokens } else { eff.max_new_tokens },
                "thinking": eff.thinking,
                "effort": s.effort,
                "context_tokens": if gguf { s.gguf_ctx_now() } else { s.context_tokens },
            });
            g.active = Some(ActiveGen {
                gen_id: gen_id.clone(),
                conversation_id: conversation_id.into(),
                buf: String::new(),
                think: String::new(),
                meta,
            });
            g.status.state = "generating".into();
        }
        self.emit_status();
        // llama.cpp backend: stream from llama-server in a thread (it feeds the same events as the Python engine)
        let port = self.inner.lock().unwrap().llama_port;
        if let Some(port) = port {
            crate::llama::generate(self, port, gen_id.clone(), conversation_id, messages, s);
        }
        Ok(gen_id)
    }

    /// Stop the running generation. The partial reply is kept and saved.
    pub fn cancel(&self) -> Result<bool, String> {
        let mut g = self.inner.lock().unwrap();
        let Some(id) = g.active.as_ref().map(|a| a.gen_id.clone()) else { return Ok(false) };
        if g.llama_port.is_some() {
            g.cancel_flag.store(true, std::sync::atomic::Ordering::SeqCst);
            return Ok(true);
        }
        Self::write_line(&mut g, &json!({"op": "cancel", "id": id}))?;
        Ok(true)
    }

    /// The id of the reply being written, if any.
    pub fn active_gen(&self) -> Option<String> {
        self.inner.lock().unwrap().active.as_ref().map(|a| a.gen_id.clone())
    }

    pub fn active_conversation(&self) -> Option<String> {
        self.inner.lock().unwrap().active.as_ref().map(|a| a.conversation_id.clone())
    }

    /// Ask the process to exit (closing stdin also stops it), then kill it if it hasn't after 8 s.
    pub fn stop_process(&self, why: &str) {
        let (child, stdin, active, was_llama) = {
            let mut g = self.inner.lock().unwrap();
            g.epoch += 1; // its reader threads become stale and ignore further output
            g.status.state = "stopped".into();
            g.cancel_flag.store(true, std::sync::atomic::Ordering::SeqCst);
            (g.child.take(), g.stdin.take(), g.active.take(), g.llama_port.take())
        };
        let (child, stdin, active, port) = (child, stdin, active, was_llama);
        let was_llama = port.is_some();
        // (the open chat's processed history is saved in the background after each reply, not here:
        // saving a big cache while quitting made Orbem linger for many seconds)
        let _ = port;
        self.inner.lock().unwrap().slot_conv = None;
        if let Some(a) = active {
            self.finish_with_error(a, format!("generation interrupted: {why}"));
        }
        if was_llama {
            // llama-server has no shutdown command: end it right away
            if let Some(mut child) = child {
                let _ = child.kill();
                let _ = child.wait();
            }
            return;
        }
        if let Some(mut stdin) = stdin {
            let _ = writeln!(stdin, "{}", json!({"op": "shutdown"}));
            let _ = stdin.flush();
        } // dropped here: stdin closes
        if let Some(mut child) = child {
            let t0 = Instant::now();
            while t0.elapsed() < Duration::from_secs(8) {
                if let Ok(Some(_)) = child.try_wait() {
                    return;
                }
                std::thread::sleep(Duration::from_millis(100));
            }
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names() {
        assert_eq!(
            display_model_name(&crate::platform::test_path(r"C:\p\.cache\huggingface\hub\models--ibm-granite--granite-4.2-8b\snapshots\a70421")),
            "ibm-granite/granite-4.2-8b"
        );
        assert_eq!(display_model_name(&crate::platform::test_path(r"D:\models\my-model")), "my-model");
        assert_eq!(adapter_name(&crate::platform::test_path(r"C:\p\experiments\runs\pilot-short-001\adapter")), "pilot-short-001");
        assert_eq!(adapter_name(&crate::platform::test_path(r"C:\x\my-lora")), "my-lora");
    }
}

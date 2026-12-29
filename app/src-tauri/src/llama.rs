//! llama.cpp backend: runs a GGUF model (e.g. Qwen3.8-27B Q4_K_M) with the official llama-server from
//! <project>/tools/llama.cpp/bin. llama.cpp fits as many layers on the GPU as fit (`--fit on`) and runs the
//! rest on the CPU, so models bigger than 12 GB still work (slower). The server listens on 127.0.0.1 only.
//! Streaming output is turned into the same events the Python engine sends (start/token/think/done/error),
//! so the rest of the app (saving, Stop, thinking display, stats) works unchanged.

use crate::engine::{Engine, ModelStatus};
use crate::settings::Settings;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::{Duration, Instant};

pub fn server_exe(project_root: &str) -> PathBuf {
    Path::new(project_root).join("tools").join("llama.cpp").join("bin").join(if cfg!(windows) { "llama-server.exe" } else { "llama-server" })
}

/// "Qwen3.8-27B-Q4_K_M.gguf" -> ("Qwen3.8-27B", "Q4_K_M")
pub fn split_name(gguf: &str) -> (String, String) {
    let stem = Path::new(gguf).file_stem().and_then(|s| s.to_str()).unwrap_or(gguf).to_string();
    let quants = ["IQ", "Q2", "Q3", "Q4", "Q5", "Q6", "Q8", "BF16", "F16", "F32", "NVFP4", "MXFP4"];
    if let Some((name, q)) = stem.rsplit_once('-') {
        if quants.iter().any(|p| q.to_uppercase().starts_with(p)) {
            return (name.to_string(), q.to_string());
        }
    }
    (stem, String::new())
}

/// From llama.cpp's log: "offloaded 38/65 layers to GPU" -> (38, 65)
pub fn parse_offload(log: &str) -> Option<(u32, u32)> {
    let i = log.rfind("offloaded ")?;
    let rest = &log[i + 10..];
    let (a, rest) = rest.split_once('/')?;
    let b: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
    Some((a.trim().parse().ok()?, b.parse().ok()?))
}

/// Rough token count of one message: text ~3 characters a token; an image ~800 tokens (llama.cpp's
/// vision encoders use 256-1,000).
pub fn estimate_tokens(m: &Value) -> u32 {
    let calls = m.get("tool_calls").map_or(0, |v| v.to_string().chars().count() as u32 / 3);
    calls + match &m["content"] {
        Value::String(s) => s.chars().count() as u32 / 3 + 8,
        Value::Array(parts) => parts.iter().map(|p| match p["type"].as_str() {
            Some("image_url") => 800,
            _ => p["text"].as_str().map(|s| s.chars().count() as u32 / 3).unwrap_or(0),
        }).sum::<u32>() + 8,
        _ => 8,
    }
}

/// Keep the system message and the latest turn; drop the oldest turns until the estimate fits.
pub fn fit_messages(messages: Vec<Value>, budget_tokens: u32) -> (Vec<Value>, usize) {
    let (system, mut rest): (Vec<Value>, Vec<Value>) = messages.into_iter().partition(|m| m["role"] == "system");
    let mut total: u32 = system.iter().chain(&rest).map(estimate_tokens).sum();
    let mut dropped = 0;
    while dropped + 1 < rest.len() && total > budget_tokens {
        total -= estimate_tokens(&rest[dropped]);
        dropped += 1;
        while dropped + 1 < rest.len() && (rest[dropped]["role"] == "assistant" || rest[dropped]["role"] == "tool") {
            total -= estimate_tokens(&rest[dropped]);
            dropped += 1;
        }
    }
    rest.drain(..dropped);
    (system.into_iter().chain(rest).collect(), dropped)
}

pub fn start(engine: &Arc<Engine>, s: &Settings) {
    let (name, quant) = split_name(&s.gguf_path);
    let exe = server_exe(&s.project_root);
    let epoch;
    {
        let mut g = engine.inner.lock().unwrap();
        g.epoch += 1;
        epoch = g.epoch;
        g.tail.clear();
        g.cancel_flag = Arc::new(std::sync::atomic::AtomicBool::new(false));
        g.status = ModelStatus {
            state: "starting".into(),
            backend: format!("llama.cpp server: {} (GPU + CPU split)", exe.display()),
            model: Some(name.clone()),
            model_path: Some(s.gguf_path.clone()),
            adapter: None,
            quantization: Some(format!("GGUF {quant} (llama.cpp)")),
            log_path: engine.log_path.display().to_string(),
            ..Default::default()
        };
    }
    engine.emit_status();
    if !exe.is_file() {
        return engine.set_error(format!("llama.cpp not found at {}. It should be in the project's tools folder.", exe.display()));
    }
    if !Path::new(&s.gguf_path).is_file() {
        return engine.set_error(format!("Model file not found: {}. Set the GGUF file in Settings → Model.", s.gguf_path));
    }
    let port = match std::net::TcpListener::bind("127.0.0.1:0").and_then(|l| l.local_addr()) {
        Ok(a) => a.port(),
        Err(e) => return engine.set_error(format!("no free local port: {e}")),
    };
    let slots = engine.log_path.parent().map(|d| d.join("kv-slots")).unwrap_or_default();
    let _ = std::fs::create_dir_all(&slots);
    {
        let mut g = engine.inner.lock().unwrap();
        g.slot_conv = None;
        // Never restore a 1M slot snapshot into a 64K window.
        let model = Path::new(&s.gguf_path).file_stem().and_then(|n| n.to_str()).unwrap_or("model");
        // Nor one saved with another precision.
        let kv = if s.hw_kv_type == "q8_0" { String::new() } else { format!("-{}", s.hw_kv_type) };
        g.slot_model = format!("{model}-ctx{}{kv}", s.gguf_ctx_now());
    }
    // GPU, CPU and RAM choices. Looking at the graphics cards takes a moment, so only when a setting needs it.
    let gpus = if crate::hardware::needs_gpus(s) { crate::hardware::gpus(&exe) } else { vec![] };
    let plan = match crate::hardware::plan(&crate::hardware::beside_assistant(s, &exe), &gpus, crate::hardware::model_mib(Path::new(&s.gguf_path)), crate::hardware::has_load_mode(&exe, s)) {
        Ok(p) => p,
        Err(e) => return engine.set_error(e),
    };
    if engine.inner.lock().unwrap().epoch != epoch {
        return; // started again or stopped meanwhile
    }
    let log_from = std::fs::metadata(&engine.log_path).map_or(0, |m| m.len());
    let mut cmd = Command::new(&exe);
    // context window: this model's setting; its memory is 8-bit unless chosen otherwise (half the memory of
    // 16-bit, no measurable change in answers), and past the trained length YaRN stretches the model
    let ctx = s.gguf_ctx_now();
    let (trained, ..) = crate::models::gguf_ctx_limits(Path::new(&s.gguf_path));
    cmd.args(["-m", &s.gguf_path, "--host", "127.0.0.1", "--port", &port.to_string(), "-c", &ctx.to_string(),
              "--jinja", "--no-webui"]);
    cmd.args(&plan.args);
    // Newer llama.cpp builds report layers and memory only at this level (see parse_offload, parse_use).
    cmd.args(["-lv", "4"]);
    // Slot 0 keeps the conversation and compaction, slot 1 serves helpers.
    cmd.args(["-np", "2", "--kv-unified"]);
    // processed history can be saved to disk and loaded back (see slot_switch)
    cmd.arg("--slot-save-path").arg(&slots);
    if ctx > trained {
        let scale = format!("{:.3}", ctx as f64 / trained as f64);
        cmd.args(["--rope-scaling", "yarn", "--rope-scale", &scale, "--yarn-orig-ctx", &trained.to_string()]);
    }
    // the model's image reader, when it's downloaded: lets it read photos
    // fast mode: the model's small helper drafts a few tokens ahead and the model checks them in one
    // pass (speculative decoding): identical answers, faster
    if s.fast_mode {
        if let Some((kind, draft)) = crate::models::find_draft(Path::new(&s.gguf_path)) {
            cmd.args(["--spec-type", kind, "-md", &draft.display().to_string()]);
        }
    }
    if let Some(mm) = crate::models::find_mmproj(Path::new(&s.gguf_path)) {
        cmd.args(["--mmproj", &mm.display().to_string()]);
    }
    cmd
        .current_dir(exe.parent().unwrap())
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => return engine.set_error(format!("could not start llama.cpp: {e}")),
    };
    let out = child.stdout.take().unwrap();
    let err = child.stderr.take().unwrap();
    {
        let mut g = engine.inner.lock().unwrap();
        g.child = Some(child);
        g.llama_port = Some(port);
    }
    let me = Arc::clone(engine);
    std::thread::spawn(move || {
        me.pump_stderr(epoch, out);
        me.on_exit(epoch); // server ended (crash or stop): report it unless it was stopped on purpose
    });
    let me = Arc::clone(engine);
    std::thread::spawn(move || me.pump_stderr(epoch, err));

    // wait for the model to load, then report where it runs
    let me = Arc::clone(engine);
    let s = s.clone();
    std::thread::spawn(move || {
        me.handle(epoch, json!({"ev": "loading"}));
        let t0 = Instant::now();
        let url = format!("http://127.0.0.1:{port}/health");
        while t0.elapsed() < Duration::from_secs(900) {
            if me.inner.lock().unwrap().epoch != epoch {
                return;
            }
            if let Ok(mut r) = ureq::get(&url).call() {
                if r.body_mut().read_to_string().is_ok_and(|b| b.contains("\"ok\"")) {
                    let tail: String = me.inner.lock().unwrap().tail.iter().cloned().collect::<Vec<_>>().join("\n");
                    // only what this start wrote (the log can also have been cleared since)
                    let log = std::fs::read(&me.log_path).unwrap_or_default();
                    let log = String::from_utf8_lossy(log.get(log_from as usize..).unwrap_or(&log)).into_owned();
                    let off = parse_offload(&log).or_else(|| parse_offload(&tail));
                    let used = crate::hardware::parse_use(&log);
                    if let Err(e) = used.check(&s, plan.cache_mib) {
                        if me.inner.lock().unwrap().epoch == epoch {
                            me.stop_process("over the memory limit");
                            me.set_error(e);
                        }
                        return;
                    }
                    let device = match off {
                        // without a GPU, llama.cpp still counts its layers as offloaded
                        _ if s.hw_mode == "cpu" || (used.ram > 0.0 && used.gpu() == 0.0) => "CPU (no GPU used)".to_string(),
                        Some((a, b)) if a >= b => "cuda:0 (all layers on the GPU)".to_string(),
                        Some((a, b)) => format!("GPU + CPU: {a} of {b} layers on the GPU, the rest on the CPU"),
                        None => "GPU + CPU (llama.cpp fit)".to_string(),
                    };
                    let gb = |mib: f64| (used.ram > 0.0 || used.gpu() > 0.0).then_some((mib / 102.4).round() / 10.0);
                    me.handle(epoch, json!({"ev": "loaded", "device": device, "quantization": format!("GGUF (llama.cpp)"),
                                            "vram_allocated_gb": gb(used.gpu()), "ram_gb": gb(used.ram), "layers": off.map(|(_, b)| b),
                                            "load_seconds": (t0.elapsed().as_secs_f64() * 10.0).round() / 10.0}));
                    return;
                }
            }
            std::thread::sleep(Duration::from_millis(1000));
        }
        me.set_error("llama.cpp did not finish loading the model within 15 minutes".into());
    });
}

/// Exact token count from llama-server's tokenizer.
pub fn count_tokens(port: u16, text: &str) -> Option<u32> {
    let agent: ureq::Agent = ureq::Agent::config_builder().timeout_global(Some(Duration::from_secs(30))).build().into();
    let mut r = agent.post(&format!("http://127.0.0.1:{port}/tokenize")).header("Content-Type", "application/json")
        .send(json!({"content": text}).to_string()).ok()?;
    let v: Value = serde_json::from_str(&r.body_mut().read_to_string().ok()?).ok()?;
    v["tokens"].as_array().map(|t| t.len() as u32)
}

// ---- prompt caches on disk: a long chat is not re-read after a restart or after switching chats ----
fn slot_file(model: &str, conv: &str) -> String {
    let clean = |t: &str| t.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '.' || *c == '_').collect::<String>();
    format!("{}--{}.bin", clean(model), clean(conv))
}
fn slot_call(port: u16, action: &str, file: &str, secs: u64) -> Result<Value, String> {
    let agent: ureq::Agent = ureq::Agent::config_builder().timeout_global(Some(Duration::from_secs(secs))).http_status_as_error(false).build().into();
    let mut r = agent.post(&format!("http://127.0.0.1:{port}/slots/0?action={action}"))
        .header("Content-Type", "application/json")
        .send(json!({"filename": file}).to_string()).map_err(|e| e.to_string())?;
    let ok = r.status().is_success();
    let v: Value = serde_json::from_str(&r.body_mut().read_to_string().unwrap_or_default()).unwrap_or(Value::Null);
    if ok { Ok(v) } else { Err(v["error"]["message"].as_str().unwrap_or("slot request failed").to_string()) }
}
/// Save slot 0 (the open chat's processed history) to disk. Keeps the 3 most recent saved chats.
pub fn slot_save(engine: &Engine, port: u16, model: &str, conv: &str) {
    let file = slot_file(model, conv);
    match slot_call(port, "save", &file, 30) {
        Ok(v) => engine.log_line(&format!("[orbem] saved prompt cache for chat {conv}: {} tokens", v["n_saved"])),
        Err(e) => engine.log_line(&format!("[orbem] could not save prompt cache: {e}")),
    }
    if let Some(dir) = engine.log_path.parent().map(|d| d.join("kv-slots")) {
        let mut files: Vec<_> = std::fs::read_dir(&dir).into_iter().flatten().flatten()
            .filter(|e| e.path().extension().is_some_and(|x| x == "bin"))
            .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path()))).collect();
        files.sort_by(|a, b| b.0.cmp(&a.0));
        for (_, p) in files.into_iter().skip(3) {
            let _ = std::fs::remove_file(p);
        }
    }
}
/// Before a reply in `conv`: if slot 0 holds another chat, save that one, then load this chat's saved
/// history if there is one. llama.cpp then only processes what is new since.
pub fn slot_switch(engine: &Engine, port: u16, conv: &str) {
    let (held, model) = { let g = engine.inner.lock().unwrap(); (g.slot_conv.clone(), g.slot_model.clone()) };
    if held.as_deref() == Some(conv) {
        return;
    }
    if let Some(h) = held {
        slot_save(engine, port, &model, &h);
    }
    let file = slot_file(&model, conv);
    let exists = engine.log_path.parent().is_some_and(|d| d.join("kv-slots").join(&file).is_file());
    if exists {
        match slot_call(port, "restore", &file, 60) {
            Ok(v) => engine.log_line(&format!("[orbem] restored prompt cache for chat {conv}: {} tokens", v["n_restored"])),
            Err(e) => engine.log_line(&format!("[orbem] could not restore prompt cache: {e}")),
        }
    }
    engine.inner.lock().unwrap().slot_conv = Some(conv.to_string());
}

/// Stream one reply from llama-server; Stop (cancel_flag) closes the connection, which stops generation.
/// One reply from llama-server, as an agent: steps of text and tool calls (see agent.rs) until the
/// model answers without tools. Stop (cancel_flag) ends it at the next step or tool.
pub fn generate(engine: &Arc<Engine>, port: u16, gen_id: String, conversation_id: &str, messages: Vec<Value>, s: &Settings) {
    let eff = crate::settings::effort_params(s);
    let (epoch, flag) = {
        let g = engine.inner.lock().unwrap();
        (g.epoch, Arc::clone(&g.cancel_flag))
    };
    // Reserve space for a model pass. The whole turn also has its own budget.
    let ctx_tokens = s.gguf_ctx_now();
    let reserve = (ctx_tokens / 4).min(s.gguf_reply_tokens).max(512);
    let (msgs, dropped) = fit_messages(messages, ctx_tokens.saturating_sub(reserve).max(512));
    let (dir, roots) = crate::agent_folder(engine, conversation_id);
    // Orbem Code chats are agents (files, commands, helpers); Orbem Chat chats are a plain assistant
    let tools_on = crate::conversation_mode(engine, conversation_id) == "code";
    let research = crate::last_user_research(engine, conversation_id);
    // companions (and other light chats) answer from their own slot, without tools or thinking: fast replies
    let companion = crate::conversation_is_companion(engine, conversation_id);
    let docs = crate::conversation_documents(engine, conversation_id);
    let conv_id = conversation_id.to_string();
    let s = s.clone();
    let engine = Arc::clone(engine);
    std::thread::spawn(move || {
        engine.handle(epoch, json!({"ev": "start", "id": gen_id, "prompt_tokens": 0, "dropped_messages": dropped}));
        if !companion {
            slot_switch(&engine, port, &conv_id);
        }
        crate::mcp::sync(&s.mcp_servers); // connectors: start the enabled ones (no-op when running)
        let book = (tools_on && !companion && !research && s.work_log).then(|| engine.log_path.parent()).flatten()
            .map(|d| crate::worklog::Book::new(d.join("worklog"), dir.clone(), &conv_id, &gen_id));
        let asked = msgs.iter().rev().find(|m| m["role"] == "user").map(|m| match &m["content"] {
            Value::Array(parts) => parts.iter().filter_map(|p| p["text"].as_str()).collect::<Vec<_>>().join(" "), // with photos
            c => c.as_str().unwrap_or("").to_string(),
        }).unwrap_or_default();
        let mut run = crate::agent::Run {
            engine: &engine,
            epoch,
            gen_id: &gen_id,
            port,
            s: &s,
            ctx: crate::agent::Ctx { dir, roots, mode: s.permission_mode.clone(), ultracode: s.ultracode && tools_on, persist: s.persist,
                checkpoint: engine.log_path.parent().map(|d| d.join("checkpoints").join(&gen_id)), research, memory: s.memory, docs, pc: crate::pc_control(&s), web: s.web_search, book, brain: crate::brain::folder(&s) },
            cancel: Arc::clone(&flag),
            thinking: !companion && (eff.thinking || (s.ultracode && tools_on) || research),
            slot: if companion { 1 } else { 0 },
            ctx_tokens,
            n_out: 0,
            calls: Default::default(),
            work: Default::default(),
            code: tools_on && !companion,
            last_output: 0,
            n_prompt: 0,
            first: None,
            t0: Instant::now(),
            length_hit: false,
            closing: false,
            pc: None,
            shots: vec![],
            plan: Default::default(),
            plan_at: 0,
            unchecked: false,
            note: String::new(),
            put_off: false,
            loops: 0,
            restarts: 0,
            shake: false,
            no_think: false,
            fails: 0,
            smooth: 0,
            asked,
            answer: String::new(),
        };
        let kind = if companion { crate::agent::Tools::None } else if research { crate::agent::Tools::Research } else if tools_on { crate::agent::Tools::Code } else if s.web_search || s.pc_control || s.brain { crate::agent::Tools::Chat } else { crate::agent::Tools::None };
        let result = crate::agent::run_reply(&mut run, msgs, kind);
        crate::agent::forget_notes(&gen_id);
        if let Some(Err(e)) = run.ctx.book.as_ref().map(|b| b.finish(&run.asked, &run.answer)) {
            engine.log_line(&format!("[orbem] {e}"));
        }
        // the day's note gets a line about finished work: what was done, not what was asked
        if let (Some(d), true) = (&run.ctx.brain, run.ctx.book.as_ref().is_some_and(|b| b.changed_files() > 0)) {
            let did: String = run.answer.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(180).collect();
            let folder = run.ctx.dir.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            if let Err(e) = crate::brain::add(d, "today", "", &format!("Orbem Code in {folder}: {did}")) {
                engine.log_line(&format!("[orbem] second brain: {e}"));
            }
        }
        run.pc = None; // done using the PC: stop watching Esc, take the bar away
        let secs = run.t0.elapsed().as_secs_f64();
        let cancelled = flag.load(Ordering::SeqCst);
        let error = result.err().filter(|_| !cancelled);
        let reason = if cancelled { "cancelled" } else if run.length_hit { "length" }
            else if error.is_some() { "error" } else if run.calls.looped() || run.loops >= crate::repeat::MOST { "loop" }
            else if run.closing { "budget" } else { "eos" };
        if !companion && run.n_prompt > 4_000 {
            let (eng, conv) = (Arc::clone(&engine), conv_id.clone());
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_secs(20));
                let (idle, held, model, p) = {
                    let g = eng.inner.lock().unwrap();
                    (g.active.is_none(), g.slot_conv.clone(), g.slot_model.clone(), g.llama_port)
                };
                if idle && held.as_deref() == Some(conv.as_str()) {
                    if let Some(p) = p {
                        slot_save(&eng, p, &model, &conv);
                    }
                }
            });
        }
        engine.handle(epoch, json!({
            "ev": "done", "id": gen_id, "reason": reason, "tokens": run.n_out,
            "seconds": (secs * 100.0).round() / 100.0, "ttft_s": run.first.map(|f| (f * 1000.0).round() / 1000.0),
            "last_output": run.last_output, "error": error, "continuations": run.work.continuations,
            "compactions": run.work.compactions, "max_new_tokens": run.work.limits(&s).0,
            "tok_s": ((run.n_out as f64 / secs.max(1e-6)) * 10.0).round() / 10.0, "prompt_tokens": run.n_prompt,
        }));
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_and_offload() {
        assert_eq!(split_name(&crate::platform::test_path(r"C:\x\Qwen3.8-27B-Q4_K_M.gguf")), ("Qwen3.8-27B".into(), "Q4_K_M".into()));
        assert_eq!(split_name("granite-4.2-8b-Q6_K.gguf"), ("granite-4.2-8b".into(), "Q6_K".into()));
        assert_eq!(split_name("model.gguf"), ("model".into(), "".into()));
        assert_eq!(parse_offload("load_tensors: offloaded 38/65 layers to GPU\n"), Some((38, 65)));
        assert_eq!(parse_offload("nothing"), None);
    }

    #[test]
    fn fitting_keeps_system_and_last() {
        let m = |r: &str, n: usize| json!({"role": r, "content": "x".repeat(n)});
        let msgs = vec![m("system", 30), m("user", 3000), m("assistant", 3000), m("user", 300)];
        let (out, dropped) = fit_messages(msgs, 400);
        assert_eq!(dropped, 2);
        assert_eq!(out.len(), 2);
        assert_eq!(out[0]["role"], "system");
        assert_eq!(out[1]["content"].as_str().unwrap().len(), 300);
    }
}

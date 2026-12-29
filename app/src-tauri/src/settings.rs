//! User settings, stored as settings.json in the app's data folder.

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// Limits one GGUF model has for itself; what is missing comes from the shared settings.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct ModelLimits {
    pub gguf_code_tokens: Option<u32>,
    pub gguf_code_tool_limit: Option<u32>,
    pub gguf_code_continuations: Option<u32>,
    pub gguf_reply_tokens: Option<u32>,
    pub gguf_tool_limit: Option<u32>,
    pub temperature: Option<f32>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Settings {
    /// The aicoder project folder (holds .venv and the aicoder package that runs the model).
    pub project_root: String,
    /// Python interpreter of the project's virtual environment.
    pub python_path: String,
    /// Folder with the model's config.json, tokenizer and safetensors weights (never modified).
    pub model_path: String,
    /// LoRA adapter folder (adapter_config.json + adapter_model.safetensors).
    pub adapter_path: String,
    pub use_adapter: bool,
    /// Prompt + output token budget. Older turns are dropped to fit.
    pub context_tokens: u32,
    /// 0 = greedy (deterministic). > 0 = sampling with top-p 0.95.
    pub temperature: f32,
    pub max_new_tokens: u32,
    /// Share of the GPU's memory PyTorch may use (avoids Windows' silent spill into system RAM).
    pub max_vram_fraction: f32,
    /// granite (Python/Transformers engine, trainable, your adapter) | gguf (llama.cpp engine, e.g. Qwen3.8-27B)
    pub model_choice: String,
    /// GGUF file run by llama.cpp when model_choice = gguf
    pub gguf_path: String,
    /// context window for the GGUF model (llama.cpp fits the rest of the GPU with model layers)
    pub gguf_ctx: u32,
    /// context window per GGUF model (file name -> tokens); a model not listed uses its default
    /// (models::gguf_ctx_limits). Replaces gguf_ctx, which is kept only so old settings files load.
    pub gguf_ctx_by_model: std::collections::BTreeMap<String, u32>,
    /// Shared by all model passes (including helpers) for one user turn.
    pub gguf_reply_tokens: u32,
    pub gguf_tool_limit: u32,
    pub gguf_code_tokens: u32,
    pub gguf_code_tool_limit: u32,
    pub gguf_code_continuations: u32,
    pub gguf_stall_seconds: u32,
    /// Free VRAM target for llama.cpp's automatic CPU/GPU split.
    pub gguf_gpu_margin_mib: u32,
    /// Where GGUF models run: auto (GPU first, the rest on the CPU), gpu, cpu, or custom (layers per model).
    pub hw_mode: String,
    pub gguf_layers_by_model: std::collections::BTreeMap<String, u32>,
    /// llama.cpp device names, e.g. CUDA0. Empty: every card.
    pub hw_gpus: Vec<String>,
    /// The most memory to use on each card, and in RAM. 0: no limit.
    pub hw_gpu_limit_mib: u32,
    pub hw_ram_limit_mib: u32,
    /// RAM for keeping processed chats ready (llama.cpp's prompt cache).
    pub hw_cache_ram_mib: u32,
    /// auto (read from disk as needed), lock (never swapped out) or full (loaded completely).
    pub hw_ram_mode: String,
    /// 0: llama.cpp decides.
    pub hw_threads: u32,
    pub hw_priority: String,
    /// The context window's memory: on the gpu or in ram, and its precision (f16, q8_0, q4_0).
    pub hw_kv_place: String,
    pub hw_kv_type: String,
    /// By model file name.
    pub limits_by_model: std::collections::BTreeMap<String, ModelLimits>,
    /// Remember what Orbem Code finished in each folder (see worklog.rs).
    pub work_log: bool,
    /// Look for a new Orbem version when the app starts.
    pub check_updates: bool,
    /// What the agent may do on its own (llama.cpp models): manual | accept_edits | plan | auto | bypass
    pub permission_mode: String,
    /// persistence mode: the agent decides by itself instead of asking, and works until the task is done
    pub persist: bool,
    /// deepest thinking + helper agents (spawn_subagent)
    pub ultracode: bool,
    /// speculative decoding with the model's small helper (DFlash/MTP): same answers, faster
    pub fast_mode: bool,
    /// diffusion model folder (Dream 7B / DiffuCoder 7B) run by the Python engine when model_choice = diffusion
    pub diffusion_path: String,
    /// Legacy on/off thinking switch (now derived from `effort`; kept so old settings files load).
    pub thinking: bool,
    /// low | medium | high | max. Controls Granite's thinking mode and the output budget.
    pub effort: String,

    // ---- plugins (Claude Code format) ----
    /// plugin folders that are switched on
    pub enabled_plugins: Vec<String>,
    /// extra folders to look for plugins in (each a plugin, or a folder of plugins)
    pub plugin_dirs: Vec<String>,

    // ---- profile & personalization (sent to the model only when set) ----
    pub full_name: String,
    /// "What should Orbem call you?": used in the greeting and told to the model.
    pub call_me: String,
    /// Free-form custom instructions, sent as the system prompt.
    pub custom_instructions: String,
    /// default | concise | detailed
    pub response_style: String,

    // ---- appearance ----
    /// dark | light | system
    pub theme: String,
    /// acrylic (see-through, blurred desktop) | mica (wallpaper tint) | solid
    pub backdrop: String,
    /// how much tint the glass panels get: 0.15 (clear) … 0.9 (nearly solid)
    pub glass_tint: f32,
    pub font_size: f32,
    pub send_with_enter: bool,

    // ---- general / notifications / voice ----
    /// home | last: what the app shows when it starts
    pub open_at_start: String,
    /// where you were when Orbem closed: "chat" or "code", and the chat that was open ("" = a new chat)
    pub last_page: String,
    pub last_conversation: String,
    /// flash the taskbar + play a chime when a reply finishes while the window isn't focused
    pub notify_on_done: bool,
    pub notify_sound: bool,
    /// Windows voice used by Read aloud ("" = system default) and its speed (0.5–2)
    pub voice_name: String,
    pub voice_rate: f32,

    // ---- browser / terminal ----
    /// duckduckgo | google | bing
    pub search_engine: String,
    pub browser_home: String,
    /// powershell | cmd
    pub terminal_shell: String,
    /// folder the terminal starts in ("" = the projects folder)
    pub terminal_start: String,

    // ---- building ----
    /// Where the AI's projects go: one folder per website/app it builds (Documentsicoder Projects).
    pub workspace_dir: String,
    /// Website answers are written to a project folder and shown live in the side panel.
    pub live_preview: bool,
    /// Summarize long chats before the next message (/autocompact).
    pub auto_compact: bool,
    pub compact_percent: u32,
    /// The model may search the web (DuckDuckGo) and read pages, with cited sources.
    pub web_search: bool,
    /// Remember facts about you across chats (Settings → Memory).
    pub memory: bool,
    /// MCP connectors (local servers Orbem starts; their tools reach the model).
    pub mcp_servers: Vec<crate::mcp::McpServer>,
    /// Extra folders with GGUF models (besides the project's .cache\\gguf and %USERPROFILE%\\AI-Models).
    pub model_dirs: Vec<String>,
    /// "Always allow" rules by folder, and the check command run after the agent changes files there (/check).
    /// Changed only through their own commands, never by the settings page.
    pub allow_rules: std::collections::BTreeMap<String, Vec<String>>,
    pub check_commands: std::collections::BTreeMap<String, String>,
    /// PC control: the model may open apps, click and type on this PC (off until you switch it on).
    pub pc_control: bool,
    /// The second brain (brain.rs): shared Markdown notes; empty folder: "Orbem Brain" in Documents.
    pub brain: bool,
    pub brain_dir: String,
    /// back them up to their private GitHub repository
    pub brain_backup: bool,
    /// The PC assistant (assistant.rs): a small model of its own, in a bar that a shortcut opens.
    pub assistant: bool,
    pub assistant_keys: String,
    /// a .gguf file; empty: the one in .cache/gguf/assistant
    pub assistant_model: String,
    pub assistant_on_cpu: bool,
    /// folders whose files it may read; anywhere else it only sees names
    pub assistant_folders: Vec<String>,
    /// its name, and whether "Hey <name>" calls it (the microphone is then always on; nothing leaves the PC)
    pub assistant_name: String,
    pub assistant_wake: bool,
    /// normal | machine (a deep, metallic voice, and the character that goes with it)
    pub assistant_voice: String,
    /// the microphone for talking to Orbem (the browser engine's id and its name); empty: the one Windows prefers
    pub microphone: String,
    pub microphone_name: String,
    /// read its answers aloud
    pub assistant_speak: bool,
    /// where the user is, for the weather and "near me"
    pub assistant_place: String,
    /// its email accounts; their passwords are in Windows' own password store (mail.rs)
    pub mail_accounts: Vec<crate::mail::Account>,
    /// load the chat model with the first message instead of at the start
    pub lazy_model: bool,
    /// closing the window leaves Orbem running near the clock (background.rs)
    pub keep_running: bool,
    pub autostart: bool,
    /// give the graphics card back while a game fills the screen
    pub game_mode: bool,
    /// the offer to do all that was answered
    pub background_asked: bool,
}

impl Default for Settings {
    fn default() -> Self {
        let root = default_project_root();
        let model = find_snapshot(&root.join(".cache").join("huggingface").join("hub").join("models--ibm-granite--granite-4.2-8b"));
        Self {
            python_path: (if cfg!(windows) { root.join(".venv").join("Scripts").join("python.exe") } else { root.join(".venv").join("bin").join("python") }).display().to_string(),
            model_path: model.map(|p| p.display().to_string()).unwrap_or_default(),
            adapter_path: root.join("experiments").join("runs").join("rft-v1").join("adapter").display().to_string(),
            use_adapter: true,
            context_tokens: 8192,
            temperature: 0.0,
            max_new_tokens: 1024,
            max_vram_fraction: 0.92,
            project_root: root.display().to_string(),
            thinking: false,
            model_choice: "granite".into(),
            gguf_path: root.join(".cache").join("gguf").join("Qwen3.8-27B-Q4_K_M.gguf").display().to_string(),
            gguf_ctx: 8192,
            gguf_ctx_by_model: Default::default(),
            gguf_reply_tokens: 4096,
            gguf_tool_limit: 16,
            gguf_code_tokens: 8192,
            gguf_code_tool_limit: 32,
            gguf_code_continuations: 2,
            gguf_stall_seconds: 90,
            gguf_gpu_margin_mib: 1536,
            hw_mode: "auto".into(),
            gguf_layers_by_model: Default::default(),
            hw_gpus: vec![],
            hw_gpu_limit_mib: 0,
            hw_ram_limit_mib: 0,
            hw_cache_ram_mib: 2048,
            hw_ram_mode: "auto".into(),
            hw_threads: 0,
            hw_priority: "normal".into(),
            hw_kv_place: "gpu".into(),
            hw_kv_type: "q8_0".into(),
            limits_by_model: Default::default(),
            work_log: true,
            check_updates: true,
            permission_mode: "manual".into(),
            persist: false,
            ultracode: false,
            fast_mode: false,
            diffusion_path: String::new(),
            workspace_dir: default_workspace().display().to_string(),
            live_preview: true,
            auto_compact: true,
            compact_percent: 60,
            web_search: true,
            memory: true,
            mcp_servers: vec![],
            model_dirs: vec![],
            allow_rules: Default::default(),
            check_commands: Default::default(),
            pc_control: false,
            brain: false,
            brain_dir: String::new(),
            brain_backup: false,
            assistant: false,
            assistant_keys: crate::assistant::KEYS[0].into(),
            assistant_model: String::new(),
            assistant_on_cpu: false,
            assistant_folders: vec![],
            assistant_name: "Orbem".into(),
            assistant_wake: false,
            assistant_voice: "normal".into(),
            microphone: String::new(),
            microphone_name: String::new(),
            assistant_speak: false,
            assistant_place: String::new(),
            mail_accounts: vec![],
            lazy_model: false,
            keep_running: false,
            autostart: false,
            game_mode: false,
            background_asked: false,
            effort: "medium".into(),
            enabled_plugins: vec![],
            plugin_dirs: vec![],
            full_name: String::new(),
            call_me: String::new(),
            custom_instructions: String::new(),
            response_style: "default".into(),
            theme: "dark".into(),
            backdrop: "acrylic".into(),
            glass_tint: 0.45,
            font_size: 14.5,
            send_with_enter: true,
            open_at_start: "last".into(),
            last_page: "chat".into(),
            last_conversation: String::new(),
            notify_on_done: true,
            notify_sound: false,
            voice_name: String::new(),
            voice_rate: 1.0,
            search_engine: "duckduckgo".into(),
            browser_home: "https://doc.rust-lang.org/std/".into(),
            terminal_shell: "powershell".into(),
            terminal_start: String::new(),
        }
    }
}

/// What an effort level means for one generation: Granite's thinking mode and the output budget.
/// Medium is the model exactly as trained and evaluated (no thinking, your max-output setting).
#[derive(Debug, PartialEq)]
pub struct EffortParams {
    pub thinking: bool,
    pub max_new_tokens: u32,
}

pub fn effort_params(s: &Settings) -> EffortParams {
    let room = s.context_tokens.saturating_sub(256).max(1); // always leave room for the prompt
    let (thinking, max) = match s.effort.as_str() {
        "low" => (false, s.max_new_tokens.min(512)),
        "high" => (true, s.max_new_tokens.max(2048)),
        "extra" => (true, s.max_new_tokens.max(3072)),
        "max" => (true, s.max_new_tokens.max(4096)),
        _ => (false, s.max_new_tokens),
    };
    EffortParams { thinking, max_new_tokens: max.min(room) }
}

/// The system prompt built from personalization, effort and project instructions. `None` when nothing
/// is set, so by default the model sees exactly the same prompt as in training and evaluation.
pub fn system_prompt(s: &Settings, project_instructions: Option<&str>) -> Option<String> {
    let mut parts: Vec<String> = vec![];
    match s.effort.as_str() {
        "low" => parts.push("Answer briefly and directly.".into()),
        "max" => parts.push("Take your time: think through edge cases and verify your code before answering.".into()),
        _ => {}
    }
    if !s.call_me.trim().is_empty() {
        parts.push(format!("The user's name is {}.", s.call_me.trim()));
    }
    match s.response_style.as_str() {
        "concise" => parts.push("Keep answers short and to the point. Prefer code over prose.".into()),
        "detailed" => parts.push("Give thorough answers: explain your reasoning, edge cases and alternatives.".into()),
        _ => {}
    }
    if !s.custom_instructions.trim().is_empty() {
        parts.push(s.custom_instructions.trim().to_string());
    }
    if let Some(p) = project_instructions.map(str::trim).filter(|p| !p.is_empty()) {
        parts.push(format!("Project instructions:\n{p}"));
    }
    (!parts.is_empty()).then(|| parts.join("\n\n"))
}

/// Documentsicoder Projects (the AI's own folder for the projects it builds).
pub fn default_workspace() -> PathBuf {
    let home = crate::platform::home().map(PathBuf::from).unwrap_or_else(|| PathBuf::from("C:\\"));
    home.join("Documents").join("Orbem Projects")
}

/// What the model is told when live preview is on, so the app can save each file it writes.
pub const BUILD_INSTRUCTIONS: &str = "When the user asks you to build a website, web page or web app, write complete files. Put each file in its own code block and write the file name after the language on the opening fence line, for example ```html index.html, then ```css style.css, then ```js script.js. Write index.html first and link the other files with relative paths. Never leave parts out with comments like \"rest of the code here\": the files are saved and shown to the user live as you write them.";

/// A downloaded build must not inherit the publisher's project folder.
fn project_root_for(exe: &Path) -> PathBuf {
    let dir = exe.parent().unwrap_or(Path::new("."));
    for ancestor in dir.ancestors() {
        if ancestor.ends_with("app/src-tauri/target") {
            if let Some(root) = ancestor.ancestors().nth(3) {
                return root.to_path_buf();
            }
        }
    }
    dir.to_path_buf()
}

fn default_project_root() -> PathBuf {
    std::env::current_exe().map(|exe| project_root_for(&exe)).unwrap_or_else(|_| PathBuf::from("."))
}

/// <hf-cache>/models--org--name/snapshots/<revision>/ : the newest snapshot folder that has a config.json.
fn find_snapshot(model_cache_dir: &Path) -> Option<PathBuf> {
    let mut snaps: Vec<_> = std::fs::read_dir(model_cache_dir.join("snapshots"))
        .ok()?
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| p.join("config.json").exists())
        .collect();
    snaps.sort_by_key(|p| std::fs::metadata(p).and_then(|m| m.modified()).ok());
    snaps.pop()
}

impl Settings {
    pub fn load(path: &Path) -> Self {
        let raw = std::fs::read_to_string(path).ok();
        let mut s: Settings = raw.as_deref().and_then(|r| serde_json::from_str(r).ok()).unwrap_or_default();
        // Split the old shared limits once. Keep explicitly tuned values.
        if let Some(raw) = raw.as_deref() {
            if !raw.contains("\"gguf_code_tokens\"") && s.gguf_reply_tokens != 4096 {
                s.gguf_code_tokens = s.gguf_reply_tokens;
            }
            if !raw.contains("\"gguf_code_tool_limit\"") && s.gguf_tool_limit != 16 {
                s.gguf_code_tool_limit = s.gguf_tool_limit;
            }
        }
        // Migrate only the active 1M profile once. The next save records the new
        // settings, so manually selecting 1M again survives future restarts.
        if s.model_choice == "gguf" && raw.as_deref().is_some_and(|r| !r.contains("\"gguf_reply_tokens\"")) {
            if let Some(name) = Path::new(&s.gguf_path).file_name().and_then(|n| n.to_str()) {
                if s.gguf_ctx_by_model.get(name) == Some(&1_048_576) {
                    s.gguf_ctx_by_model.insert(name.to_string(), 65_536);
                }
            }
        }
        // settings from before effort levels: the old thinking switch becomes "high"
        if s.thinking && raw.as_deref().is_some_and(|r| !r.contains("\"effort\"")) {
            s.effort = "high".into();
        }
        s.thinking = effort_params(&s).thinking;
        s
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, serde_json::to_string_pretty(self).unwrap()).map_err(|e| e.to_string())?;
        std::fs::rename(&tmp, path).map_err(|e| e.to_string())
    }

    /// These settings with the selected GGUF model's own limits filled in.
    pub fn for_model(&self) -> Settings {
        let mut s = self.clone();
        let name = Path::new(&self.gguf_path).file_name().and_then(|n| n.to_str()).unwrap_or("");
        if let Some(l) = self.limits_by_model.get(name).filter(|_| self.model_choice == "gguf") {
            s.apply(l);
        }
        s
    }

    fn apply(&mut self, l: &ModelLimits) {
        fn put<T: Copy>(to: &mut T, from: Option<T>) {
            if let Some(v) = from {
                *to = v;
            }
        }
        put(&mut self.gguf_code_tokens, l.gguf_code_tokens);
        put(&mut self.gguf_code_tool_limit, l.gguf_code_tool_limit);
        put(&mut self.gguf_code_continuations, l.gguf_code_continuations);
        put(&mut self.gguf_reply_tokens, l.gguf_reply_tokens);
        put(&mut self.gguf_tool_limit, l.gguf_tool_limit);
        put(&mut self.temperature, l.temperature);
    }

    pub fn validate(&self) -> Result<(), String> {
        for (name, l) in &self.limits_by_model {
            let mut s = Settings { limits_by_model: Default::default(), ..self.clone() };
            s.apply(l);
            s.validate().map_err(|e| format!("{name}: {e}"))?;
        }
        if !(512..=131072).contains(&self.context_tokens) {
            return Err("context size must be between 512 and 131072 tokens".into());
        }
        if !(1..=16384).contains(&self.max_new_tokens) {
            return Err("max output tokens must be between 1 and 16384".into());
        }
        if self.max_new_tokens + 256 > self.context_tokens {
            return Err("max output tokens must leave at least 256 tokens of context for the prompt".into());
        }
        if !(0.0..=2.0).contains(&self.temperature) {
            return Err("temperature must be between 0 and 2".into());
        }
        if !(0.3..=0.98).contains(&self.max_vram_fraction) {
            return Err("GPU memory share must be between 0.3 and 0.98".into());
        }
        if !["low", "medium", "high", "extra", "max"].contains(&self.effort.as_str()) {
            return Err("effort must be low, medium, high, extra or max".into());
        }
        if !crate::agent::MODES.contains(&self.permission_mode.as_str()) {
            return Err("permission mode must be manual, accept_edits, plan, auto or bypass".into());
        }
        if !crate::assistant::KEYS.contains(&self.assistant_keys.as_str()) {
            return Err(format!("the assistant's shortcut must be one of: {}", crate::assistant::KEYS.join(", ")));
        }
        let name = self.assistant_name.trim();
        if !(3..=20).contains(&name.chars().count()) || !name.chars().all(|c| c.is_alphanumeric() || c == ' ') {
            return Err("the assistant's name must be 3 to 20 letters".into());
        }
        if !["normal", "machine"].contains(&self.assistant_voice.as_str()) {
            return Err("the assistant's voice must be normal or machine".into());
        }
        if self.assistant_place.chars().count() > 80 || self.assistant_place.chars().any(char::is_control) {
            return Err("the place must be a short name, like a town".into());
        }
        if !["default", "concise", "detailed"].contains(&self.response_style.as_str()) {
            return Err("response style must be default, concise or detailed".into());
        }
        if !["dark", "light", "system"].contains(&self.theme.as_str()) {
            return Err("theme must be dark, light or system".into());
        }
        if !(11.0..=22.0).contains(&self.font_size) {
            return Err("font size must be between 11 and 22".into());
        }
        if self.workspace_dir.trim().is_empty() {
            return Err("choose a projects folder".into());
        }
        if !["granite", "gguf", "diffusion"].contains(&self.model_choice.as_str()) {
            return Err("model must be granite, gguf or diffusion".into());
        }
        if self.gguf_ctx_by_model.values().any(|c| !(2048..=1_048_576).contains(c)) {
            return Err("a model's context size must be between 2,048 and 1,048,576 tokens".into());
        }
        if [self.gguf_reply_tokens, self.gguf_code_tokens].iter().any(|n| !(256..=131_072).contains(n)) {
            return Err("GGUF reply budget must be between 256 and 131,072 tokens".into());
        }
        if [self.gguf_tool_limit, self.gguf_code_tool_limit].iter().any(|n| !(1..=256).contains(n)) {
            return Err("choose between 1 and 256 tool calls per reply".into());
        }
        if self.gguf_code_continuations > 4 {
            return Err("choose between 0 and 4 automatic Code continuations".into());
        }
        if !(15..=900).contains(&self.gguf_stall_seconds) {
            return Err("stall timeout must be between 15 and 900 seconds".into());
        }
        if !(512..=8192).contains(&self.gguf_gpu_margin_mib) {
            return Err("GPU headroom must be between 512 and 8,192 MiB".into());
        }
        for (value, allowed, what) in [(&self.hw_mode, &["auto", "gpu", "cpu", "custom"][..], "where the model runs"), (&self.hw_ram_mode, &["auto", "lock", "full"], "how RAM is used"),
            (&self.hw_priority, &["low", "normal", "high"], "the CPU priority"), (&self.hw_kv_place, &["gpu", "ram"], "where the context is kept"),
            (&self.hw_kv_type, &["f16", "q8_0", "q4_0"], "the context precision")] {
            if !allowed.contains(&value.as_str()) {
                return Err(format!("{what} must be one of: {}", allowed.join(", ")));
            }
        }
        if self.hw_gpu_limit_mib != 0 && self.hw_gpu_limit_mib < 1024 {
            return Err("the GPU memory limit must be at least 1 GB, or 0 for no limit".into());
        }
        if self.hw_ram_limit_mib != 0 && self.hw_ram_limit_mib < 2048 {
            return Err("the RAM limit must be at least 2 GB, or 0 for no limit".into());
        }
        if self.hw_cache_ram_mib > 131_072 || self.hw_threads > 512 || self.gguf_layers_by_model.values().any(|&n| n > 999) {
            return Err("choose at most 128 GB of chat cache, 512 CPU threads and 999 GPU layers".into());
        }
        if self.hw_gpus.iter().any(|g| g.is_empty() || !g.chars().all(|c| c.is_ascii_alphanumeric())) {
            return Err("unknown graphics card".into());
        }
        if !(25..=95).contains(&self.compact_percent) {
            return Err("auto-compact threshold must be between 25% and 95%".into());
        }
        if !["acrylic", "mica", "solid"].contains(&self.backdrop.as_str()) {
            return Err("window background must be acrylic, mica or solid".into());
        }
        if !(0.15..=0.9).contains(&self.glass_tint) {
            return Err("glass tint must be between 0.15 and 0.9".into());
        }
        if !["home", "last"].contains(&self.open_at_start.as_str()) {
            return Err("start screen must be home or last".into());
        }
        if !["duckduckgo", "google", "bing"].contains(&self.search_engine.as_str()) {
            return Err("search engine must be DuckDuckGo, Google or Bing".into());
        }
        if !["powershell", "cmd"].contains(&self.terminal_shell.as_str()) {
            return Err("terminal shell must be PowerShell or Command Prompt".into());
        }
        if !self.terminal_start.trim().is_empty() && !Path::new(self.terminal_start.trim()).is_dir() {
            return Err(format!("terminal start folder not found: {}", self.terminal_start));
        }
        if !(0.5..=2.0).contains(&self.voice_rate) {
            return Err("voice speed must be between 0.5 and 2".into());
        }
        if self.custom_instructions.chars().count() > 4000 {
            return Err("custom instructions are limited to 4000 characters".into());
        }
        Ok(())
    }

    /// Settings that require reloading the model when they change.
    /// Everything that requires reloading the model when it changes.
    /// The selected GGUF model's context window: your choice for it, else its default.
    pub fn gguf_ctx_now(&self) -> u32 {
        let p = Path::new(&self.gguf_path);
        let (_, default, max) = crate::models::gguf_ctx_limits(p);
        let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
        self.gguf_ctx_by_model.get(name).copied().filter(|&c| c >= 2048).map(|c| c.min(max)).unwrap_or(default)
    }

    /// Layers on the GPU for the selected GGUF model, used when `hw_mode` is custom.
    pub fn gguf_layers_now(&self) -> u32 {
        Path::new(&self.gguf_path).file_name().and_then(|n| n.to_str()).and_then(|n| self.gguf_layers_by_model.get(n)).copied().unwrap_or(0)
    }

    pub fn model_key(&self) -> String {
        if self.model_choice == "gguf" {
            let layers = if self.hw_mode == "custom" { self.gguf_layers_now() } else { 0 };
            format!("gguf|{}|{}|{}|fast={}|margin={}|{}|{layers}|{:?}|{}|{}|{}|{}|{}|{}|{}|{}", self.project_root, self.gguf_path, self.gguf_ctx_now(), self.fast_mode, self.gguf_gpu_margin_mib,
                self.hw_mode, self.hw_gpus, self.hw_gpu_limit_mib, self.hw_ram_limit_mib, self.hw_cache_ram_mib, self.hw_ram_mode, self.hw_threads, self.hw_priority, self.hw_kv_place, self.hw_kv_type)
        } else if self.model_choice == "diffusion" {
            format!("diffusion|{}|{}|{}|{:.2}", self.project_root, self.python_path, self.diffusion_path, self.max_vram_fraction)
        } else {
            format!(
                "granite|{}|{}|{}|{:?}|{:.2}",
                self.project_root,
                self.python_path,
                self.model_path,
                self.use_adapter.then(|| self.adapter_path.clone()),
                self.max_vram_fraction
            )
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn release_uses_the_installed_project_or_portable_folder() {
        for (exe, root) in [
            ("checkout/app/src-tauri/target/release/orbem.exe", "checkout"),
            ("checkout/app/src-tauri/target/debug/deps/orbem.exe", "checkout"),
            ("portable/orbem.exe", "portable"),
        ] {
            assert_eq!(project_root_for(Path::new(exe)), Path::new(root));
        }
    }

    #[test]
    fn defaults_are_valid_and_roundtrip() {
        let s = Settings::default();
        s.validate().unwrap();
        assert!(s.python_path.ends_with(if cfg!(windows) { "python.exe" } else { "python" }));
        let dir = std::env::temp_dir().join(format!("aicoder-settings-{}", uuid::Uuid::new_v4()));
        let p = dir.join("settings.json");
        s.save(&p).unwrap();
        assert_eq!(Settings::load(&p), s);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn only_migrate_the_active_million_token_window_once() {
        let dir = std::env::temp_dir().join(format!("orbem-settings-{}", uuid::Uuid::new_v4()));
        let path = dir.join("settings.json");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(&path, r#"{"model_choice":"gguf","gguf_path":"Qwen3.6-35B-A3B.gguf","gguf_ctx_by_model":{"Qwen3.6-35B-A3B.gguf":1048576,"other.gguf":1048576}}"#).unwrap();
        let mut settings = Settings::load(&path);
        assert_eq!(settings.gguf_path, "Qwen3.6-35B-A3B.gguf");
        assert_eq!(settings.gguf_ctx_now(), 65_536);
        assert_eq!(settings.gguf_ctx_by_model["other.gguf"], 1_048_576);
        settings.gguf_ctx_by_model.insert(settings.gguf_path.clone(), 1_048_576);
        settings.save(&path).unwrap();
        assert_eq!(Settings::load(&path).gguf_ctx_now(), 1_048_576);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_model_can_have_its_own_limits() {
        let mut s = Settings { model_choice: "gguf".into(), gguf_path: "/m/a.gguf".into(), ..Default::default() };
        s.limits_by_model.insert("a.gguf".into(), ModelLimits { gguf_code_tokens: Some(32_768), temperature: Some(0.3), ..Default::default() });
        s.validate().unwrap();
        let a = s.for_model();
        assert_eq!((a.gguf_code_tokens, a.temperature, a.gguf_tool_limit), (32_768, 0.3, 16));
        assert_eq!(a.model_key(), s.model_key(), "limits don't reload the model");
        s.gguf_path = "/m/b.gguf".into();
        assert_eq!(s.for_model(), s);
        s.limits_by_model.insert("b.gguf".into(), ModelLimits { gguf_tool_limit: Some(0), ..Default::default() });
        assert!(s.validate().unwrap_err().starts_with("b.gguf"));
    }

    #[test]
    fn hardware_choices_are_checked_and_reload_the_model() {
        let base = Settings { model_choice: "gguf".into(), ..Default::default() };
        let changes: [fn(&mut Settings); 11] = [|s| s.hw_mode = "cpu".into(), |s| s.hw_gpus = vec!["CUDA1".into()], |s| s.hw_gpu_limit_mib = 4096,
            |s| s.hw_ram_limit_mib = 8192, |s| s.hw_cache_ram_mib = 0, |s| s.hw_ram_mode = "lock".into(), |s| s.hw_threads = 4, |s| s.hw_priority = "low".into(),
            |s| s.hw_kv_place = "ram".into(), |s| s.hw_kv_type = "f16".into(), |s| s.hw_mode = "gpu".into()];
        for (i, change) in changes.iter().enumerate() {
            let mut s = base.clone();
            change(&mut s);
            s.validate().unwrap();
            assert_ne!(s.model_key(), base.model_key(), "change {i}");
        }
        let bad: [fn(&mut Settings); 6] = [|s| s.hw_mode = "tpu".into(), |s| s.hw_gpu_limit_mib = 100, |s| s.hw_ram_limit_mib = 500, |s| s.hw_threads = 9999,
            |s| s.hw_gpus = vec!["--model x".into()], |s| s.hw_kv_type = "q2".into()];
        for (i, change) in bad.iter().enumerate() {
            let mut s = base.clone();
            change(&mut s);
            assert!(s.validate().is_err(), "bad value {i}");
        }
        // settings files from before these choices keep working as they did
        let old: Settings = serde_json::from_str(r#"{"model_choice":"gguf","gguf_gpu_margin_mib":2048}"#).unwrap();
        assert_eq!((old.hw_mode.as_str(), old.hw_cache_ram_mib, old.gguf_gpu_margin_mib), ("auto", 2048, 2048));
    }

    #[test]
    fn reply_limits_apply_without_reloading_but_gpu_margin_requires_reload() {
        let mut s = Settings::default();
        s.model_choice = "gguf".into();
        let key = s.model_key();
        s.gguf_reply_tokens = 8192;
        s.gguf_stall_seconds = 120;
        s.gguf_tool_limit = 32;
        s.compact_percent = 65;
        assert_eq!(s.model_key(), key);
        s.gguf_gpu_margin_mib = 2048;
        assert_ne!(s.model_key(), key);
        s.gguf_stall_seconds = 0;
        assert!(s.validate().is_err());
    }

    #[test]
    fn partial_file_fills_defaults() {
        let s: Settings = serde_json::from_str(r#"{"temperature": 0.7}"#).unwrap();
        assert_eq!(s.temperature, 0.7);
        assert_eq!(s.max_new_tokens, 1024);
    }

    #[test]
    fn validation_rejects_bad_values() {
        let mut s = Settings::default();
        s.max_new_tokens = 8000;
        s.context_tokens = 8192;
        assert!(s.validate().is_err());
        s = Settings::default();
        s.temperature = 3.0;
        assert!(s.validate().is_err());
    }

    #[test]
    fn effort_levels() {
        let mut s = Settings::default();
        assert_eq!(effort_params(&s), EffortParams { thinking: false, max_new_tokens: 1024 });
        s.effort = "low".into();
        assert_eq!(effort_params(&s), EffortParams { thinking: false, max_new_tokens: 512 });
        s.effort = "high".into();
        assert_eq!(effort_params(&s), EffortParams { thinking: true, max_new_tokens: 2048 });
        s.effort = "max".into();
        assert_eq!(effort_params(&s).max_new_tokens, 4096);
        s.context_tokens = 4096;
        assert_eq!(effort_params(&s).max_new_tokens, 3840, "capped to leave prompt room");
        s.effort = "huge".into();
        assert!(s.validate().is_err());
    }

    #[test]
    fn old_thinking_setting_migrates_to_high_effort() {
        let dir = std::env::temp_dir().join(format!("aicoder-mig-set-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("settings.json");
        std::fs::write(&p, r#"{"thinking": true, "temperature": 0.0}"#).unwrap();
        assert_eq!(Settings::load(&p).effort, "high");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn system_prompt_only_when_personalized() {
        let mut s = Settings::default();
        assert_eq!(system_prompt(&s, None), None);
        assert_eq!(system_prompt(&s, Some("   ")), None);
        s.call_me = "Zero".into();
        s.response_style = "concise".into();
        s.custom_instructions = "Use Rust 2021.".into();
        let p = system_prompt(&s, Some("Target: ESP32")).unwrap();
        assert!(p.contains("name is Zero") && p.contains("short") && p.contains("Rust 2021") && p.contains("ESP32"));
    }

    #[test]
    fn context_window_per_gguf_model() {
        let mut s = Settings { model_choice: "gguf".into(), ..Settings::default() };
        s.gguf_path = crate::platform::test_path(r"C:\m\Qwen3.6-35B-A3B-Q4_K_M.gguf");
        assert_eq!(s.gguf_ctx_now(), 524_288, "Qwen3.6 defaults to 512K");
        s.gguf_ctx_by_model.insert("Qwen3.6-35B-A3B-Q4_K_M.gguf".into(), 131_072);
        assert_eq!(s.gguf_ctx_now(), 131_072);
        let k = s.model_key();
        s.gguf_path = crate::platform::test_path(r"C:\m\gemma-4-12b-it-qat-q4_0.gguf");
        assert_eq!(s.gguf_ctx_now(), 262_144, "Gemma keeps its own default");
        s.gguf_ctx_by_model.insert("gemma-4-12b-it-qat-q4_0.gguf".into(), 900_000);
        assert_eq!(s.gguf_ctx_now(), 262_144, "never past a model's largest size");
        assert_ne!(s.model_key(), k);
        s.gguf_ctx_by_model.insert("x.gguf".into(), 100);
        assert!(s.validate().is_err());
    }

    #[test]
    fn model_key_ignores_generation_settings() {
        let a = Settings::default();
        let mut b = a.clone();
        b.temperature = 0.9;
        b.max_new_tokens = 300;
        assert_eq!(a.model_key(), b.model_key());
        b.use_adapter = !a.use_adapter;
        assert_ne!(a.model_key(), b.model_key());
    }
}

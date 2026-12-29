// No console window in release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod agent;
mod assistant;
mod background;
mod brain;
mod browser;
mod compact;
mod dayflow;
mod db;
mod engine;
mod fetch;
mod git;
mod hardware;
mod inference;
mod llama;
mod mail;
mod markdown;
mod models;
mod mypc;
mod plugins;
mod repeat;
mod settings;
mod weather;
mod web;
mod when;
mod docs;
mod mcp;
#[cfg(windows)]
mod pc;
#[cfg(not(windows))]
#[path = "pc_linux.rs"]
mod pc;
mod pc_rules;
mod platform;
mod site;
mod terminal;
mod turn;
mod update;
mod voice;
mod worklog;
mod worktools;

use db::{Assistant, Conversation, Db, Message, Project, SearchHit};
use engine::{Engine, ModelStatus};
use plugins::Plugin;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use settings::Settings;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use tauri::{AppHandle, Emitter, Manager, State};
use terminal::Terminal;

pub struct AppState {
    pub db: Mutex<Db>,
    pub settings: Mutex<Settings>,
    pub settings_path: PathBuf,
    pub db_path: PathBuf,
    pub engine: Arc<Engine>,
    compact_cancel: Mutex<Option<Arc<AtomicBool>>>,
    /// terminal tabs (tab 1 always exists)
    pub terminals: Mutex<std::collections::BTreeMap<u32, Arc<Terminal>>>,
    pub term_start: PathBuf,
    /// plugins found on disk (refreshed when plugin settings change)
    pub plugins: Mutex<Vec<Plugin>>,
    pub plugins_dir: PathBuf,
    /// live website preview server
    pub site: Arc<site::Site>,
}

/// The AI's projects folder (Documentsicoder Projects unless changed in Settings).
fn workspace(state: &AppState) -> PathBuf {
    let w = state.settings.lock().unwrap().workspace_dir.trim().to_string();
    if w.is_empty() { settings::default_workspace() } else { PathBuf::from(w) }
}

/// A new folder inside the projects folder: "<name>", or "<name> (2)" etc. if that's taken.
fn new_project_dir(state: &AppState, name: &str) -> R<String> {
    let ws = workspace(state);
    let base = safe_file_name(name);
    let mut dir = ws.join(&base);
    let mut n = 2;
    while dir.exists() {
        dir = ws.join(format!("{base} ({n})"));
        n += 1;
    }
    std::fs::create_dir_all(&dir).map_err(|e| format!("could not create {}: {e}", dir.display()))?;
    Ok(dir.display().to_string())
}

fn claude_home() -> Option<PathBuf> {
    crate::platform::home().map(|h| PathBuf::from(h).join(".claude"))
}

fn rescan_plugins(state: &AppState) -> Vec<Plugin> {
    let s = state.settings.lock().unwrap().clone();
    let found = plugins::discover(claude_home().as_deref(), &state.plugins_dir, &s.plugin_dirs, &s.enabled_plugins);
    *state.plugins.lock().unwrap() = found.clone();
    found
}

type R<T> = Result<T, String>;

// ---------- conversations ----------

#[tauri::command]
fn list_conversations(state: State<'_, AppState>, archived: Option<bool>) -> R<Vec<Conversation>> {
    state.db.lock().unwrap().list_conversations(archived.unwrap_or(false))
}

#[tauri::command]
fn create_conversation(state: State<'_, AppState>, project_id: Option<String>, assistant_id: Option<String>, mode: Option<String>) -> R<Conversation> {
    state.db.lock().unwrap().create_conversation_mode(None, project_id.as_deref(), assistant_id.as_deref(), mode.as_deref().unwrap_or("chat"))
}

// ---------- assistants (custom instructions + starters, like GPTs) ----------

#[tauri::command]
fn list_assistants(state: State<'_, AppState>) -> R<Vec<Assistant>> {
    state.db.lock().unwrap().list_assistants()
}

#[tauri::command]
fn save_assistant(state: State<'_, AppState>, assistant: Assistant) -> R<Assistant> {
    state.db.lock().unwrap().save_assistant(&assistant)
}

#[tauri::command]
fn delete_assistant(state: State<'_, AppState>, id: String) -> R<()> {
    state.db.lock().unwrap().delete_assistant(&id)
}

#[tauri::command]
fn rename_conversation(state: State<'_, AppState>, id: String, title: String) -> R<()> {
    state.db.lock().unwrap().rename_conversation(&id, &title)
}

#[tauri::command]
fn set_pinned(state: State<'_, AppState>, id: String, pinned: bool) -> R<()> {
    state.db.lock().unwrap().set_pinned(&id, pinned)
}

#[tauri::command]
fn set_archived(state: State<'_, AppState>, id: String, archived: bool) -> R<()> {
    state.db.lock().unwrap().set_archived(&id, archived)
}

#[tauri::command]
fn move_to_project(state: State<'_, AppState>, id: String, project_id: Option<String>) -> R<()> {
    state.db.lock().unwrap().set_project(&id, project_id.as_deref())
}

#[tauri::command]
fn delete_conversation(state: State<'_, AppState>, id: String) -> R<()> {
    if state.engine.active_conversation().as_deref() == Some(id.as_str()) {
        state.engine.cancel()?;
    }
    state.db.lock().unwrap().delete_conversation(&id)?;
    worklog::forget_chat(&worklog_dir(&state), Some(&id))
}

#[tauri::command]
fn get_messages(state: State<'_, AppState>, conversation_id: String) -> R<Vec<Message>> {
    state.db.lock().unwrap().messages(&conversation_id)
}

#[tauri::command]
fn search(state: State<'_, AppState>, query: String) -> R<Vec<SearchHit>> {
    state.db.lock().unwrap().search(&query)
}

// ---------- projects ----------

#[tauri::command]
fn list_projects(state: State<'_, AppState>) -> R<Vec<Project>> {
    state.db.lock().unwrap().list_projects()
}

fn check_folder(folder: &str) -> R<()> {
    if !folder.trim().is_empty() && !Path::new(folder.trim()).is_dir() {
        return Err(format!("folder not found: {folder}"));
    }
    Ok(())
}

#[tauri::command]
fn create_project(state: State<'_, AppState>, name: String, instructions: String, folder: Option<String>) -> R<Project> {
    let mut folder = folder.unwrap_or_default();
    check_folder(&folder)?;
    // no folder chosen: the project gets its own folder in the projects folder
    if folder.trim().is_empty() && !name.trim().is_empty() {
        folder = new_project_dir(&state, &name)?;
    }
    state.db.lock().unwrap().create_project(&name, &instructions, &folder)
}

#[tauri::command]
fn update_project(state: State<'_, AppState>, id: String, name: String, instructions: String, folder: Option<String>) -> R<Project> {
    let folder = folder.unwrap_or_default();
    check_folder(&folder)?;
    state.db.lock().unwrap().update_project(&id, &name, &instructions, &folder)
}

#[tauri::command]
fn delete_project(state: State<'_, AppState>, id: String) -> R<()> {
    state.db.lock().unwrap().delete_project(&id)
}

// ---------- chatting ----------

#[derive(Deserialize, Serialize, Clone)]
struct Attachment {
    name: String,
    /// a text/code file's contents ("" for an image)
    #[serde(default)]
    text: String,
    /// a photo, as a data: URL (JPEG/PNG/WebP/GIF, resized in the app before sending)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    image: Option<String>,
}

const MAX_IMAGES: usize = 4;
const MAX_IMAGE_BYTES: usize = 6 * 1024 * 1024;

fn check_image(a: &Attachment) -> R<()> {
    let Some(img) = &a.image else { return Ok(()) };
    let ok_type = ["data:image/jpeg;base64,", "data:image/png;base64,", "data:image/webp;base64,", "data:image/gif;base64,"]
        .iter()
        .any(|p| img.starts_with(p));
    if !ok_type {
        return Err(format!("{}: only JPEG, PNG, WebP or GIF images can be attached", a.name));
    }
    if img.len() > MAX_IMAGE_BYTES {
        return Err(format!("{} is too large (max 6 MB after resizing)", a.name));
    }
    Ok(())
}

/// Does the selected model read images? (a GGUF model whose image reader is downloaded)
fn model_sees_images(s: &Settings) -> bool {
    s.model_choice == "gguf" && models::find_mmproj(Path::new(&s.gguf_path)).is_some()
}

/// PC control for a reply: None = off, Some(vision) = on, and whether the model can look at screenshots.
pub(crate) fn pc_control(s: &Settings) -> Option<bool> {
    (s.pc_control && s.model_choice == "gguf").then(|| model_sees_images(s))
}

const MAX_FILES: usize = 10;
const MAX_FILE_CHARS: usize = 200_000;
const MAX_TOTAL_CHARS: usize = 400_000;

fn file_lang(name: &str) -> &str {
    Path::new(name).extension().and_then(|e| e.to_str()).unwrap_or("")
}

/// What the model sees for one stored message: plugin instructions (skills/agents), the text (or the
/// expanded `/command`), then any attached files as code blocks.
fn model_content(m: &Message) -> String {
    let mut c = String::new();
    if let Some(ins) = m.meta.get("instructions").and_then(|a| a.as_array()) {
        for i in ins {
            let kind = i["kind"].as_str().unwrap_or("skill");
            let what = if kind == "agent" { "Act as the following agent" } else { "Follow the instructions of this skill" };
            c.push_str(&format!("{what} (`{}`):\n<<<\n{}\n>>>\n\n", i["slash"].as_str().unwrap_or(""), i["text"].as_str().unwrap_or("").trim()));
        }
    }
    c.push_str(m.meta.get("expanded").and_then(|e| e.as_str()).unwrap_or(&m.content));
    // canvases the user edited before sending this message: the model builds on their version
    if let Some(edits) = m.meta.get("canvas_edits").and_then(|a| a.as_array()) {
        for e in edits {
            c.push_str(&format!("\n\n[I edited the canvas \"{}\". Its current content:]\n<<<\n{}\n>>>",
                e["title"].as_str().unwrap_or(""), e["content"].as_str().unwrap_or("")));
        }
    }
    if let Some(atts) = m.meta.get("attachments").and_then(|a| a.as_array()) {
        for a in atts.iter().filter(|a| a.get("image").is_none()) {
            let name = a["name"].as_str().unwrap_or("file");
            let text = a["text"].as_str().unwrap_or("");
            c.push_str(&format!("\n\nAttached file `{name}`:\n```{}\n{}\n```", file_lang(name), text.trim_end()));
        }
    }
    c
}

/// Full prompt history for a conversation: optional system prompt (personalization + project
/// instructions), then every message.
fn build_history(db: &Db, conversation_id: &str, s: &Settings) -> R<Vec<Value>> {
    let conv = db.get_conversation(conversation_id)?.ok_or("conversation not found")?;
    let project = match &conv.project_id {
        Some(p) => db.get_project(p)?,
        None => None,
    };
    let mut out = vec![];
    // project instructions + the project folder's CLAUDE.md / AGENTS.md
    let mut project_text = project.as_ref().map(|p| {
        let mut t = p.instructions.clone();
        if !p.folder.trim().is_empty() {
            if let Some(md) = plugins::folder_instructions(Path::new(p.folder.trim())) {
                t = format!("{t}\n\n{md}");
            }
        }
        t
    });
    // a custom assistant's instructions come first
    if let Some(a) = conv.assistant_id.as_deref().map(|id| db.get_assistant(id)).transpose()?.flatten() {
        let mine = format!("You are \"{}\". {}", a.name, a.instructions.trim());
        project_text = Some(match project_text {
            Some(p) if !p.trim().is_empty() => format!("{mine}\n\n{p}"),
            _ => mine,
        });
    }
    let mut messages = db.messages(conversation_id)?;
    let summary = restore_summary(&mut messages);
    // website requests (or chats that already built one) get the file-naming instructions the live
    // preview needs; other chats keep the plain prompt the model was trained and scored on
    // (llama.cpp models are agents: they write website files with their tools instead)
    let building = s.live_preview
        && !(s.model_choice == "gguf" && conv.mode == "code")
        && (messages.iter().any(|m| m.role == "user" && site::looks_like_web_request(&m.content))
            || site::Site::existing(Path::new(s.workspace_dir.trim()), conversation_id).is_some());
    // Low effort's "answer briefly" would fight "write complete files"
    let mut ps = s.clone();
    if building && ps.effort == "low" {
        ps.effort = "medium".into();
    }
    let mut sys = settings::system_prompt(&ps, project_text.as_deref());
    if s.memory {
        let mems: Vec<String> = db.memories()?.into_iter().filter(|m| m.created_at < conv.created_at)
            .rev().take(60).collect::<Vec<_>>().into_iter().rev().map(|m| format!("- {}", m.content)).collect();
        if !mems.is_empty() {
            let block = format!("What you know about the user from earlier chats (memory):\n{}", mems.join("\n"));
            sys = Some(match sys { Some(p) => format!("{p}\n\n{block}"), None => block });
        }
    }
    let sys = match (sys, building) {
        (Some(p), true) => Some(format!("{p}

{}", settings::BUILD_INSTRUCTIONS)),
        (None, true) => Some(settings::BUILD_INSTRUCTIONS.to_string()),
        (sys, false) => sys,
    };
    let sys = match (sys, summary) {
        (sys, Some(sum)) => Some(format!("{}\n\n{}{sum}", sys.unwrap_or_default(), compact::HEADER)),
        (sys, None) => sys,
    };
    if let Some(sys) = sys {
        out.push(json!({"role": "system", "content": sys.trim_start().to_string()}));
    }
    let vision = model_sees_images(s);
    for m in messages {
        // an agent reply: replay its steps (text, tool calls, tool results) so the model sees what it did
        if m.role == "assistant" && s.model_choice == "gguf" {
            if let Some(tools) = m.meta.get("tools").and_then(|t| t.as_array()).filter(|t| !t.is_empty()) {
                out.extend(replay_agent_steps(&m.content, tools));
                continue;
            }
        }
        let text = if m.role == "assistant" { repeat::without_notices(&model_content(&m)) } else { model_content(&m) };
        let images: Vec<(String, String)> = m.meta.get("attachments").and_then(|a| a.as_array()).map(|atts| {
            atts.iter()
                .filter_map(|a| Some((a["name"].as_str().unwrap_or("image").to_string(), a.get("image")?.as_str()?.to_string())))
                .collect()
        }).unwrap_or_default();
        if images.is_empty() {
            out.push(json!({"role": m.role, "content": text}));
        } else if vision {
            // OpenAI-style parts: llama.cpp passes the images to the model's image reader
            let mut parts = vec![json!({"type": "text", "text": text})];
            parts.extend(images.iter().map(|(_, url)| json!({"type": "image_url", "image_url": {"url": url}})));
            out.push(json!({"role": m.role, "content": parts}));
        } else {
            let names: Vec<_> = images.iter().map(|(n, _)| format!("`{n}`")).collect();
            out.push(json!({"role": m.role, "content": format!(
                "{text}\n\n[The user attached {} ({}), but the current model can't see images.]",
                if images.len() == 1 { "an image" } else { "images" }, names.join(", "))}));
        }
    }
    if s.model_choice == "gguf" {
        turn::mask(&mut out, 4);
    }
    Ok(out)
}

fn checkpoint_dir(state: &AppState, gen_id: &str) -> R<PathBuf> {
    if gen_id.is_empty() || !gen_id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
        return Err("bad checkpoint id".into());
    }
    Ok(state.settings_path.parent().unwrap().join("checkpoints").join(gen_id))
}
/// The files a reply changed (for the undo confirmation).
#[tauri::command]
fn checkpoint_files(state: State<'_, AppState>, gen_id: String) -> R<Vec<agent::CheckpointFile>> {
    Ok(agent::checkpoint_files(&checkpoint_dir(&state, &gen_id)?))
}
/// Undo a reply's file changes: originals back, files it created removed.
#[tauri::command]
fn undo_checkpoint(state: State<'_, AppState>, gen_id: String, message_id: i64) -> R<Vec<String>> {
    if state.engine.active_conversation().is_some() {
        return Err("wait for the current reply to finish first".into());
    }
    let done = agent::restore_checkpoint(&checkpoint_dir(&state, &gen_id)?)?;
    // the files are back: trouble with the log must not hide that
    if let Err(e) = worklog::undone(&worklog_dir(&state), &gen_id) {
        state.engine.log_line(&format!("[orbem] {e}"));
    }
    let db = state.db.lock().unwrap();
    if let Some(m) = db.get_message(message_id)? {
        let mut meta = m.meta.clone();
        meta["undone"] = json!(true);
        db.set_message_meta(message_id, &meta)?;
    }
    Ok(done)
}

/// A /compact summary: stored as a system message marked compact.
fn is_summary(m: &Message) -> bool {
    m.role == "system" && m.meta.get("compact").and_then(|v| v.as_bool()) == Some(true)
}

/// Apply only to a working copy. The full reply, original tool cards and undo
/// checkpoint remain in SQLite. Offsets on tool cards are in JavaScript units.
fn restore_summary(messages: &mut Vec<Message>) -> Option<String> {
    for i in (0..messages.len()).rev() {
        let m = &mut messages[i];
        if is_summary(m) {
            let summary = m.content.clone();
            messages.drain(..=i);
            return Some(summary);
        }
        if m.role != "assistant" || m.meta["undone"] == true { continue; }
        let checkpoint = &m.meta["mid_summary"];
        let (Some(text), Some(bytes), Some(count)) = (checkpoint["text"].as_str(),
            checkpoint["bytes"].as_u64(), checkpoint["tools"].as_u64()) else { continue };
        if text.is_empty() || !m.content.is_char_boundary(bytes as usize)
            || count > m.meta["tools"].as_array().map_or(0, Vec::len) as u64 { continue; }
        let summary = text.to_owned();
        let units = m.content[..bytes as usize].encode_utf16().count() as u64;
        m.content.drain(..bytes as usize);
        if let Some(tools) = m.meta["tools"].as_array_mut() {
            tools.drain(..count as usize);
            for tool in tools {
                tool["offset"] = json!(tool["offset"].as_u64().unwrap_or(0).saturating_sub(units));
            }
        }
        let keep = messages[..i].iter().rposition(|m| m.role == "user").unwrap_or(i);
        messages.drain(..keep);
        return Some(summary);
    }
    None
}

/// /compact: summarize the conversation with the model and store the summary as a "summary" message.
/// From then on the model sees the summary (in its system prompt) plus the messages after it.
#[tauri::command]
async fn compact_conversation(app: AppHandle, conversation_id: String, focus: Option<String>, auto: Option<bool>) -> R<Message> {
    let state = app.state::<AppState>();
    let cancel = Arc::new(AtomicBool::new(false));
    {
        let mut active = state.compact_cancel.lock().unwrap();
        if active.is_some() {
            return Err("already compacting a conversation".into());
        }
        *active = Some(cancel.clone());
    }
    let result = compact_chat(&app, conversation_id, focus, auto, cancel).await;
    *state.compact_cancel.lock().unwrap() = None;
    result
}

async fn compact_chat(app: &AppHandle, conversation_id: String, focus: Option<String>, auto: Option<bool>, cancel: Arc<AtomicBool>) -> R<Message> {
    let state = app.state::<AppState>();
    let s = state.settings.lock().unwrap().clone();
    if s.model_choice != "gguf" {
        return Err("compacting works with llama.cpp models (Qwen, Gemma and the other GGUF models)".into());
    }
    let st = state.engine.status();
    if st.state != "ready" {
        return Err(format!("the model is not ready ({})", st.state));
    }
    let port = state.engine.inner.lock().unwrap().llama_port.ok_or("the model is not running")?;
    let (mut msgs, n_msgs, pinned) = {
        let db = state.db.lock().unwrap();
        let mut all = db.messages(&conversation_id)?;
        let last = all.iter().rposition(is_summary);
        let since = last.map_or(0, |i| i + 1);
        let n_msgs = all.len() - since;
        if n_msgs < 2 {
            return Err("there is nothing new to compact yet".into());
        }
        let pinned = restore_summary(&mut all).map(|text| compact::pins(&text).to_owned()).unwrap_or_default();
        (build_history(&db, &conversation_id, &s)?, n_msgs, pinned)
    };
    let before: u32 = msgs.iter().map(llama::estimate_tokens).sum();
    turn::mask(&mut msgs, 0);
    let ctx = s.gguf_ctx_now();
    let limit = compact::budget(ctx);
    let mut ask = compact::PROMPT.to_string();
    if let Some(f) = focus.as_deref().map(str::trim).filter(|f| !f.is_empty()) {
        ask.push_str(&format!("\n\nPay particular attention to: {f}"));
    }
    // the same prompt opening a reply in this chat gets (agent instructions + tools), so the
    // processed history is reused instead of re-read
    let tools_on = conversation_mode(&state.engine, &conversation_id) == "code";
    let (dir, roots) = agent_folder(&state.engine, &conversation_id);
    let book = (tools_on && s.work_log).then(|| worklog::Book::new(worklog_dir(&state), dir.clone(), &conversation_id, ""));
    let actx = agent::Ctx { book, dir, roots, mode: s.permission_mode.clone(), ultracode: s.ultracode && tools_on, persist: s.persist, checkpoint: None, research: false, memory: s.memory,
        docs: conversation_documents(&state.engine, &conversation_id), pc: pc_control(&s), web: s.web_search, brain: brain::folder(&s) };
    let kind = if tools_on { agent::Tools::Code } else if s.web_search || s.pc_control || s.brain { agent::Tools::Chat } else { agent::Tools::None };
    let tools = agent::prepare(&actx, &mut msgs, kind);
    // Fit the actual system prompt and reserve the smaller generation budget.
    // Keep as many source turns as possible for the initial extraction of rules.
    let instruction = json!({"role": "user", "content": ask});
    let reserve = limit + llama::estimate_tokens(&instruction) + if tools.is_empty() { 0 } else { 1_500 };
    let (mut msgs, _) = llama::fit_messages(msgs, ctx.saturating_sub(reserve));
    msgs.push(instruction);
    // Use greedy decoding for the structured handoff, independently of chat temperature.
    let mut body = json!({
        "messages": msgs, "id_slot": 0, "cache_prompt": true,
    });
    if !tools.is_empty() {
        body["tools"] = json!(tools);
    }
    let engine = state.engine.clone();
    let conv = conversation_id.clone();
    let stall = std::time::Duration::from_secs(s.gguf_stall_seconds.into());
    let stop = cancel.clone();
    let (summary, prompt_tokens) = tauri::async_runtime::spawn_blocking(move || -> R<(String, u64)> {
        llama::slot_switch(&engine, port, &conv); // the chat's processed history is reused, not re-read
        compact::summarize(port, body, &pinned, limit, &stop, stall, |processed, total, tokens| {
            let _ = engine.app().emit("compact-progress", json!({
                "conversation_id": conv, "total":total, "processed":processed, "tokens":tokens
            }));
        })
    }).await.map_err(|e| e.to_string())??;
    // real token counts (llama.cpp's tokenizer), not the 3-characters-a-token estimate
    let instr_tokens = llama::count_tokens(port, &ask).unwrap_or(0) as u64;
    let before = if prompt_tokens > 0 { prompt_tokens.saturating_sub(instr_tokens + 10) } else { before as u64 };
    if cancel.load(Ordering::SeqCst) {
        return Err("cancelled".into());
    }
    let db = state.db.lock().unwrap();
    let m = db.add_message(&conversation_id, "system", &summary, &json!({
        "compact": true, "auto": auto.unwrap_or(false), "focus": focus, "messages_replaced": n_msgs, "context_before": before,
    }))?;
    let new_hist = build_history(&db, &conversation_id, &s)?;
    let text: String = new_hist.iter().map(|h| h["content"].as_str().unwrap_or("")).collect::<Vec<_>>().join("\n");
    let tools = if db.get_conversation(&conversation_id)?.is_some_and(|c| c.mode == "code") { 1_500 } else { 0 };
    let after = llama::count_tokens(port, &text).map(|n| n + tools).unwrap_or_else(|| new_hist.iter().map(llama::estimate_tokens).sum::<u32>() + tools);
    let mut meta = m.meta.clone();
    meta["context_after"] = json!(after);
    db.set_message_meta(m.id, &meta)?;
    Ok(Message { meta, ..m })
}

/// An agent reply as the model produced it: [assistant text + tool_calls, tool results]..., final text.
/// Tool calls sit at UTF-16 offsets into the reply text (meta.tools[].offset); helper agents' own
/// calls (parent set) are left out: the model only saw the helper's report.
fn replay_agent_steps(content: &str, tools: &[Value]) -> Vec<Value> {
    let units: Vec<u16> = content.encode_utf16().collect();
    let top: Vec<&Value> = tools.iter().filter(|c| c["parent"].is_null()).collect();
    let (mut out, mut pos, mut i) = (vec![], 0usize, 0usize);
    // what it said again and again is not repeated here: a model copies its own habits
    let mut said = repeat::Said::default();
    let off = |c: &Value, pos: usize| (c["offset"].as_u64().unwrap_or(0) as usize).clamp(pos, units.len());
    while i < top.len() {
        let at = off(top[i], pos);
        // something the user wrote during the reply
        if top[i]["name"] == "user_note" {
            if at > pos {
                out.push(json!({"role": "assistant", "content": String::from_utf16_lossy(&units[pos..at])}));
            }
            out.push(json!({"role": "user", "content": agent::note_text(top[i]["result"].as_str().unwrap_or(""))}));
            pos = at;
            i += 1;
            continue;
        }
        let mut group = vec![];
        while i < top.len() && off(top[i], pos) == at && top[i]["name"] != "user_note" {
            group.push(top[i]);
            i += 1;
        }
        let calls: Vec<Value> = group.iter().map(|c| json!({"id": c["id"], "type": "function",
            "function": {"name": c["name"], "arguments": c["args"].to_string()}})).collect();
        let mut text = repeat::without_notices(&String::from_utf16_lossy(&units[pos..at]));
        if said.again(&text) > 0 {
            text.clear();
        }
        out.push(json!({"role": "assistant", "content": text, "tool_calls": calls}));
        for c in &group {
            out.push(json!({"role": "tool", "tool_call_id": c["id"], "content": c["result"].as_str().unwrap_or("(no result)")}));
        }
        pos = at;
    }
    out.push(json!({"role": "assistant", "content": repeat::without_notices(&String::from_utf16_lossy(&units[pos..]))}));
    out
}

/// The agent's working folder for a chat: its project's folder if the chat is in a project with one,
/// else the chat's own folder in the projects folder (the same one the website preview uses). The
/// file tools may use that folder and the projects folder.
pub(crate) fn agent_folder(engine: &Arc<Engine>, conversation_id: &str) -> (PathBuf, Vec<PathBuf>) {
    let state = engine.app().state::<AppState>();
    let ws = workspace(&state);
    let _ = std::fs::create_dir_all(&ws);
    let project = {
        let db = state.db.lock().unwrap();
        db.get_conversation(conversation_id).ok().flatten().and_then(|c| {
            let title = c.title.clone();
            let folder = c.project_id.as_deref().and_then(|p| db.get_project(p).ok().flatten()).map(|p| p.folder.trim().to_string());
            Some((title, folder))
        })
    };
    let (title, folder) = project.unwrap_or_default();
    let dir = folder.filter(|f| !f.is_empty() && Path::new(f).is_dir()).map(PathBuf::from)
        // not created yet: the agent makes it when it first writes a file or runs a command
        .unwrap_or_else(|| site::project_folder_path(&ws, conversation_id, &title));
    let roots = vec![dir.clone(), ws];
    (dir, roots)
}

#[cfg(windows)]
#[link(name = "user32")]
extern "system" {
    fn keybd_event(vk: u8, scan: u8, flags: u32, extra: usize);
}

/// Dictation: opens Windows voice typing (Win+H), which types what you say into the focused message
/// box. It's Windows' own feature (Settings > Time & language > Speech decides online or on-device).
#[tauri::command]
fn start_dictation() -> R<()> {
    #[cfg(windows)]
    unsafe {
        const VK_LWIN: u8 = 0x5B;
        const KEYUP: u32 = 0x0002;
        keybd_event(VK_LWIN, 0, 0, 0);
        keybd_event(b'H', 0, 0, 0);
        keybd_event(b'H', 0, KEYUP, 0);
        keybd_event(VK_LWIN, 0, KEYUP, 0);
    }
    if !cfg!(windows) {
        return Err("Dictation uses Windows voice typing, so it isn't available on Linux.".into());
    }
    Ok(())
}

/// Which page a chat belongs to ("chat" or "code"); Code chats get the agent's tools.
// ---- images: SDXL-Turbo, run by the project's Python (aicoder.imagegen) ----
fn b64(bytes: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for c in bytes.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        out.push(T[(n >> 18) as usize & 63] as char);
        out.push(T[(n >> 12) as usize & 63] as char);
        out.push(if c.len() > 1 { T[(n >> 6) as usize & 63] as char } else { '=' });
        out.push(if c.len() > 2 { T[n as usize & 63] as char } else { '=' });
    }
    out
}
fn free_vram_mb() -> Option<u32> {
    let mut c = std::process::Command::new("nvidia-smi");
    c.args(["--query-gpu=memory.free", "--format=csv,noheader,nounits"]);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000);
    }
    String::from_utf8(c.output().ok()?.stdout).ok()?.lines().next()?.trim().parse().ok()
}
/// A generated image as a data: URL (only files in Orbem's images folder).
#[tauri::command]
fn image_data(state: State<'_, AppState>, path: String) -> R<String> {
    let root = state.settings_path.parent().unwrap().join("images");
    let p = PathBuf::from(&path);
    let ok = p.canonicalize().ok().zip(root.canonicalize().ok()).is_some_and(|(p, r)| p.starts_with(r));
    if !ok {
        return Err("not an Orbem image".into());
    }
    Ok(format!("data:image/png;base64,{}", b64(&std::fs::read(&p).map_err(|e| e.to_string())?)))
}
/// /image: make images with SDXL-Turbo. If the GPU doesn't have room, the chat model is paused
/// meanwhile and reloaded afterwards. Saves the request and the result as two messages.
#[tauri::command]
async fn generate_image(app: AppHandle, conversation_id: String, prompt: String, count: Option<u32>) -> R<Value> {
    let state = app.state::<AppState>();
    let s = state.settings.lock().unwrap().clone();
    let model = Path::new(&s.project_root).join(".cache").join("sdxl-turbo");
    if !model.join("unet").join("diffusion_pytorch_model.fp16.safetensors").is_file() {
        return Err("the image model (SDXL-Turbo) isn't downloaded yet".into());
    }
    if state.engine.active_conversation().is_some() {
        return Err("wait for the current reply to finish first".into());
    }
    let prompt = prompt.trim().to_string();
    if prompt.is_empty() {
        return Err("describe the image after /image".into());
    }
    let count = count.unwrap_or(1).clamp(1, 4);
    let user_message = state.db.lock().unwrap().add_message(&conversation_id, "user", &format!("/image {prompt}"),
        &json!({"image_request": {"count": count}}))?;
    let out_dir = state.settings_path.parent().unwrap().join("images").join(&conversation_id);
    let engine = state.engine.clone();
    let emit = { let app = app.clone(); let conv = conversation_id.clone(); move |v: Value| { let _ = tauri::Emitter::emit(&app, "image-progress", json!({"conversation_id": conv, "ev": v})); } };
    let job = json!({"prompt": prompt, "width": 512, "height": 512, "steps": 4, "count": count, "model": model.display().to_string(), "out_dir": out_dir.display().to_string()});
    let s2 = s.clone();
    let result = tauri::async_runtime::spawn_blocking(move || -> R<(Vec<String>, bool, f64)> {
        use std::io::{BufRead, Write as _};
        let t0 = std::time::Instant::now();
        // room on the GPU: SDXL-Turbo with offload peaks around 5-6 GB
        let running = matches!(engine.status().state.as_str(), "ready" | "loading" | "starting");
        let paused = running && free_vram_mb().is_some_and(|f| f < 7_000);
        if paused {
            emit(json!({"ev": "pausing"}));
            engine.stop_process("making an image");
        }
        let mut cmd = std::process::Command::new(&s2.python_path);
        cmd.args(["-m", "aicoder.imagegen"]).current_dir(&s2.project_root)
            .env("PYTHONUNBUFFERED", "1").env("PYTHONIOENCODING", "utf-8").env("HF_HUB_OFFLINE", "1")
            .stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::null());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x0800_0000);
        }
        let run = (|| -> R<Vec<String>> {
            let mut child = cmd.spawn().map_err(|e| format!("could not start Python: {e}"))?;
            writeln!(child.stdin.take().unwrap(), "{job}").map_err(|e| e.to_string())?;
            let mut files = vec![];
            let mut err = None;
            for line in std::io::BufReader::new(child.stdout.take().unwrap()).lines().map_while(Result::ok) {
                let Ok(v) = serde_json::from_str::<Value>(&line) else { continue };
                match v["ev"].as_str() {
                    Some("done") => files = v["files"].as_array().into_iter().flatten().filter_map(|f| f.as_str().map(String::from)).collect(),
                    Some("error") => err = v["error"].as_str().map(String::from),
                    _ => {}
                }
                emit(v);
            }
            let _ = child.wait();
            if let Some(e) = err { return Err(format!("image generation failed: {e}")); }
            if files.is_empty() { return Err("image generation produced nothing".into()); }
            Ok(files)
        })();
        if paused {
            emit(json!({"ev": "reloading"}));
            let e = engine.clone();
            std::thread::spawn(move || e.start(&s2));
        }
        Ok((run?, paused, t0.elapsed().as_secs_f64()))
    }).await.map_err(|e| e.to_string())?;
    let (files, paused, secs) = result?;
    let assistant_message = state.db.lock().unwrap().add_message(&conversation_id, "assistant",
        &format!("Here {} for: {prompt}", if files.len() == 1 { "is the image" } else { "are the images" }),
        &json!({"images": files, "image_prompt": prompt, "seconds": (secs * 10.0).round() / 10.0, "paused_chat_model": paused, "model": "SDXL-Turbo"}))?;
    Ok(json!({"user_message": user_message, "assistant_message": assistant_message}))
}

// ---- live voice: see voice.rs ----
fn voice_places(state: &AppState) -> [PathBuf; 2] {
    voice::places(&state.settings.lock().unwrap().project_root, state.settings_path.parent().unwrap())
}
fn voice_tmp(state: &AppState) -> PathBuf {
    state.settings_path.parent().unwrap().join("voice")
}
#[tauri::command]
fn voice_available(state: State<'_, AppState>) -> voice::Ready {
    voice::ready(&voice_places(&state))
}
/// Download the voice files that are missing; progress arrives as "voice-setup" events.
#[tauri::command]
fn voice_setup(app: AppHandle, state: State<'_, AppState>) -> R<()> {
    let places = voice_places(&state);
    voice::setup(places, move |p| {
        let _ = app.emit("voice-setup", p);
    })
}
#[tauri::command]
fn voice_setup_stop() {
    voice::stop_setup();
}
/// Speech → text. The body is a 16 kHz mono WAV recording; the "hint" header may hold a name to expect.
#[tauri::command]
async fn transcribe(app: AppHandle, request: tauri::ipc::Request<'_>) -> R<String> {
    let tauri::ipc::InvokeBody::Raw(bytes) = request.body() else { return Err("expected audio".into()) };
    let bytes = bytes.clone();
    let hint = request.headers().get("hint").and_then(|h| h.to_str().ok()).map(|h| h.chars().filter(|c| c.is_alphanumeric() || *c == ' ').take(20).collect::<String>());
    let state = app.state::<AppState>();
    let (places, tmp) = (voice_places(&state), voice_tmp(&state));
    tauri::async_runtime::spawn_blocking(move || voice::transcribe(&places, &tmp, &bytes, hint.as_deref())).await.map_err(|e| e.to_string())?
}
/// Text → speech as a WAV data: URL. `speed` < 1 is faster, > 1 slower. `speaker`: which voice.
#[tauri::command]
async fn synthesize(app: AppHandle, text: String, speed: Option<f32>, speaker: Option<u32>) -> R<String> {
    let state = app.state::<AppState>();
    let (places, tmp) = (voice_places(&state), voice_tmp(&state));
    tauri::async_runtime::spawn_blocking(move || {
        voice::speak(&places, &tmp, &text, speed.unwrap_or(1.0), speaker).map(|wav| format!("data:audio/wav;base64,{}", b64(&wav)))
    }).await.map_err(|e| e.to_string())?
}
/// The conversation is over: unload the voice.
#[tauri::command]
async fn voice_rest() {
    let _ = tauri::async_runtime::spawn_blocking(voice::rest).await;
}
/// A built-in companion character (its personality lives in assistant instructions with a fixed id).
#[tauri::command]
fn ensure_companion(state: State<'_, AppState>, id: String, name: String, emoji: String, description: String, instructions: String) -> R<()> {
    if !id.starts_with("companion-") {
        return Err("not a companion".into());
    }
    state.db.lock().unwrap().put_companion(&id, &name, &emoji, &description, &instructions)
}

// ---- MCP connectors ----
#[tauri::command]
fn mcp_status(state: State<'_, AppState>) -> Vec<mcp::ServerStatus> {
    mcp::status(&state.settings.lock().unwrap().mcp_servers)
}
/// Save the connector list and (re)start the enabled ones.
#[tauri::command]
async fn save_mcp_servers(app: AppHandle, servers: Vec<mcp::McpServer>) -> R<Vec<mcp::ServerStatus>> {
    let state = app.state::<AppState>();
    let mut names = std::collections::HashSet::new();
    for s in &servers {
        if s.name.trim().is_empty() || s.command.trim().is_empty() {
            return Err("every connector needs a name and a command".into());
        }
        if !names.insert(s.name.to_lowercase()) {
            return Err(format!("two connectors are called {}", s.name));
        }
    }
    let s = {
        let mut st = state.settings.lock().unwrap();
        st.mcp_servers = servers.clone();
        st.save(&state.settings_path)?;
        st.clone()
    };
    tauri::async_runtime::spawn_blocking(move || mcp::sync(&s.mcp_servers)).await.map_err(|e| e.to_string())?;
    Ok(mcp::status(&servers))
}
/// Connectors from Claude Desktop's config (stdio servers; added switched off).
#[tauri::command]
fn import_claude_desktop_mcp() -> R<Vec<mcp::McpServer>> {
    let p = std::env::var_os("APPDATA").map(PathBuf::from).ok_or("no APPDATA")?.join("Claude").join("claude_desktop_config.json");
    let text = std::fs::read_to_string(&p).map_err(|_| format!("no Claude Desktop config at {}", p.display()))?;
    Ok(mcp::from_claude_desktop(&text))
}

// ---- canvas ----
pub(crate) fn save_canvas_tool(engine: &Arc<Engine>, args: &Value) -> R<String> {
    let conv = engine.active_conversation().ok_or("no active chat")?;
    let title = args["title"].as_str().unwrap_or("").trim();
    let content = args["content"].as_str().unwrap_or("");
    if title.is_empty() || content.trim().is_empty() {
        return Err("title and content are required".into());
    }
    let kind = if args["kind"].as_str() == Some("code") { "code" } else { "document" };
    let state = engine.app().state::<AppState>();
    let c = state.db.lock().unwrap().save_canvas(&conv, title, kind, args["language"].as_str().unwrap_or(""), content, "model")?;
    let _ = tauri::Emitter::emit(engine.app(), "canvas-changed", json!({"conversation_id": conv, "id": c.id}));
    Ok(format!("Canvas \"{title}\" saved (version {}). The user sees it in the side panel.", c.versions.len()))
}
#[tauri::command]
fn list_canvases(state: State<'_, AppState>, conversation_id: String) -> R<Vec<db::Canvas>> {
    state.db.lock().unwrap().canvases(&conversation_id)
}
/// The user edited a canvas: a new version, sent to the model with their next message.
#[tauri::command]
fn save_canvas_edit(state: State<'_, AppState>, conversation_id: String, title: String, content: String) -> R<db::Canvas> {
    state.db.lock().unwrap().save_canvas(&conversation_id, &title, "", "", &content, "user")
}

// ---- documents: PDFs and large files, searched by the model ----
pub(crate) fn conversation_documents(engine: &Arc<Engine>, conversation_id: &str) -> Vec<String> {
    let state = engine.app().state::<AppState>();
    let db = state.db.lock().unwrap();
    let project = db.get_conversation(conversation_id).ok().flatten().and_then(|c| c.project_id);
    db.document_names(conversation_id, project.as_deref()).unwrap_or_default()
}
/// The search_documents tool: the best passages for a query in this chat's (and project's) documents.
pub(crate) fn search_documents(engine: &Arc<Engine>, query: &str) -> R<String> {
    let conv = engine.active_conversation().ok_or("no active chat")?;
    let state = engine.app().state::<AppState>();
    let root = state.settings.lock().unwrap().project_root.clone();
    let chunks = {
        let db = state.db.lock().unwrap();
        let project = db.get_conversation(&conv)?.and_then(|c| c.project_id);
        db.document_chunks(&conv, project.as_deref())?
    };
    if chunks.is_empty() {
        return Err("this chat has no documents".into());
    }
    let semantic = chunks.iter().any(|c| !c.3.is_empty());
    let qvec = if semantic { docs::embed(&root, &[format!("search_query: {query}")]).ok().and_then(|mut v| v.pop()) } else { None };
    let hits = docs::rank(query, qvec.as_deref(), &chunks, 6);
    if hits.is_empty() {
        return Ok(format!("Nothing in the documents matches \"{query}\". Try other words."));
    }
    let mut out = format!("Passages for \"{query}\"{}:\n", if qvec.is_some() { "" } else { " (keyword search)" });
    for (name, idx, text, _) in hits {
        out.push_str(&format!("\n--- {name}, part {} ---\n{text}\n", idx + 1));
    }
    Ok(out)
}
/// Text of a PDF (the raw file bytes are the request body).
#[tauri::command]
fn extract_pdf(request: tauri::ipc::Request<'_>) -> R<String> {
    match request.body() {
        tauri::ipc::InvokeBody::Raw(bytes) => docs::pdf_text(bytes),
        _ => Err("expected the PDF's bytes".into()),
    }
}
/// Index a long document for this chat: chunks + embeddings (keywords only if the model is missing).
#[tauri::command]
async fn add_document(app: AppHandle, conversation_id: String, name: String, text: String) -> R<Value> {
    let state = app.state::<AppState>();
    let root = state.settings.lock().unwrap().project_root.clone();
    let project = state.db.lock().unwrap().get_conversation(&conversation_id)?.ok_or("conversation not found")?.project_id;
    let pieces = docs::chunks(&text);
    if pieces.is_empty() {
        return Err("the document is empty".into());
    }
    let chars = text.chars().count();
    let (embedded, semantic) = tauri::async_runtime::spawn_blocking(move || {
        let inputs: Vec<String> = pieces.iter().map(|p| format!("search_document: {p}")).collect();
        match docs::embed(&root, &inputs) {
            Ok(v) if v.len() == pieces.len() => (pieces.into_iter().zip(v).collect::<Vec<_>>(), true),
            _ => (pieces.into_iter().map(|p| (p, vec![])).collect(), false),
        }
    }).await.map_err(|e| e.to_string())?;
    let n = embedded.len();
    let id = state.db.lock().unwrap().add_document(&conversation_id, project.as_deref(), &name, &embedded, chars)?;
    Ok(json!({"id": id, "name": name, "chunks": n, "chars": chars, "semantic": semantic, "project": project.is_some()}))
}

/// Save a fact to memory (the model's remember tool).
pub(crate) fn remember(engine: &Arc<Engine>, fact: &str) -> R<String> {
    let fact: String = fact.trim().chars().take(400).collect();
    if fact.is_empty() {
        return Err("the fact is empty".into());
    }
    let state = engine.app().state::<AppState>();
    let conv = engine.active_conversation();
    let db = state.db.lock().unwrap();
    if db.memories()?.iter().any(|m| m.content.eq_ignore_ascii_case(&fact)) {
        return Ok("Already in memory.".into());
    }
    db.add_memory(&fact, conv.as_deref())?;
    if let Some(d) = brain::folder(&state.settings.lock().unwrap()) {
        if let Err(e) = brain::about(&d, &fact) {
            engine.log_line(&format!("[orbem] second brain: {e}"));
        }
    }
    let _ = tauri::Emitter::emit(engine.app(), "memory-changed", ());
    Ok(format!("Saved to memory: {fact}"))
}

#[tauri::command]
fn list_memories(state: State<'_, AppState>) -> R<Vec<db::Memory>> {
    state.db.lock().unwrap().memories()
}
#[tauri::command]
fn add_memory(state: State<'_, AppState>, content: String) -> R<db::Memory> {
    let c = content.trim();
    if c.is_empty() {
        return Err("the memory is empty".into());
    }
    state.db.lock().unwrap().add_memory(c, None)
}
#[tauri::command]
fn delete_memory(state: State<'_, AppState>, id: i64) -> R<()> {
    state.db.lock().unwrap().delete_memory(id)
}
#[tauri::command]
fn clear_memories(state: State<'_, AppState>) -> R<()> {
    state.db.lock().unwrap().clear_memories()
}

/// A chat with one of the built-in companions (Nova, Byte, Sage, Ember).
pub(crate) fn conversation_is_companion(engine: &Arc<Engine>, conversation_id: &str) -> bool {
    let state = engine.app().state::<AppState>();
    let db = state.db.lock().unwrap();
    db.get_conversation(conversation_id).ok().flatten().and_then(|c| c.assistant_id).is_some_and(|a| a.starts_with("companion-"))
}

/// The latest user message asked for Deep Research (/research).
pub(crate) fn last_user_research(engine: &Arc<Engine>, conversation_id: &str) -> bool {
    let state = engine.app().state::<AppState>();
    let db = state.db.lock().unwrap();
    db.messages(conversation_id).ok().and_then(|m| m.into_iter().rev().find(|m| m.role == "user"))
        .is_some_and(|m| m.meta.get("research").and_then(|v| v.as_bool()) == Some(true))
}

pub(crate) fn conversation_mode(engine: &Arc<Engine>, conversation_id: &str) -> String {
    let state = engine.app().state::<AppState>();
    let db = state.db.lock().unwrap();
    db.get_conversation(conversation_id).ok().flatten().map(|c| c.mode).unwrap_or_else(|| "chat".into())
}

/// Remember the page and chat you're on, so Orbem reopens there (saved straight to settings.json).
#[tauri::command]
fn remember_place(state: State<'_, AppState>, page: String, conversation_id: Option<String>) -> R<()> {
    let page = if page == "code" { "code" } else { "chat" }.to_string();
    let conv = conversation_id.unwrap_or_default();
    {
        let s = state.settings.lock().unwrap();
        if s.last_page == page && s.last_conversation == conv {
            return Ok(());
        }
    }
    update_settings(&state, |s| {
        s.last_page = page;
        s.last_conversation = conv;
    })
}

/// The data folder in use (your real one, or a development/test profile's).
#[tauri::command]
fn data_profile(state: State<'_, AppState>) -> Value {
    let dir = state.settings_path.parent().map(|p| p.display().to_string()).unwrap_or_default();
    json!({"data_dir": dir, "profile": profile_name()})
}

/// The user's answer to an agent approval card.
#[tauri::command]
fn agent_decide(call_id: String, allow: bool, always: Option<bool>, text: Option<String>, later: Option<bool>) -> bool {
    agent::answer(&call_id, match (allow, always, text) {
        _ if later == Some(true) => agent::Answer::Later,
        (_, _, Some(t)) => agent::Answer::Text(t),
        (true, Some(true), _) => agent::Answer::Always,
        (true, ..) => agent::Answer::Allow,
        _ => agent::Answer::Deny,
    })
}

/// A message for the reply that is being written. false: that reply is over, so send it normally.
#[tauri::command]
fn tell_agent(state: State<'_, AppState>, gen_id: String, id: String, shown: String, full: String) -> R<bool> {
    if full.chars().count() > MAX_FILE_CHARS {
        return Err("that message is too long to send while Orbem works".into());
    }
    if state.engine.active_gen().as_deref() != Some(gen_id.as_str()) {
        return Ok(false);
    }
    agent::add_note(&gen_id, &id, &shown, &full);
    Ok(true)
}
#[tauri::command]
fn untell_agent(gen_id: String, id: String) -> bool {
    agent::remove_note(&gen_id, &id)
}

// ---- per-folder rules: "always allow", and the check run after the agent changes files ----
pub(crate) fn allow_rules(engine: &Arc<Engine>, dir: &Path) -> Vec<String> {
    let state = engine.app().state::<AppState>();
    let s = state.settings.lock().unwrap();
    s.allow_rules.get(&dir.display().to_string()).cloned().unwrap_or_default()
}
pub(crate) fn add_allow_rule(engine: &Arc<Engine>, dir: &Path, rule: String) {
    let state = engine.app().state::<AppState>();
    let r = update_settings(&state, |s| {
        let rules = s.allow_rules.entry(dir.display().to_string()).or_default();
        if !rules.contains(&rule) {
            rules.push(rule);
        }
    });
    if let Err(e) = r {
        engine.log_line(&format!("[orbem] could not save the rule: {e}"));
    }
}
pub(crate) fn check_command(engine: &Arc<Engine>, dir: &Path) -> Option<String> {
    let state = engine.app().state::<AppState>();
    let s = state.settings.lock().unwrap();
    s.check_commands.get(&dir.display().to_string()).cloned()
}
#[tauri::command]
fn remove_allow_rule(state: State<'_, AppState>, folder: String, rule: String) -> R<()> {
    update_settings(&state, |s| {
        if let Some(r) = s.allow_rules.get_mut(&folder) {
            r.retain(|x| x != &rule);
            if r.is_empty() {
                s.allow_rules.remove(&folder);
            }
        }
    })
}

/// The working folder of a chat, or of a project when the chat doesn't exist yet.
fn chat_folder(state: &AppState, conversation_id: Option<&str>, project_id: Option<&str>) -> R<PathBuf> {
    if let Some(c) = conversation_id {
        return Ok(agent_folder(&state.engine, c).0);
    }
    let p = project_id.map(|p| state.db.lock().unwrap().get_project(p)).transpose()?.flatten();
    p.map(|p| PathBuf::from(p.folder.trim())).filter(|f| f.is_dir())
        .ok_or_else(|| "this chat has no folder yet: send the first message, or pick a project with a folder".into())
}
/// /check: the command run after the agent changes files in this folder. None reads it; "" removes it.
#[tauri::command]
fn project_check(state: State<'_, AppState>, conversation_id: Option<String>, project_id: Option<String>, folder: Option<String>, command: Option<String>) -> R<Value> {
    let dir = match folder {
        Some(f) => f,
        None => chat_folder(&state, conversation_id.as_deref(), project_id.as_deref())?.display().to_string(),
    };
    if let Some(c) = command {
        let c = c.trim().to_string();
        if c.chars().count() > 500 {
            return Err("the check command is too long".into());
        }
        update_settings(&state, |s| {
            if c.is_empty() { s.check_commands.remove(&dir); } else { s.check_commands.insert(dir.clone(), c); }
        })?;
    }
    let s = state.settings.lock().unwrap();
    Ok(json!({"folder": dir, "command": s.check_commands.get(&dir)}))
}

/// @file: the files of the chat's folder, for the picker.
#[tauri::command]
async fn project_files(app: AppHandle, conversation_id: Option<String>, project_id: Option<String>) -> R<Vec<String>> {
    let dir = chat_folder(&app.state::<AppState>(), conversation_id.as_deref(), project_id.as_deref())?;
    tauri::async_runtime::spawn_blocking(move || worktools::walk(&dir, 20_000).into_iter().map(|f| f.1).collect())
        .await.map_err(|e| e.to_string())
}
#[tauri::command]
fn read_project_file(state: State<'_, AppState>, conversation_id: Option<String>, project_id: Option<String>, path: String) -> R<String> {
    let dir = chat_folder(&state, conversation_id.as_deref(), project_id.as_deref())?.canonicalize().map_err(|e| e.to_string())?;
    let p = dir.join(&path).canonicalize().map_err(|_| format!("{path} was not found"))?;
    if !p.starts_with(&dir) {
        return Err(format!("{path} is outside this chat's folder"));
    }
    let bytes = std::fs::read(&p).map_err(|e| format!("{path}: {e}"))?;
    if bytes.iter().take(8000).any(|&b| b == 0) {
        return Err(format!("{path} is not a text file"));
    }
    if bytes.len() > MAX_FILE_CHARS {
        return Err(format!("{path} is too long to attach. Mention its name and Orbem Code reads the parts it needs."));
    }
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

/// The user's Stop button on a background command.
#[tauri::command]
async fn stop_job(id: String) -> bool {
    worktools::stop_job(&id)
}
#[tauri::command]
fn running_jobs() -> Vec<String> {
    worktools::running_jobs()
}

/// Continue from an earlier point in a new chat. A Code chat with a folder of its own gets a copy of its
/// files, so the two chats don't change each other's.
#[tauri::command]
async fn branch_conversation(app: AppHandle, conversation_id: String, message_id: i64) -> R<Value> {
    let state = app.state::<AppState>();
    let ws = workspace(&state);
    let (new, old_dir) = {
        let db = state.db.lock().unwrap();
        let c = db.get_conversation(&conversation_id)?.ok_or("conversation not found")?;
        let shared = match &c.project_id {
            Some(p) => db.get_project(p)?.is_some_and(|p| Path::new(p.folder.trim()).is_dir()),
            None => false,
        };
        let old_dir = if shared { None } else { site::Site::existing(&ws, &conversation_id) };
        (db.branch_conversation(&c, message_id)?, old_dir)
    };
    let mut note = "";
    if let Some(from) = old_dir {
        let to = site::project_folder(&ws, &new.id, &new.title)?;
        let (a, b) = (from.clone(), to.clone());
        let copied = tauri::async_runtime::spawn_blocking(move || -> R<bool> {
            let files = worktools::walk(&a, 5_001);
            let size: u64 = files.iter().filter_map(|f| f.0.metadata().ok()).map(|m| m.len()).sum();
            if files.len() > 5_000 || size > 300_000_000 {
                return Ok(false);
            }
            for (p, rel) in files {
                let t = b.join(rel);
                std::fs::create_dir_all(t.parent().unwrap()).map_err(|e| e.to_string())?;
                std::fs::copy(&p, &t).map_err(|e| format!("{}: {e}", p.display()))?;
            }
            Ok(true)
        }).await.map_err(|e| e.to_string())??;
        if !copied {
            note = "Its files were too many to copy, so the new chat starts with an empty folder.";
        }
        state.db.lock().unwrap().move_paths(&new.id, &from.display().to_string(), &to.display().to_string())?;
    }
    Ok(json!({"conversation": new, "note": note}))
}

/// Settings for one reply. A website reply is several whole files (Granite's bakery site was about
/// 2,600 tokens), so when the chat is building a website it gets room for that: at least 4,096 output
/// tokens and an 8,192-token context, and Low effort's 512-token cap is lifted. Other chats are unchanged.
fn gen_settings(s: &Settings, hist: &[Value], mode: &str) -> Settings {
    let building = hist.first().is_some_and(|m| {
        m["role"] == "system" && m["content"].as_str().is_some_and(|c| c.contains(settings::BUILD_INSTRUCTIONS))
    });
    let s = &s.for_model();
    let mut g = s.clone();
    if s.model_choice == "gguf" && mode == "code" {
        g.gguf_reply_tokens = s.gguf_code_tokens;
        g.gguf_tool_limit = s.gguf_code_tool_limit;
        if s.persist {
            // more rounds, each only after the last one got something done
            g.gguf_code_continuations = agent::PERSIST_ROUNDS;
        }
    }
    if building {
        if g.effort == "low" {
            g.effort = "medium".into();
        }
        g.max_new_tokens = g.max_new_tokens.max(4096);
        g.context_tokens = g.context_tokens.max(g.max_new_tokens + 4096);
    }
    g
}

#[derive(Serialize)]
struct SendResult {
    user_message: Message,
    conversation: Conversation,
    gen_id: Option<String>,
    error: Option<String>,
}

/// Save the user's message (with any attached files), then start streaming the reply
/// (`gen-think` / `gen-token` events, then `gen-done`). If the model can't start, the message is
/// kept and `error` says why.
/// Plugin handling for one message: a leading `/command args` is expanded from the command's .md file;
/// a leading `/skill` or `/agent`, and any selected skill/agent chips, attach that item's instructions.
fn apply_plugins(state: &AppState, content: &str, items: &[String]) -> R<Value> {
    let plugins = state.plugins.lock().unwrap().clone();
    let mut meta = json!({});
    let mut instructions: Vec<Value> = vec![];
    fn instr(item: &plugins::Item) -> R<Value> {
        Ok(json!({"kind": item.kind, "slash": item.slash, "text": plugins::item_body(item)?}))
    }
    if let Some(rest) = content.trim_start().strip_prefix('/') {
        let (name, args) = rest.split_once(char::is_whitespace).unwrap_or((rest, ""));
        if let Some(item) = plugins::find_item(&plugins, name) {
            meta["command"] = json!(item.slash);
            if item.kind == "command" {
                meta["expanded"] = json!(plugins::expand_command(&plugins::item_body(item)?, args));
            } else {
                instructions.push(instr(item)?);
                meta["expanded"] = json!(if args.trim().is_empty() { format!("Use the `{}` {}.", item.slash, item.kind) } else { args.trim().to_string() });
            }
        }
    }
    for slash in items {
        let item = plugins::find_item(&plugins, slash).ok_or_else(|| format!("plugin item not found or disabled: {slash}"))?;
        if item.kind == "command" {
            return Err(format!("/{slash} is a command: type it at the start of your message"));
        }
        if !instructions.iter().any(|i| i["slash"] == json!(item.slash)) {
            instructions.push(instr(item)?);
        }
    }
    if !instructions.is_empty() {
        meta["instructions"] = json!(instructions);
    }
    Ok(meta)
}

#[tauri::command]
fn send_message(
    state: State<'_, AppState>,
    conversation_id: String,
    content: String,
    attachments: Option<Vec<Attachment>>,
    items: Option<Vec<String>>,
    research: Option<bool>,
) -> R<SendResult> {
    let content = content.trim_end().to_string();
    let attachments = attachments.unwrap_or_default();
    let items = items.unwrap_or_default();
    if content.trim().is_empty() && attachments.is_empty() && items.is_empty() {
        return Err("message is empty".into());
    }
    let mut meta = apply_plugins(&state, &content, &items)?;
    {
        let db = state.db.lock().unwrap();
        let edits: Vec<Value> = db.canvases(&conversation_id)?.into_iter().filter(|c| c.user_edited)
            .map(|c| json!({"title": c.title, "content": c.versions.last().and_then(|v| v["content"].as_str()).unwrap_or("")})).collect();
        if !edits.is_empty() {
            meta["canvas_edits"] = json!(edits);
            db.clear_canvas_edits(&conversation_id)?;
        }
    }
    if research == Some(true) {
        if state.settings.lock().unwrap().model_choice != "gguf" {
            return Err("Deep Research needs a llama.cpp model (Qwen, Gemma and the other GGUF models)".into());
        }
        meta["research"] = json!(true);
    }
    if !attachments.is_empty() {
        meta["attachments"] = json!(attachments);
    }
    if attachments.len() > MAX_FILES {
        return Err(format!("at most {MAX_FILES} files per message"));
    }
    if attachments.iter().filter(|a| a.image.is_some()).count() > MAX_IMAGES {
        return Err(format!("at most {MAX_IMAGES} images per message"));
    }
    let mut total = 0;
    for a in &attachments {
        check_image(a)?;
        let n = a.text.chars().count();
        if n > MAX_FILE_CHARS {
            return Err(format!("{} is too large ({n} characters, limit {MAX_FILE_CHARS})", a.name));
        }
        total += n;
    }
    if total > MAX_TOTAL_CHARS {
        return Err(format!("attached files are too large together ({total} characters, limit {MAX_TOTAL_CHARS})"));
    }
    let s = state.settings.lock().unwrap().clone();
    let (user_message, conversation, hist) = {
        let db = state.db.lock().unwrap();
        let conv = db.get_conversation(&conversation_id)?.ok_or("conversation not found")?;
        let first = db.messages(&conversation_id)?.is_empty();
        let m = db.add_message(&conversation_id, "user", &content, &meta)?;
        if first && conv.title == db::DEFAULT_TITLE {
            let basis = if !content.trim().is_empty() {
                content.clone()
            } else if let Some(a) = attachments.first() {
                a.name.clone()
            } else {
                items.first().cloned().unwrap_or_default()
            };
            db.rename_conversation(&conversation_id, &db::title_from(&basis))?;
        }
        let conv = db.get_conversation(&conversation_id)?.unwrap();
        (m, conv, build_history(&db, &conversation_id, &s)?)
    };
    let gs = gen_settings(&s, &hist, &conversation.mode);
    let (gen_id, error) = match state.engine.generate(&conversation_id, hist, &gs) {
        Ok(id) => (Some(id), None),
        Err(e) => (None, Some(e)),
    };
    Ok(SendResult { user_message, conversation, gen_id, error })
}

/// Drop the last reply (if any) and generate a new one for the same history.
#[tauri::command]
fn regenerate(state: State<'_, AppState>, conversation_id: String) -> R<String> {
    let s = state.settings.lock().unwrap().clone();
    let hist = {
        let db = state.db.lock().unwrap();
        let msgs = db.messages(&conversation_id)?;
        if !msgs.iter().any(|m| m.role == "user") {
            return Err("nothing to regenerate".into());
        }
        let st = state.engine.status();
        if st.state != "ready" {
            return Err(format!("the model is not ready ({})", st.state));
        }
        db.delete_trailing_assistant(&conversation_id)?;
        build_history(&db, &conversation_id, &s)?
    };
    let gs = gen_settings(&s, &hist, &conversation_mode(&state.engine, &conversation_id));
    state.engine.generate(&conversation_id, hist, &gs)
}

/// Edit one of your messages: everything after it is removed and a new reply is generated.
#[tauri::command]
fn edit_message(state: State<'_, AppState>, message_id: i64, content: String) -> R<String> {
    let s = state.settings.lock().unwrap().clone();
    let (conv_id, hist) = {
        let db = state.db.lock().unwrap();
        let st = state.engine.status();
        if st.state != "ready" {
            return Err(format!("the model is not ready ({})", st.state));
        }
        let m = db.edit_user_message(message_id, content.trim_end())?;
        (m.conversation_id.clone(), build_history(&db, &m.conversation_id, &s)?)
    };
    let gs = gen_settings(&s, &hist, &conversation_mode(&state.engine, &conv_id));
    state.engine.generate(&conv_id, hist, &gs)
}

#[tauri::command]
fn set_feedback(state: State<'_, AppState>, message_id: i64, value: i64) -> R<()> {
    state.db.lock().unwrap().set_feedback(message_id, value)
}

#[tauri::command]
fn stop_generation(state: State<'_, AppState>) -> R<bool> {
    if let Some(stop) = state.compact_cancel.lock().unwrap().as_ref() {
        stop.store(true, Ordering::SeqCst);
        return Ok(true);
    }
    state.engine.cancel()
}

// ---------- settings & model ----------

#[tauri::command]
fn get_settings(state: State<'_, AppState>) -> Settings {
    state.settings.lock().unwrap().clone()
}

#[derive(Serialize)]
struct SaveResult {
    reloaded: bool,
}

#[tauri::command]
fn save_settings(app: AppHandle, state: State<'_, AppState>, mut settings: Settings) -> R<SaveResult> {
    {
        // the page's copy can be older than a rule the user just allowed during a reply
        let now = state.settings.lock().unwrap();
        settings.mail_accounts = now.mail_accounts.clone();
        settings.allow_rules = now.allow_rules.clone();
        settings.check_commands = now.check_commands.clone();
    }
    settings.validate()?;
    std::fs::create_dir_all(settings.workspace_dir.trim()).map_err(|e| format!("could not create the projects folder: {e}"))?;
    let old = state.settings.lock().unwrap().clone();
    let reload = old.model_key() != settings.model_key();
    let assistant = (old.assistant, &old.assistant_model, old.assistant_on_cpu) != (settings.assistant, &settings.assistant_model, settings.assistant_on_cpu);
    if assistant && settings.assistant && state.engine.active_conversation().is_some() {
        return Err("wait for this reply to finish, because the big model has to make room for the assistant".into());
    }
    if reload && (state.engine.active_conversation().is_some() || state.compact_cancel.lock().unwrap().is_some()) {
        return Err("wait for this reply to finish or press Stop before reloading the model".into());
    }
    background::changed(&app, &old, &settings)?; // first: Windows may refuse to start Orbem by itself
    settings.save(&state.settings_path)?;
    *state.settings.lock().unwrap() = settings.clone();
    if reload {
        let engine = state.engine.clone();
        let settings = settings.clone();
        std::thread::spawn(move || engine.start(&settings));
    }
    assistant::changed(&app, &state.engine, &old, &settings);
    Ok(SaveResult { reloaded: reload })
}

#[tauri::command]
fn model_status(state: State<'_, AppState>) -> ModelStatus {
    state.engine.status()
}

/// What this machine has and what is in use, for Settings → GPU, CPU & RAM.
#[tauri::command]
async fn hardware_info(state: State<'_, AppState>) -> R<Value> {
    let exe = llama::server_exe(&state.settings.lock().unwrap().project_root);
    tauri::async_runtime::spawn_blocking(move || {
        let (total, free) = hardware::ram();
        json!({"gpus": hardware::gpus(&exe), "gpu_used": hardware::gpu_used(), "ram_total_mib": total, "ram_free_mib": free, "threads": hardware::threads()})
    }).await.map_err(|e| e.to_string())
}

// ---------- updates and new models ----------

#[tauri::command]
fn app_version() -> &'static str {
    update::CURRENT
}

#[tauri::command]
async fn check_update() -> R<update::Release> {
    tauri::async_runtime::spawn_blocking(update::check).await.map_err(|e| e.to_string())?
}

#[tauri::command]
async fn install_update() -> R<String> {
    tauri::async_runtime::spawn_blocking(update::install).await.map_err(|e| e.to_string())?
}

/// Closes this copy and opens the new version. On Linux the start script waits for this copy, so the user reopens it.
#[tauri::command]
fn restart_app(app: AppHandle, state: State<'_, AppState>) -> R<()> {
    if state.engine.active_conversation().is_some() || state.compact_cancel.lock().unwrap().is_some() {
        return Err("wait for this reply to finish or press Stop before restarting".into());
    }
    // the new copy waits for this one to end when it sees no open window
    #[cfg(windows)]
    single_instance::release();
    std::env::set_var(background::SHOW, "1");
    if let Some(w) = app.get_window("main") {
        let _ = w.hide();
    }
    app.request_restart();
    Ok(())
}

fn models_folder() -> R<PathBuf> {
    models::model_dirs(&[]).into_iter().next().ok_or_else(|| "no home folder found".to_string())
}

#[tauri::command]
async fn find_models(link: String) -> R<fetch::Found> {
    let folder = models_folder()?;
    tauri::async_runtime::spawn_blocking(move || fetch::find(&link, &folder)).await.map_err(|e| e.to_string())?
}

#[tauri::command]
async fn download_model(app: AppHandle, link: String, name: String) -> R<()> {
    let folder = models_folder()?;
    tauri::async_runtime::spawn_blocking(move || fetch::start(&link, &name, folder, move |p| { let _ = app.emit("model-download", p); }))
        .await.map_err(|e| e.to_string())?
}

#[tauri::command]
fn download_progress() -> Option<fetch::Progress> {
    fetch::progress()
}

#[tauri::command]
fn stop_download() {
    fetch::stop()
}

// ---------- the PC assistant's email and calendar ----------

/// Signs in to try the account, then keeps it. The password goes to Windows' own password store.
#[tauri::command]
async fn mail_add(app: AppHandle, address: String, password: String, servers: Option<mail::Account>) -> R<()> {
    let address = address.trim().to_string();
    let account = match servers {
        Some(s) => mail::Account { address, ..s },
        None => mail::Account::known(&address).ok_or("fill in the mail servers for this address")?,
    };
    if app.state::<AppState>().settings.lock().unwrap().mail_accounts.len() >= 8 {
        return Err("eight accounts are the most Orbem can look after".into());
    }
    let a = account.clone();
    tauri::async_runtime::spawn_blocking(move || mail::connect(&a, &password)).await.map_err(|e| e.to_string())??;
    let st = app.state::<AppState>();
    let mut s = st.settings.lock().unwrap();
    s.mail_accounts.retain(|a| !a.address.eq_ignore_ascii_case(&account.address));
    s.mail_accounts.push(account);
    s.save(&st.settings_path)
}
#[tauri::command]
fn mail_remove(state: State<'_, AppState>, address: String) -> R<()> {
    let mut s = state.settings.lock().unwrap();
    s.mail_accounts.retain(|a| a.address != address);
    mail::forget(&address);
    s.save(&state.settings_path)
}
/// none | off | on: whether Dayflow is here and lets the assistant in.
#[tauri::command]
fn dayflow_state() -> &'static str {
    if !dayflow::installed() { "none" } else if dayflow::allowed() { "on" } else { "off" }
}
/// The two help pages that Settings links to, in the user's own browser.
#[tauri::command]
fn open_help(page: String) -> R<()> {
    let url = match page.as_str() {
        "gmail" => "https://myaccount.google.com/apppasswords",
        "proton" => "https://proton.me/mail/bridge",
        _ => return Err("no such page".into()),
    };
    platform::open_link(url)
}

/// Gives the model's GPU memory and RAM back until it is loaded again.
#[tauri::command]
fn unload_model(state: State<'_, AppState>) -> R<()> {
    if state.engine.active_conversation().is_some() || state.compact_cancel.lock().unwrap().is_some() {
        return Err("wait for this reply to finish or press Stop before unloading the model".into());
    }
    state.engine.stop_process("model unloaded");
    state.engine.emit_status();
    Ok(())
}

#[tauri::command]
fn reload_model(state: State<'_, AppState>) {
    let s = state.settings.lock().unwrap().clone();
    let engine = state.engine.clone();
    std::thread::spawn(move || engine.start(&s));
}

#[tauri::command]
fn render_markdown(text: String) -> String {
    markdown::render(&text)
}

#[tauri::command]
fn code_css() -> String {
    markdown::code_css()
}

// ---------- data controls ----------

#[tauri::command]
fn usage_stats(state: State<'_, AppState>) -> R<Value> {
    state.db.lock().unwrap().usage_stats()
}

#[tauri::command]
fn archive_all(state: State<'_, AppState>) -> R<usize> {
    state.db.lock().unwrap().archive_all()
}

#[tauri::command]
fn delete_all_conversations(state: State<'_, AppState>) -> R<usize> {
    if state.engine.active_conversation().is_some() {
        state.engine.cancel()?;
    }
    let n = state.db.lock().unwrap().delete_all_conversations()?;
    worklog::forget_chat(&worklog_dir(&state), None)?;
    Ok(n)
}

fn worklog_dir(state: &AppState) -> PathBuf {
    state.settings_path.parent().unwrap().join("worklog")
}
/// What Orbem Code finished, by folder (Settings → Finished work).
#[tauri::command]
fn work_logs(state: State<'_, AppState>) -> Vec<worklog::Log> {
    worklog::list(&worklog_dir(&state))
}
#[tauri::command]
fn forget_work(state: State<'_, AppState>, folder: String, id: Option<String>) -> R<()> {
    worklog::forget(&worklog_dir(&state), &folder, id.as_deref())
}

fn safe_file_name(s: &str) -> String {
    let cleaned: String = s
        .chars()
        .map(|c| if c.is_alphanumeric() || " -_.()".contains(c) { c } else { '_' })
        .collect();
    let t = cleaned.trim().trim_matches('.').to_string();
    if t.is_empty() { "chat".into() } else { t.chars().take(80).collect() }
}

fn unique_path(dir: &Path, stem: &str, ext: &str) -> PathBuf {
    let mut p = dir.join(format!("{stem}.{ext}"));
    let mut i = 2;
    while p.exists() {
        p = dir.join(format!("{stem} ({i}).{ext}"));
        i += 1;
    }
    p
}

fn downloads(app: &AppHandle) -> R<PathBuf> {
    app.path().download_dir().map_err(|e| format!("no Downloads folder: {e}"))
}

/// Saves the chat as Markdown in your Downloads folder and returns the file path.
#[tauri::command]
fn export_conversation(app: AppHandle, state: State<'_, AppState>, id: String) -> R<String> {
    let (title, md) = state.db.lock().unwrap().export_markdown(&id)?;
    let path = unique_path(&downloads(&app)?, &safe_file_name(&title), "md");
    std::fs::write(&path, md).map_err(|e| e.to_string())?;
    Ok(path.display().to_string())
}

/// The licence texts of the libraries built into Orbem (made by licenses.py).
#[tauri::command]
fn licenses() -> &'static str {
    include_str!("../licenses.txt")
}

// ---------- the second brain ----------

#[tauri::command]
fn brain_status(state: State<'_, AppState>) -> Value {
    let s = state.settings.lock().unwrap().clone();
    let d = brain::place(&s.brain_dir);
    json!({"folder": d.display().to_string(), "exists": d.is_dir(), "git": d.join(".git").exists(), "note": brain::note()})
}
/// The notes and the links between them, for the brain map.
#[tauri::command]
async fn brain_graph(state: State<'_, AppState>) -> R<Value> {
    let d = brain::folder(&state.settings.lock().unwrap()).ok_or("The second brain is switched off. Turn it on in Settings.")?;
    tauri::async_runtime::spawn_blocking(move || brain::graph(&d)).await.map_err(|e| e.to_string())
}
#[tauri::command]
fn brain_note(state: State<'_, AppState>, note: String) -> R<String> {
    let d = brain::folder(&state.settings.lock().unwrap()).ok_or("the second brain is switched off")?;
    brain::show(&d, &note)
}
/// Make the folder with its first notes, if it isn't there yet.
#[tauri::command]
fn brain_create(state: State<'_, AppState>) -> R<()> {
    let d = brain::place(&state.settings.lock().unwrap().brain_dir);
    if d.is_dir() { Ok(()) } else { brain::create(&d) }
}
#[tauri::command]
async fn brain_backup_now(state: State<'_, AppState>) -> R<String> {
    let d = brain::place(&state.settings.lock().unwrap().brain_dir);
    tauri::async_runtime::spawn_blocking(move || brain::backup_now(&d)).await.map_err(|e| e.to_string())
}
/// Keep a chat in the notes. Returns the note's name.
#[tauri::command]
fn brain_keep_chat(state: State<'_, AppState>, id: String) -> R<String> {
    let d = brain::folder(&state.settings.lock().unwrap()).ok_or("the second brain is switched off")?;
    let (title, md) = state.db.lock().unwrap().export_markdown(&id)?;
    brain::keep_chat(&d, &title, &md)
}

/// Saves every chat, message and project as JSON in your Downloads folder.
#[tauri::command]
fn export_all(app: AppHandle, state: State<'_, AppState>) -> R<String> {
    let data = state.db.lock().unwrap().export_all()?;
    let path = unique_path(&downloads(&app)?, "aicoder-chat-export", "json");
    std::fs::write(&path, serde_json::to_string_pretty(&data).unwrap()).map_err(|e| e.to_string())?;
    Ok(path.display().to_string())
}

/// Show an exported file in File Explorer (only files in Downloads or the app's data folder).
#[tauri::command]
fn reveal_path(app: AppHandle, path: String) -> R<()> {
    let p = PathBuf::from(&path);
    let allowed = [downloads(&app)?, app.path().app_data_dir().map_err(|e| e.to_string())?];
    if !p.exists() || !allowed.iter().any(|d| p.starts_with(d)) {
        return Err("can only show files this app exported".into());
    }
    let mut c = platform::open_folder();
    if cfg!(windows) {
        c.arg(format!("/select,{}", p.display()));
    } else {
        c.arg(p.parent().unwrap_or(&p));
    }
    c.spawn()
        .map_err(|e| e.to_string())?;
    Ok(())
}

// ---------- plugins ----------

#[tauri::command]
fn list_plugins(state: State<'_, AppState>) -> Vec<Plugin> {
    rescan_plugins(&state)
}

fn update_settings(state: &AppState, f: impl FnOnce(&mut Settings)) -> R<()> {
    let mut s = state.settings.lock().unwrap().clone();
    f(&mut s);
    s.validate()?;
    s.save(&state.settings_path)?;
    *state.settings.lock().unwrap() = s;
    Ok(())
}

#[tauri::command]
fn set_plugin_enabled(state: State<'_, AppState>, id: String, enabled: bool) -> R<Vec<Plugin>> {
    update_settings(&state, |s| {
        s.enabled_plugins.retain(|p| p != &id);
        if enabled {
            s.enabled_plugins.push(id.clone());
        }
    })?;
    Ok(rescan_plugins(&state))
}

/// Add a folder to look for plugins in (a plugin folder, or a folder of plugins). Opens a folder
/// picker when no path is given. Plugins found there are enabled right away.
#[tauri::command]
async fn add_plugin_dir(app: AppHandle, path: Option<String>) -> R<Vec<Plugin>> {
    let dir = match path {
        Some(p) => p,
        None => match pick(&app, "Choose a plugin folder") {
            Some(p) => p,
            None => return Err("cancelled".into()),
        },
    };
    if !Path::new(&dir).is_dir() {
        return Err(format!("folder not found: {dir}"));
    }
    let state = app.state::<AppState>();
    let found = plugins::discover(None, Path::new(&dir), &[], &[]);
    if found.is_empty() {
        return Err("no plugins there: a plugin folder contains .claude-plugin/plugin.json".into());
    }
    update_settings(&state, |s| {
        if !s.plugin_dirs.contains(&dir) {
            s.plugin_dirs.push(dir.clone());
        }
        for p in &found {
            if !s.enabled_plugins.contains(&p.id) {
                s.enabled_plugins.push(p.id.clone());
            }
        }
    })?;
    Ok(rescan_plugins(&state))
}

#[tauri::command]
fn remove_plugin_dir(state: State<'_, AppState>, path: String) -> R<Vec<Plugin>> {
    update_settings(&state, |s| {
        s.plugin_dirs.retain(|d| d != &path);
        s.enabled_plugins.retain(|p| !Path::new(p).starts_with(&path));
    })?;
    Ok(rescan_plugins(&state))
}

fn pick(app: &AppHandle, title: &str) -> Option<String> {
    use tauri_plugin_dialog::DialogExt;
    app.dialog().file().set_title(title).blocking_pick_folder().map(|p| p.to_string())
}

/// Native folder picker (used for project folders).
#[tauri::command]
async fn pick_folder(app: AppHandle, title: Option<String>) -> Option<String> {
    pick(&app, title.as_deref().unwrap_or("Choose a folder"))
}

// ---------- terminal ----------

fn term_tab(state: &AppState, tab: Option<u32>) -> R<Arc<Terminal>> {
    let tab = tab.unwrap_or(1);
    state.terminals.lock().unwrap().get(&tab).cloned().ok_or_else(|| format!("terminal tab {tab} is closed"))
}

#[tauri::command]
fn terminal_run(state: State<'_, AppState>, command: String, tab: Option<u32>) -> R<u64> {
    let shell = state.settings.lock().unwrap().terminal_shell.clone();
    term_tab(&state, tab)?.run(&command, &shell)
}

#[tauri::command]
fn terminal_kill(state: State<'_, AppState>, tab: Option<u32>) -> R<bool> {
    term_tab(&state, tab)?.kill()
}

/// Bring a terminal nobody used yet to the chat's folder, and say where the terminal is.
#[tauri::command]
fn terminal_here(state: State<'_, AppState>, tab: Option<u32>, conversation_id: Option<String>, project_id: Option<String>) -> R<String> {
    let t = term_tab(&state, tab)?;
    let chosen = state.settings.lock().unwrap().terminal_start.clone();
    if !t.used() {
        let chat = chat_folder(&state, conversation_id.as_deref(), project_id.as_deref()).ok();
        if let Some(dir) = terminal::home_for(t.used(), &chosen, chat, &state.term_start) {
            t.set_cwd(&dir);
        }
    }
    Ok(t.cwd())
}

/// A new terminal tab (its own session). It goes to the chat's folder when it's shown (terminal_here).
#[tauri::command]
fn terminal_new_tab(app: AppHandle, state: State<'_, AppState>) -> u32 {
    let mut tabs = state.terminals.lock().unwrap();
    let id = tabs.keys().max().copied().unwrap_or(0) + 1;
    tabs.insert(id, Terminal::new(app, state.term_start.clone(), id));
    id
}

/// Close a tab (stopping its command). Tab 1 stays.
#[tauri::command]
fn terminal_close_tab(state: State<'_, AppState>, tab: u32) -> R<()> {
    if tab == 1 {
        return Err("the first terminal tab can't be closed".into());
    }
    if let Some(t) = state.terminals.lock().unwrap().remove(&tab) {
        let _ = t.kill();
    }
    Ok(())
}

// ---------- browser ----------
// All async: Tauri runs sync commands on the main thread, and creating or driving a webview from
// there deadlocks on Windows (the webview work is itself dispatched to the main thread).

#[tauri::command]
async fn browser_open(app: AppHandle, url: String, x: f64, y: f64, w: f64, h: f64, tab: Option<u32>) -> R<String> {
    let engine = app.state::<AppState>().settings.lock().unwrap().search_engine.clone();
    browser::open(&app, tab.unwrap_or(1), &url, &engine, x, y, w, h)
}

// ---------- plugin catalog & personal skills ----------

#[tauri::command]
fn plugin_catalog(state: State<'_, AppState>) -> Vec<plugins::CatalogEntry> {
    let found = rescan_plugins(&state);
    plugins::catalog(claude_home().as_deref(), &found)
}

#[tauri::command]
fn create_skill(state: State<'_, AppState>, name: String, description: String, instructions: String) -> R<Vec<Plugin>> {
    let root = plugins::write_personal_skill(&state.plugins_dir, &name, &description, &instructions)?;
    let id = root.display().to_string();
    update_settings(&state, |s| {
        if !s.enabled_plugins.contains(&id) {
            s.enabled_plugins.push(id.clone());
        }
    })?;
    Ok(rescan_plugins(&state))
}

#[tauri::command]
fn delete_skill(state: State<'_, AppState>, name: String) -> R<Vec<Plugin>> {
    plugins::delete_personal_skill(&state.plugins_dir, &name)?;
    Ok(rescan_plugins(&state))
}

/// The text of a plugin item (for the details view).
#[tauri::command]
fn plugin_item_text(state: State<'_, AppState>, slash: String) -> R<String> {
    let all = state.plugins.lock().unwrap().clone();
    let item = all.iter().flat_map(|p| p.items.iter()).find(|i| i.slash == slash).ok_or("not found")?;
    plugins::item_body(item)
}

// ---------- git / code review ----------

#[tauri::command]
async fn git_status(folder: String) -> git::RepoStatus {
    tauri::async_runtime::spawn_blocking(move || git::status(&folder)).await.unwrap_or_else(|e| git::RepoStatus {
        is_repo: false, root: String::new(), branch: String::new(), files: vec![], error: Some(e.to_string()),
    })
}

#[tauri::command]
async fn git_diff(folder: String, scope: String) -> R<String> {
    tauri::async_runtime::spawn_blocking(move || git::diff(&folder, &scope)).await.map_err(|e| e.to_string())?
}

// ---------- import, storage, attention ----------

/// Save text to a file the user picks (canvas → Download).
#[tauri::command]
async fn save_text_file(app: AppHandle, name: String, content: String) -> R<String> {
    use tauri_plugin_dialog::DialogExt;
    let picked = app.dialog().file().set_title("Save canvas").set_file_name(&name).blocking_save_file();
    let Some(path) = picked else { return Err("cancelled".into()) };
    let p = path.to_string();
    std::fs::write(&p, content).map_err(|e| format!("could not save: {e}"))?;
    Ok(p)
}

/// Pick an aicoder export (.json) and add its chats; existing chats are kept.
#[tauri::command]
async fn import_data(app: AppHandle) -> R<Value> {
    use tauri_plugin_dialog::DialogExt;
    let picked = app.dialog().file().set_title("Import Orbem chats").add_filter("Orbem export", &["json"]).blocking_pick_file();
    let Some(path) = picked else { return Err("cancelled".into()) };
    let text = std::fs::read_to_string(path.to_string()).map_err(|e| format!("can't read the file: {e}"))?;
    let data: Value = serde_json::from_str(&text).map_err(|_| "that file isn't an Orbem export".to_string())?;
    if data.get("conversations").is_none() {
        return Err("that file isn't an Orbem export".into());
    }
    let (c, m, p) = app.state::<AppState>().db.lock().unwrap().import_all(&data)?;
    Ok(json!({"conversations": c, "messages": m, "projects": p}))
}

fn dir_size(p: &Path) -> u64 {
    match std::fs::symlink_metadata(p) {
        Ok(m) if m.is_file() => m.len(),
        Ok(m) if m.is_dir() => std::fs::read_dir(p).map(|rd| rd.filter_map(|e| e.ok()).map(|e| dir_size(&e.path())).sum()).unwrap_or(0),
        _ => 0,
    }
}

#[tauri::command]
async fn storage_info(app: AppHandle) -> Value {
    let state = app.state::<AppState>();
    let s = state.settings.lock().unwrap().clone();
    let db = state.db_path.clone();
    let data = app.path().app_data_dir().unwrap_or_default();
    let log = PathBuf::from(state.engine.status().log_path);
    let model = PathBuf::from(&s.model_path);
    let adapter = PathBuf::from(&s.adapter_path);
    tauri::async_runtime::spawn_blocking(move || {
        let wal = |ext: &str| dir_size(&db.with_extension(ext));
        json!({
            "chats": dir_size(&db) + wal("db-wal") + wal("db-shm"),
            "log": dir_size(&log),
            "plugins": dir_size(&data.join("plugins")),
            "app_data": dir_size(&data),
            "model": dir_size(&model),
            "adapter": if s.use_adapter { dir_size(&adapter) } else { 0 },
            "data_dir": data.display().to_string(),
        })
    })
    .await
    .unwrap_or(Value::Null)
}

#[tauri::command]
fn clear_log(state: State<'_, AppState>) -> R<()> {
    let p = state.engine.status().log_path;
    std::fs::write(&p, "").map_err(|e| e.to_string())
}

/// Windows 11 window material behind the (transparent) page: Acrylic lets the desktop and other
/// windows show through, blurred; Mica tints with the wallpaper; solid turns effects off.
fn apply_backdrop(app: &AppHandle, kind: &str) {
    let Some(w) = app.get_webview_window("main") else { return };
    let effects = match kind {
        "acrylic" | "mica" => serde_json::from_value::<tauri::utils::config::WindowEffectsConfig>(json!({ "effects": [kind] })).ok(),
        _ => None,
    };
    let _ = w.set_effects(effects);
}

#[tauri::command]
async fn set_backdrop(app: AppHandle, kind: String) {
    apply_backdrop(&app, &kind);
}

/// Flash the taskbar button (used when a reply finishes while the window isn't focused).
#[tauri::command]
async fn request_attention(app: AppHandle) {
    if let Some(w) = app.get_window("main") {
        let _ = w.request_user_attention(Some(tauri::UserAttentionType::Informational));
    }
}

#[tauri::command]
async fn browser_bounds(app: AppHandle, x: f64, y: f64, w: f64, h: f64, tab: Option<u32>) -> R<()> {
    browser::set_bounds(&app, tab.unwrap_or(1), x, y, w, h)
}

#[tauri::command]
async fn browser_visible(app: AppHandle, visible: bool, tab: Option<u32>) -> R<()> {
    browser::show_only(&app, visible.then(|| tab.unwrap_or(1)))
}

#[tauri::command]
async fn browser_nav(app: AppHandle, action: String, tab: Option<u32>) -> R<()> {
    browser::nav(&app, tab.unwrap_or(1), &action)
}

#[tauri::command]
async fn browser_url(app: AppHandle, tab: Option<u32>) -> Option<String> {
    browser::current_url(&app, tab.unwrap_or(1))
}

#[tauri::command]
async fn browser_close(app: AppHandle, tab: Option<u32>) -> R<()> {
    browser::close(&app, tab)
}

/// Text of a web page, to attach to a message (fetched without your browser cookies).
#[tauri::command]
async fn fetch_page(url: String) -> R<Attachment> {
    let (title, text) = tauri::async_runtime::spawn_blocking(move || browser::fetch_text(&url))
        .await
        .map_err(|e| e.to_string())??;
    let name: String = format!("{}.txt", safe_file_name(&title)).chars().take(90).collect();
    Ok(Attachment { name, text, image: None })
}

// ---------- models ----------

/// Every model the app can switch to, found on disk.
#[tauri::command]
fn list_models(state: State<'_, AppState>) -> Vec<models::ModelEntry> {
    let s = state.settings.lock().unwrap().clone();
    let adapter = Path::new(s.adapter_path.trim());
    let name = match adapter.file_name().and_then(|n| n.to_str()) {
        Some("adapter") => adapter.parent().and_then(|p| p.file_name()).and_then(|n| n.to_str()).unwrap_or("adapter"),
        Some(n) => n,
        None => "adapter",
    };
    models::list_with(Path::new(&s.project_root), name, &models::model_dirs(&s.model_dirs))
}

// ---------- live website preview ----------

/// A chat in a project whose folder is inside the projects folder builds into that folder.
fn project_site_folder(state: &AppState, conversation_id: &str) -> Option<PathBuf> {
    let db = state.db.lock().unwrap();
    let conv = db.get_conversation(conversation_id).ok()??;
    let folder = db.get_project(conv.project_id.as_deref()?).ok()??.folder;
    let ws = workspace(state).canonicalize().ok()?;
    let f = PathBuf::from(folder.trim());
    f.canonicalize().ok().filter(|c| c.starts_with(&ws) && *c != ws).map(|_| f)
}

#[tauri::command]
fn site_open(state: State<'_, AppState>, conversation_id: String, hint: String) -> R<site::SiteInfo> {
    match project_site_folder(&state, &conversation_id) {
        Some(f) => state.site.open_at(f),
        None => state.site.open(&workspace(&state), &conversation_id, &hint),
    }
}

/// Open a folder inside the projects folder in Explorer.
#[tauri::command]
fn open_folder(state: State<'_, AppState>, path: String) -> R<()> {
    let ws = workspace(&state);
    let _ = std::fs::create_dir_all(&ws);
    let ws = ws.canonicalize().map_err(|e| e.to_string())?;
    let p = PathBuf::from(path.trim()).canonicalize().map_err(|_| format!("folder not found: {path}"))?;
    let notes = brain::place(&state.settings.lock().unwrap().brain_dir).canonicalize().ok();
    if !(p.starts_with(&ws) || notes.as_ref() == Some(&p)) || !p.is_dir() {
        return Err("can only open folders in the projects folder".into());
    }
    platform::open_folder().arg(path.trim()).spawn().map_err(|e| e.to_string())?;
    Ok(())
}

#[tauri::command]
fn site_write(state: State<'_, AppState>, folder: String, files: Vec<site::SiteFile>) -> R<Vec<String>> {
    state.site.write(&workspace(&state), &folder, &files)
}

/// Whether this chat already has a website folder (nothing is created).
#[tauri::command]
fn site_exists(state: State<'_, AppState>, conversation_id: String) -> bool {
    site::Site::existing(&workspace(&state), &conversation_id).is_some() || project_site_folder(&state, &conversation_id).is_some()
}

#[tauri::command]
fn app_paths(state: State<'_, AppState>) -> Value {
    json!({
        "database": state.db_path.display().to_string(),
        "settings": state.settings_path.display().to_string(),
        "log": state.engine.status().log_path,
        "plugins": state.plugins_dir.display().to_string(),
        "workspace": workspace(&state).display().to_string(),
    })
}

/// The data profile this run uses: ORBEM_PROFILE=<name>, or "dev" for a development build; None for the
/// real app. A profile gets its own data folder, projects folder and browser-data folder.
fn profile_name() -> Option<String> {
    std::env::var("ORBEM_PROFILE").ok()
        .map(|p| p.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-').collect::<String>())
        .filter(|p| !p.is_empty())
        .or_else(|| cfg!(debug_assertions).then(|| "dev".to_string()))
}

/// One Orbem per profile. Opening Orbem again while it is already open brings the open window to the
/// front instead of starting a second copy (which would share its browser data and load a second model
/// onto the GPU). If the open copy is just closing, this waits for it to finish first.
#[cfg(windows)]
mod single_instance {
    use std::ffi::c_void;
    type Handle = *mut c_void;
    #[link(name = "kernel32")]
    extern "system" {
        fn CreateMutexW(attrs: *const c_void, initial_owner: i32, name: *const u16) -> Handle;
        fn GetLastError() -> u32;
        fn WaitForSingleObject(h: Handle, ms: u32) -> u32;
        fn CreateEventW(attrs: *const c_void, manual: i32, set: i32, name: *const u16) -> Handle;
        fn OpenEventW(access: u32, inherit: i32, name: *const u16) -> Handle;
        fn SetEvent(h: Handle) -> i32;
    }
    #[link(name = "kernel32")]
    extern "system" {
        fn OpenProcess(access: u32, inherit: i32, pid: u32) -> Handle;
        fn QueryFullProcessImageNameW(h: Handle, flags: u32, name: *mut u16, size: *mut u32) -> i32;
        fn CloseHandle(h: Handle) -> i32;
    }
    #[link(name = "user32")]
    extern "system" {
        fn EnumWindows(cb: extern "system" fn(Handle, isize) -> i32, lp: isize) -> i32;
        fn GetWindowTextW(h: Handle, buf: *mut u16, n: i32) -> i32;
        fn GetWindowThreadProcessId(h: Handle, pid: *mut u32) -> u32;
        fn IsWindowVisible(h: Handle) -> i32;
        fn MessageBoxW(h: Handle, text: *const u16, caption: *const u16, kind: u32) -> i32;
        fn ShowWindow(h: Handle, cmd: i32) -> i32;
        fn IsIconic(h: Handle) -> i32;
        fn SetForegroundWindow(h: Handle) -> i32;
        fn AllowSetForegroundWindow(pid: u32) -> i32;
    }
    /// While Orbem runs, also without a window, another start asks it through this event to show itself.
    static SHOW: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0);
    fn show_name(profile: Option<&str>) -> Vec<u16> {
        wide(&format!("Local\\Orbem-show-{}", profile.unwrap_or("main")))
    }
    pub fn listen(profile: Option<&str>, show: impl Fn() + Send + 'static) {
        use std::sync::atomic::Ordering::SeqCst;
        let h = unsafe { CreateEventW(std::ptr::null(), 0, 0, show_name(profile).as_ptr()) } as isize;
        if h == 0 {
            return;
        }
        SHOW.store(h, SeqCst);
        std::thread::spawn(move || while SHOW.load(SeqCst) == h {
            if unsafe { WaitForSingleObject(h as Handle, 500) } == 0 {
                show();
            }
        });
    }
    /// This copy is ending: a new one has to wait for that and then start by itself.
    pub fn release() {
        let h = SHOW.swap(0, std::sync::atomic::Ordering::SeqCst);
        if h != 0 {
            unsafe { CloseHandle(h as Handle) };
        }
    }
    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }
    /// The program file of a process (e.g. C:\…\orbem.exe).
    fn exe_of(pid: u32) -> Option<String> {
        unsafe {
            let h = OpenProcess(0x1000, 0, pid); // PROCESS_QUERY_LIMITED_INFORMATION
            if h.is_null() {
                return None;
            }
            let mut buf = [0u16; 1024];
            let mut n = buf.len() as u32;
            let ok = QueryFullProcessImageNameW(h, 0, buf.as_mut_ptr(), &mut n) != 0;
            CloseHandle(h);
            ok.then(|| String::from_utf16_lossy(&buf[..n as usize]))
        }
    }
    struct Search {
        title: String,
        me: u32,
        found: Handle,
    }
    extern "system" fn each(h: Handle, lp: isize) -> i32 {
        let s = unsafe { &mut *(lp as *mut Search) };
        let mut buf = [0u16; 128];
        let n = unsafe { GetWindowTextW(h, buf.as_mut_ptr(), buf.len() as i32) };
        if n <= 0 || String::from_utf16_lossy(&buf[..n as usize]) != s.title {
            return 1;
        }
        let mut pid = 0u32;
        unsafe { GetWindowThreadProcessId(h, &mut pid) };
        // only a window of another Orbem process (same program file name), never some other app titled "Orbem"
        let mine = exe_of(pid).is_some_and(|e| {
            let f = e.rsplit('\\').next().unwrap_or("").to_ascii_lowercase();
            f.starts_with("orbem") && f.ends_with(".exe")
        });
        if pid != s.me && mine && unsafe { IsWindowVisible(h) } != 0 {
            s.found = h;
            return 0;
        }
        1
    }
    /// The open Orbem's main window for this profile, if any.
    fn orbem_window(title: &str) -> Handle {
        let mut s = Search { title: title.to_string(), me: std::process::id(), found: std::ptr::null_mut() };
        unsafe { EnumWindows(each, &mut s as *mut Search as isize) };
        s.found
    }
    /// true when this process may run; false when it handed over to an open window and should exit
    pub fn claim(profile: Option<&str>, title: &str) -> bool {
        let name = wide(&format!("Local\\Orbem-single-instance-{}", profile.unwrap_or("main")));
        unsafe {
            let h = CreateMutexW(std::ptr::null(), 1, name.as_ptr());
            if h.is_null() || GetLastError() != 183 {
                return true; // first copy (or the mutex is unavailable: just run); the handle lives until exit
            }
            let ask = OpenEventW(2, 0, show_name(profile).as_ptr()); // EVENT_MODIFY_STATE
            if !ask.is_null() {
                AllowSetForegroundWindow(u32::MAX);
                let asked = SetEvent(ask) != 0;
                CloseHandle(ask);
                if asked {
                    return false;
                }
            }
            let win = orbem_window(title);
            if !win.is_null() {
                ShowWindow(win, if IsIconic(win) != 0 { 9 } else { 5 }); // SW_RESTORE / SW_SHOW
                SetForegroundWindow(win);
                return false;
            }
            // the other copy has no window: it is closing. Wait for it to finish (up to 45 s) before starting:
            // starting next to a closing Orbem shares its dying browser engine and opens a broken window
            if WaitForSingleObject(h, 45_000) == 0x102 {
                MessageBoxW(std::ptr::null_mut(), wide("Orbem is still closing. Wait a few seconds, then open it again.").as_ptr(),
                    wide("Orbem").as_ptr(), 0x40);
                return false;
            }
            true
        }
    }
}

fn main() {
    let profile = profile_name();
    #[cfg(windows)]
    {
        let title = match &profile { Some(p) => format!("Orbem ({p})"), None => "Orbem".to_string() };
        if !single_instance::claim(profile.as_deref(), &title) {
            return;
        }
    }
    // a profile also gets its own WebView2 browser-data folder: a test or development copy never shares
    // (and so can never break) the browser data of the real Orbem
    if let (Some(p), Some(local)) = (&profile, std::env::var_os("LOCALAPPDATA")) {
        if std::env::var_os("WEBVIEW2_USER_DATA_FOLDER").is_none() {
            std::env::set_var("WEBVIEW2_USER_DATA_FOLDER", PathBuf::from(local).join(format!("com.aicoder.chat-{p}")));
        }
    }
    let app = tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .setup(|app| {
            // Your data lives in %APPDATA%\com.aicoder.chat. A development build (cargo run) or a run with
            // ORBEM_PROFILE=<name> uses its own folder and projects folder instead, so working on Orbem
            // never touches your real chats, account and projects.
            let mut data_dir = app.path().app_data_dir().expect("no app data folder");
            let profile = profile_name();
            if let Some(p) = &profile {
                let name = format!("{}-{p}", data_dir.file_name().and_then(|n| n.to_str()).unwrap_or("orbem"));
                data_dir = data_dir.with_file_name(name);
            }
            std::fs::create_dir_all(&data_dir)?;
            let settings_path = data_dir.join("settings.json");
            let db_path = data_dir.join("chats.db");
            let first_run = !settings_path.exists();
            let mut settings = Settings::load(&settings_path);
            // first start of this version: reopen where you left off (this used to default to a new chat,
            // which made work on the other page look lost after a restart)
            if !first_run && !std::fs::read_to_string(&settings_path).unwrap_or_default().contains("\"last_page\"") {
                settings.open_at_start = "last".into();
            }
            if let (Some(p), true) = (&profile, first_run) {
                let ws = settings::default_workspace();
                settings.workspace_dir = ws.with_file_name(format!("Orbem Projects ({p})")).display().to_string();
            }
            if let (Some(p), Some(w)) = (&profile, app.get_webview_window("main")) {
                let _ = w.set_title(&format!("Orbem ({p})"));
            }
            let _ = settings.save(&settings_path); // writes new fields with their defaults
            let db = Db::open(&db_path).map_err(|e| Box::<dyn std::error::Error>::from(e))?;
            let engine = Engine::new(app.handle().clone(), data_dir.join("inference.log"));
            let plugins_dir = data_dir.join("plugins");
            std::fs::create_dir_all(&plugins_dir)?;
            // the AI's projects folder (Documentsicoder Projects)
            let _ = std::fs::create_dir_all(settings.workspace_dir.trim());
            let term_start = Some(PathBuf::from(settings.terminal_start.trim())).filter(|p| !p.as_os_str().is_empty() && p.is_dir())
                .or_else(|| Some(PathBuf::from(settings.workspace_dir.trim())).filter(|p| !p.as_os_str().is_empty() && p.is_dir()))
                .or_else(|| Some(PathBuf::from(&settings.project_root)).filter(|p| p.is_dir()))
                .or_else(|| crate::platform::home().map(PathBuf::from))
                .unwrap_or_else(|| PathBuf::from("C:\\"));
            let state = AppState {
                db: Mutex::new(db),
                settings: Mutex::new(settings.clone()),
                settings_path,
                db_path,
                engine: engine.clone(),
                compact_cancel: Mutex::new(None),
                terminals: Mutex::new([(1, Terminal::new(app.handle().clone(), term_start.clone(), 1))].into_iter().collect()),
                term_start,
                plugins: Mutex::new(vec![]),
                plugins_dir,
                site: site::Site::new(),
            };
            rescan_plugins(&state);
            apply_backdrop(app.handle(), &settings.backdrop);
            app.manage(state);
            brain::watch(app.handle().clone());
            let handle = app.handle().clone();
            #[cfg(windows)]
            {
                let handle = handle.clone();
                single_instance::listen(profile.as_deref(), move || background::show_main(&handle));
            }
            background::start(&handle, &settings);
            std::thread::spawn(move || {
                assistant::at_start(&handle, &settings); // first, so the big model takes the room that is left
                if !settings.lazy_model && !background::quiet_start() {
                    engine.start(&settings);
                }
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            list_conversations,
            create_conversation,
            rename_conversation,
            set_pinned,
            set_archived,
            move_to_project,
            delete_conversation,
            get_messages,
            search,
            list_projects,
            create_project,
            update_project,
            delete_project,
            send_message,
            regenerate,
            edit_message,
            set_feedback,
            stop_generation,
            get_settings,
            save_settings,
            model_status,
            reload_model,
            hardware_info,
            unload_model,
            app_version,
            check_update,
            install_update,
            restart_app,
            find_models,
            download_model,
            download_progress,
            stop_download,
            render_markdown,
            code_css,
            usage_stats,
            archive_all,
            delete_all_conversations,
            work_logs,
            forget_work,
            export_conversation,
            export_all,
            reveal_path,
            app_paths,
            list_plugins,
            set_plugin_enabled,
            add_plugin_dir,
            remove_plugin_dir,
            pick_folder,
            terminal_run,
            terminal_kill,
            terminal_here,
            terminal_new_tab,
            terminal_close_tab,
            browser_open,
            browser_bounds,
            browser_visible,
            browser_nav,
            browser_url,
            browser_close,
            fetch_page,
            list_assistants,
            save_assistant,
            delete_assistant,
            plugin_catalog,
            create_skill,
            delete_skill,
            plugin_item_text,
            git_status,
            git_diff,
            import_data,
            storage_info,
            clear_log,
            request_attention,
            set_backdrop,
            site_open,
            site_write,
            site_exists,
            open_folder,
            list_models,
            agent_decide,
            tell_agent,
            untell_agent,
            remove_allow_rule,
            project_check,
            project_files,
            read_project_file,
            stop_job,
            running_jobs,
            branch_conversation,
            start_dictation,
            remember_place,
            data_profile,
            compact_conversation,
            checkpoint_files,
            undo_checkpoint,
            list_memories,
            extract_pdf,
            list_canvases,
            voice_available,
            voice_setup,
            voice_setup_stop,
            voice_rest,
            transcribe,
            synthesize,
            ensure_companion,
            image_data,
            generate_image,
            mcp_status,
            save_mcp_servers,
            import_claude_desktop_mcp,
            save_text_file,
            save_canvas_edit,
            add_document,
            add_memory,
            delete_memory,
            clear_memories,
            licenses,
            brain_status,
            brain_create,
            brain_graph,
            brain_note,
            brain_backup_now,
            brain_keep_chat,
            assistant::assistant_status,
            assistant::assistant_toggle,
            assistant::assistant_call,
            assistant::assistant_open,
            assistant::assistant_wake_state,
            assistant::assistant_hide,
            assistant::assistant_size,
            assistant::assistant_new,
            assistant::assistant_stop,
            assistant::assistant_ask,
            assistant::assistant_resume,
            mail_add,
            mail_remove,
            dayflow_state,
            open_help,
        ])
        .build(tauri::generate_context!())
        .expect("error while building the app");

    app.run(|handle, event| {
        if let tauri::RunEvent::WindowEvent { label, event: tauri::WindowEvent::CloseRequested { api, .. }, .. } = &event {
            if label == "main" && background::keep_running(handle) {
                api.prevent_close();
            }
        }
        // safety net: once the main window is gone, never linger as a windowless process
        if let tauri::RunEvent::WindowEvent { label, event: tauri::WindowEvent::Destroyed, .. } = &event {
            if label == "main" {
                #[cfg(windows)]
                single_instance::release();
                if let Some(bar) = handle.get_webview_window("pcbar") {
                    let _ = bar.close(); // or the app would stay open for it
                }
                if let Some(bar) = handle.get_webview_window("assist") {
                    let _ = bar.close();
                }
                std::thread::spawn(|| {
                    std::thread::sleep(std::time::Duration::from_secs(12));
                    std::process::exit(0);
                });
            }
        }
        if let tauri::RunEvent::Exit = event {
            #[cfg(windows)]
            single_instance::release();
            // release the GPU: shut the inference process down with the app; stop any terminal command
            let st = handle.state::<AppState>();
            for t in st.terminals.lock().unwrap().values() {
                let _ = t.kill();
            }
            assistant::stop();
            st.engine.stop_process("app closed");
            docs::stop_embedder();
            voice::stop_setup();
            voice::rest();
            mcp::stop_all();
            worktools::stop_all_jobs();
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn code_budgets_are_separate_from_chat_and_context() {
        let s = Settings { model_choice:"gguf".into(), ..Default::default() };
        let code = gen_settings(&s, &[], "code");
        let chat = gen_settings(&s, &[], "chat");
        assert_eq!((code.gguf_reply_tokens, code.gguf_tool_limit), (8192, 32));
        assert_eq!((chat.gguf_reply_tokens, chat.gguf_tool_limit), (4096, 16));
        assert_eq!(chat.model_key(), code.model_key());
    }

    #[test]
    fn mid_task_summary_replays_request_and_post_summary_work_once() {
        let db = Db::open_in_memory().unwrap();
        let c = db.create_conversation(None, None).unwrap();
        let s = Settings { model_choice:"gguf".into(), ..Default::default() };
        let summary = "## Pinned\n- Never remove input.\n\n## Progress\nFirst file written.";
        db.add_message(&c.id, "user", "old topic", &json!({})).unwrap();
        db.add_message(&c.id, "user", "finish the build", &json!({})).unwrap();
        let before = "first step 🦀";
        let text = format!("{before}test now. done.");
        let m = db.add_message(&c.id, "assistant", &text, &json!({
            "mid_summary":{"bytes":before.len(),"tools":1,"text":summary},
            "tools":[
                {"id":"old","name":"write_file","args":{},"result":"old blob","offset":0},
                {"id":"new","name":"run_command","args":{},"result":"test passed","offset":before.encode_utf16().count()+9}
            ]
        })).unwrap();
        db.add_message(&c.id, "user", "and next?", &json!({})).unwrap();
        let h = build_history(&db, &c.id, &s).unwrap();
        assert!(h[0]["content"].as_str().unwrap().contains(summary));
        assert_eq!(h[1]["content"], "finish the build");
        assert_eq!(h[2]["content"], "test now.");
        assert_eq!(h[3]["content"], "test passed");
        assert_eq!(h[4]["content"], " done.");
        assert_eq!(h[5]["content"], "and next?");
        assert!(!json!(h).to_string().contains("old blob"));
        assert_eq!(db.get_message(m.id).unwrap().unwrap().content, text);
    }

    #[test]
    fn replay_keeps_messages_sent_during_the_work() {
        let tools = [json!({"id": "1", "name": "read_file", "args": {"path": "a"}, "result": "A", "parent": null, "offset": 5}),
            json!({"id": "note_x", "name": "user_note", "args": {"text": "use tabs"}, "result": "use tabs", "parent": null, "offset": 5}),
            json!({"id": "2", "name": "read_file", "args": {"path": "b"}, "result": "B", "parent": null, "offset": 9})];
        let out = replay_agent_steps("Look.Sure.Done", &tools);
        assert_eq!(out.iter().map(|m| m["role"].as_str().unwrap()).collect::<Vec<_>>(), ["assistant", "tool", "user", "assistant", "tool", "assistant"]);
        assert!(out[2]["content"].as_str().unwrap().contains("use tabs") && out[2]["tool_calls"].is_null());
        assert_eq!((&out[3]["content"], &out[5]["content"]), (&json!("Sure"), &json!(".Done")));
    }

    #[test]
    fn large_code_turn_replays_pointers_and_preserves_original_tool_cards() {
        let db = Db::open_in_memory().unwrap();
        let c = db.create_conversation(None, None).unwrap();
        let s = Settings { model_choice: "gguf".into(), ..Default::default() };
        let calls: Vec<_> = (0..92).map(|i| json!({
            "id": format!("call-{i}"), "name":"write_file", "offset":0,
            "args":{"path":format!("{i}.rs"), "content":"x".repeat(2300)},
            "result":"y".repeat(1300)
        })).collect();
        db.add_message(&c.id, "user", "Keep the input files.", &json!({})).unwrap();
        let reply = db.add_message(&c.id, "assistant", "Work so far", &json!({"tools":calls})).unwrap();
        let full = replay_agent_steps(&reply.content, &calls);
        let mut masked = build_history(&db, &c.id, &s).unwrap();
        let size = |msgs: &[Value]| msgs.iter().map(llama::estimate_tokens).sum::<u32>();
        assert!(size(&masked) < size(&full) / 4);
        assert_eq!(masked.iter().filter(|m| m["role"] == "tool").count(), 92);
        assert!(masked.iter().any(|m| m["content"] == "y".repeat(1300)));
        turn::mask(&mut masked, 0);
        assert!(!json!(masked).to_string().contains(&"x".repeat(2300)));
        assert_eq!(db.get_message(reply.id).unwrap().unwrap().meta["tools"], json!(calls));
        println!("Estimated prompt tokens, full {} and compact input {}", size(&full), size(&masked));
    }

    #[test]
    fn compact_summary_replaces_older_messages() {
        let db = Db::open_in_memory().unwrap();
        let c = db.create_conversation(None, None).unwrap();
        db.add_message(&c.id, "user", "old question", &json!({})).unwrap();
        db.add_message(&c.id, "assistant", "old answer", &json!({})).unwrap();
        db.add_message(&c.id, "system", "SUMMARY: built index.html", &json!({"compact": true})).unwrap();
        db.add_message(&c.id, "user", "new question", &json!({})).unwrap();
        let h = build_history(&db, &c.id, &Settings::default()).unwrap();
        let all = h.iter().map(|m| m["content"].as_str().unwrap_or("").to_string()).collect::<Vec<_>>().join("|");
        assert!(!all.contains("old question") && !all.contains("old answer"));
        assert_eq!(h[0]["role"], "system");
        assert!(h[0]["content"].as_str().unwrap().contains("SUMMARY: built index.html"));
        assert_eq!(h.last().unwrap()["content"], "new question");
        assert_eq!(h.len(), 2);
    }

    #[test]
    fn history_includes_system_prompt_and_attachments() {
        let db = Db::open_in_memory().unwrap();
        let p = db.create_project("ESP", "Target the ESP32.", "").unwrap();
        let c = db.create_conversation(None, Some(&p.id)).unwrap();
        db.add_message(&c.id, "user", "review this", &json!({"attachments": [{"name": "main.rs", "text": "fn main() {}\n"}]})).unwrap();
        let mut s = Settings::default();
        let h = build_history(&db, &c.id, &s).unwrap();
        assert_eq!(h[0]["role"], "system");
        assert!(h[0]["content"].as_str().unwrap().contains("ESP32"));
        assert_eq!(h[1]["content"], "review this\n\nAttached file `main.rs`:\n```rs\nfn main() {}\n```");

        // no project, no personalization: no system message at all (same prompt as training/eval)
        let c2 = db.create_conversation(None, None).unwrap();
        db.add_message(&c2.id, "user", "hi", &json!({})).unwrap();
        let h2 = build_history(&db, &c2.id, &s).unwrap();
        assert_eq!(h2.len(), 1);
        s.custom_instructions = "Be terse.".into();
        assert_eq!(build_history(&db, &c2.id, &s).unwrap()[0]["role"], "system");
        // a website request gets the live-preview file instructions
        s.custom_instructions.clear();
        let c3 = db.create_conversation(None, None).unwrap();
        db.add_message(&c3.id, "user", "make me a landing page for my bakery", &json!({})).unwrap();
        let h3 = build_history(&db, &c3.id, &s).unwrap();
        assert!(h3[0]["content"].as_str().unwrap().contains("index.html"));
        s.effort = "low".into();
        s.context_tokens = 4096;
        s.max_new_tokens = 1536;
        let g = gen_settings(&s, &h3, "chat");
        assert_eq!((g.effort.as_str(), g.max_new_tokens, g.context_tokens), ("medium", 4096, 8192));
        assert_eq!(settings::effort_params(&g).max_new_tokens, 4096);
        assert_eq!(gen_settings(&s, &h2, "chat"), s, "other chats keep their settings");
        assert!(!build_history(&db, &c3.id, &s).unwrap()[0]["content"].as_str().unwrap().contains("briefly"));
        s.effort = "medium".into();
        s.live_preview = false;
        assert_eq!(build_history(&db, &c3.id, &s).unwrap().len(), 1);
    }

    #[test]
    fn images_go_to_vision_models_only() {
        let db = Db::open_in_memory().unwrap();
        let c = db.create_conversation(None, None).unwrap();
        let img = "data:image/png;base64,iVBORw0KGgo=";
        db.add_message(&c.id, "user", "what is this?", &json!({"attachments": [{"name": "cat.png", "text": "", "image": img}]})).unwrap();
        let mut s = Settings::default();
        s.live_preview = false;
        // Granite can't see: a note instead of the image
        let h = build_history(&db, &c.id, &s).unwrap();
        assert!(h[0]["content"].as_str().unwrap().contains("can't see images"));
        assert!(!h[0]["content"].as_str().unwrap().contains("base64"));
        // a GGUF with its image reader next to it: text + image parts
        let dir = std::env::temp_dir().join(format!("aicoder-vision-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("gemma-4-12b-it-qat-q4_0.gguf"), "x").unwrap();
        std::fs::write(dir.join("mmproj-gemma-4-12b-it-qat-q4_0.gguf"), "x").unwrap();
        s.model_choice = "gguf".into();
        s.gguf_path = dir.join("gemma-4-12b-it-qat-q4_0.gguf").display().to_string();
        let h = build_history(&db, &c.id, &s).unwrap();
        assert_eq!(h[0]["content"][0]["text"], "what is this?");
        assert_eq!(h[0]["content"][1]["image_url"]["url"], img);
        let _ = std::fs::remove_dir_all(dir);
        // only real image data URLs are accepted
        let bad = Attachment { name: "x.svg".into(), text: String::new(), image: Some("data:image/svg+xml;base64,AA".into()) };
        assert!(check_image(&bad).is_err());
    }

    #[test]
    fn project_folder_md_files_reach_the_model() {
        let dir = std::env::temp_dir().join(format!("aicoder-projdir-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("CLAUDE.md"), "Always use 4-space indents.").unwrap();
        let db = Db::open_in_memory().unwrap();
        let p = db.create_project("P", "", &dir.display().to_string()).unwrap();
        let c = db.create_conversation(None, Some(&p.id)).unwrap();
        db.add_message(&c.id, "user", "hi", &json!({})).unwrap();
        let h = build_history(&db, &c.id, &Settings::default()).unwrap();
        assert!(h[0]["content"].as_str().unwrap().contains("From CLAUDE.md:\nAlways use 4-space indents."));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn plugin_instructions_and_commands_in_model_content() {
        let m = Message {
            id: 1, conversation_id: "c".into(), role: "user".into(), content: "/p:review main.rs".into(), created_at: 0, feedback: 0,
            meta: json!({"command": "p:review", "expanded": "Review main.rs carefully.",
                         "instructions": [{"kind": "agent", "slash": "p:reviewer", "text": "You are strict."}]}),
        };
        let c = model_content(&m);
        assert!(c.starts_with("Act as the following agent (`p:reviewer`):\n<<<\nYou are strict.\n>>>"));
        assert!(c.ends_with("Review main.rs carefully."), "the expanded command replaces the typed text");
    }

    #[test]
    fn backdrop_effect_names_parse() {
        for k in ["acrylic", "mica"] {
            let c = serde_json::from_value::<tauri::utils::config::WindowEffectsConfig>(json!({ "effects": [k] }));
            assert!(c.is_ok_and(|c| c.effects.len() == 1), "{k} must be a valid Tauri window effect");
        }
    }

    #[test]
    fn file_names() {
        assert_eq!(safe_file_name("Fix: a/b\\c?"), "Fix_ a_b_c_");
        assert_eq!(safe_file_name("..."), "chat");
        let dir = std::env::temp_dir().join(format!("aicoder-up-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("x.md"), "").unwrap();
        assert!(unique_path(&dir, "x", "md").ends_with("x (2).md"));
        let _ = std::fs::remove_dir_all(dir);
    }
}

//! MCP connectors: Model Context Protocol servers that give the model extra tools (GitHub, files,
//! databases, calendars…). Orbem runs local servers (stdio: a command it starts) and speaks JSON-RPC
//! with them. Their tools reach the model as mcp__<server>__<tool>; anything not marked read-only needs
//! the user's OK (except in Bypass mode).

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
#[serde(default)]
pub struct McpServer {
    pub name: String,
    pub command: String,
    pub args: Vec<String>,
    pub env: HashMap<String, String>,
    pub enabled: bool,
}

struct Running {
    cfg: McpServer,
    child: Child,
    stdin: ChildStdin,
    rx: Receiver<Value>,
    next_id: u64,
    tools: Vec<Value>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ServerStatus {
    pub name: String,
    pub running: bool,
    pub tools: Vec<String>,
    pub error: Option<String>,
}

fn servers() -> &'static Mutex<HashMap<String, Running>> {
    static S: OnceLock<Mutex<HashMap<String, Running>>> = OnceLock::new();
    S.get_or_init(|| Mutex::new(HashMap::new()))
}
fn errors() -> &'static Mutex<HashMap<String, String>> {
    static E: OnceLock<Mutex<HashMap<String, String>>> = OnceLock::new();
    E.get_or_init(|| Mutex::new(HashMap::new()))
}

/// A name the model's tool calls can carry: letters, digits, _ and -.
pub fn clean(s: &str) -> String {
    s.chars().map(|c| if c.is_ascii_alphanumeric() || c == '_' || c == '-' { c } else { '_' }).collect()
}
pub fn full_name(server: &str, tool: &str) -> String {
    let n = format!("mcp__{}__{}", clean(server), clean(tool));
    n.chars().take(64).collect()
}

fn spawn(cfg: &McpServer) -> Result<Child, String> {
    let make = |prog: &str, pre: &[&str]| {
        let mut c = Command::new(prog);
        c.args(pre).args(&cfg.args).envs(&cfg.env).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            c.creation_flags(0x0800_0000);
        }
        c
    };
    match make(&cfg.command, &[]).spawn() {
        Ok(c) => Ok(c),
        // npx, uvx and other .cmd launchers need cmd.exe
        Err(e) if e.kind() == std::io::ErrorKind::NotFound && cfg!(windows) => make("cmd.exe", &["/d", "/c", &cfg.command]).spawn()
            .map_err(|e| format!("could not start {}: {e}", cfg.command)),
        Err(e) => Err(format!("could not start {}: {e}", cfg.command)),
    }
}

impl Running {
    fn send(&mut self, v: &Value) -> Result<(), String> {
        writeln!(self.stdin, "{v}").and_then(|_| self.stdin.flush()).map_err(|e| format!("{}: the server closed ({e})", self.cfg.name))
    }
    fn request(&mut self, method: &str, params: Value, timeout: Duration) -> Result<Value, String> {
        self.next_id += 1;
        let id = self.next_id;
        self.send(&json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}))?;
        let deadline = std::time::Instant::now() + timeout;
        loop {
            let left = deadline.saturating_duration_since(std::time::Instant::now());
            let msg = self.rx.recv_timeout(left).map_err(|_| format!("{}: no answer to {method}", self.cfg.name))?;
            // the server asking us something (ping, roots): answer so it doesn't wait
            if msg.get("method").is_some() {
                if let Some(rid) = msg.get("id") {
                    let result = match msg["method"].as_str() {
                        Some("roots/list") => json!({"roots": []}),
                        _ => json!({}),
                    };
                    let _ = self.send(&json!({"jsonrpc": "2.0", "id": rid, "result": result}));
                }
                continue;
            }
            if msg.get("id").and_then(|v| v.as_u64()) != Some(id) {
                continue;
            }
            if let Some(err) = msg.get("error") {
                return Err(format!("{}: {}", self.cfg.name, err["message"].as_str().unwrap_or("error")));
            }
            return Ok(msg["result"].clone());
        }
    }
}

fn start(cfg: &McpServer) -> Result<Running, String> {
    let mut child = spawn(cfg)?;
    let stdin = child.stdin.take().ok_or("no stdin")?;
    let out = child.stdout.take().ok_or("no stdout")?;
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        for line in BufReader::new(out).lines() {
            let Ok(line) = line else { break };
            if let Ok(v) = serde_json::from_str::<Value>(line.trim()) {
                if tx.send(v).is_err() {
                    break;
                }
            }
        }
    });
    let mut r = Running { cfg: cfg.clone(), child, stdin, rx, next_id: 0, tools: vec![] };
    let init = r.request("initialize", json!({
        "protocolVersion": "2025-06-18",
        "capabilities": {"roots": {"listChanged": false}},
        "clientInfo": {"name": "Orbem", "version": env!("CARGO_PKG_VERSION")},
    }), Duration::from_secs(60));
    if let Err(e) = init {
        let _ = r.child.kill();
        return Err(e);
    }
    r.send(&json!({"jsonrpc": "2.0", "method": "notifications/initialized"}))?;
    let list = r.request("tools/list", json!({}), Duration::from_secs(30))?;
    r.tools = list["tools"].as_array().cloned().unwrap_or_default();
    Ok(r)
}

/// Start the enabled servers that aren't running; stop the ones no longer configured.
pub fn sync(cfgs: &[McpServer]) {
    let wanted: Vec<&McpServer> = cfgs.iter().filter(|c| c.enabled && !c.name.trim().is_empty() && !c.command.trim().is_empty()).collect();
    {
        let mut g = servers().lock().unwrap();
        let stale: Vec<String> = g.iter().filter(|(n, r)| !wanted.iter().any(|c| &c.name == *n && **c == r.cfg)).map(|(n, _)| n.clone()).collect();
        for n in stale {
            if let Some(mut r) = g.remove(&n) {
                let _ = r.child.kill();
            }
        }
    }
    for cfg in wanted {
        let alive = servers().lock().unwrap().get_mut(&cfg.name).is_some_and(|r| matches!(r.child.try_wait(), Ok(None)));
        if alive {
            continue;
        }
        match start(cfg) {
            Ok(r) => {
                errors().lock().unwrap().remove(&cfg.name);
                servers().lock().unwrap().insert(cfg.name.clone(), r);
            }
            Err(e) => {
                errors().lock().unwrap().insert(cfg.name.clone(), e);
            }
        }
    }
}

pub fn stop_all() {
    for (_, mut r) in servers().lock().unwrap().drain() {
        let _ = r.child.kill();
    }
}

pub fn status(cfgs: &[McpServer]) -> Vec<ServerStatus> {
    let g = servers().lock().unwrap();
    let errs = errors().lock().unwrap();
    cfgs.iter().map(|c| ServerStatus {
        name: c.name.clone(),
        running: g.contains_key(&c.name),
        tools: g.get(&c.name).map(|r| r.tools.iter().filter_map(|t| t["name"].as_str().map(String::from)).collect()).unwrap_or_default(),
        error: errs.get(&c.name).cloned(),
    }).collect()
}

/// The running servers' tools, as function definitions for the model.
pub fn tool_specs() -> Vec<Value> {
    let g = servers().lock().unwrap();
    let mut out = vec![];
    for (name, r) in g.iter() {
        for t in &r.tools {
            let tn = t["name"].as_str().unwrap_or("");
            let schema = t.get("inputSchema").cloned().filter(|s| s.is_object()).unwrap_or(json!({"type": "object", "properties": {}}));
            out.push(json!({"type": "function", "function": {
                "name": full_name(name, tn),
                "description": format!("[{name}] {}", t["description"].as_str().unwrap_or("").chars().take(1000).collect::<String>()),
                "parameters": schema,
            }}));
        }
    }
    out
}

/// Names of the connected servers (for the system prompt).
pub fn connected() -> Vec<String> {
    servers().lock().unwrap().keys().cloned().collect()
}

fn find(full: &str) -> Option<(String, String, bool)> {
    let g = servers().lock().unwrap();
    for (name, r) in g.iter() {
        for t in &r.tools {
            let tn = t["name"].as_str().unwrap_or("");
            if full_name(name, tn) == full {
                let ro = t["annotations"]["readOnlyHint"].as_bool() == Some(true);
                return Some((name.clone(), tn.to_string(), ro));
            }
        }
    }
    None
}

/// The tool is marked read-only by its server (it can run without asking).
pub fn read_only(full: &str) -> bool {
    find(full).is_some_and(|f| f.2)
}

pub fn call(full: &str, args: &Value) -> Result<String, String> {
    let (server, tool, _) = find(full).ok_or_else(|| format!("{full}: this connector tool is not available"))?;
    let result = {
        let mut g = servers().lock().unwrap();
        let r = g.get_mut(&server).ok_or("the connector stopped")?;
        r.request("tools/call", json!({"name": tool, "arguments": args}), Duration::from_secs(180))?
    };
    let mut text = String::new();
    for part in result["content"].as_array().into_iter().flatten() {
        match part["type"].as_str() {
            Some("text") => text.push_str(part["text"].as_str().unwrap_or("")),
            Some("resource") => text.push_str(part["resource"]["text"].as_str().unwrap_or("[resource]")),
            Some(other) => text.push_str(&format!("[{other} content]")),
            None => {}
        }
        text.push('\n');
    }
    if text.trim().is_empty() {
        if let Some(sc) = result.get("structuredContent") {
            text = sc.to_string();
        }
    }
    if result["isError"].as_bool() == Some(true) {
        return Err(text.trim().to_string());
    }
    Ok(text.trim().to_string())
}

/// Servers from Claude Desktop's config (claude_desktop_config.json → mcpServers), stdio ones only.
pub fn from_claude_desktop(text: &str) -> Vec<McpServer> {
    let v: Value = serde_json::from_str(text).unwrap_or(Value::Null);
    let mut out = vec![];
    if let Some(m) = v["mcpServers"].as_object() {
        for (name, s) in m {
            let Some(cmd) = s["command"].as_str() else { continue };
            out.push(McpServer {
                name: name.clone(),
                command: cmd.into(),
                args: s["args"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default(),
                env: s["env"].as_object().map(|e| e.iter().filter_map(|(k, v)| Some((k.clone(), v.as_str()?.to_string()))).collect()).unwrap_or_default(),
                enabled: false,
            });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn names_and_import() {
        assert_eq!(full_name("my server", "list.issues"), "mcp__my_server__list_issues");
        let cfg = r#"{"mcpServers": {"files": {"command": "npx", "args": ["-y", "@modelcontextprotocol/server-filesystem", "C:\\x"]},
                      "remote": {"url": "https://example.com/mcp"}}}"#;
        let s = from_claude_desktop(cfg);
        assert_eq!(s.len(), 1);
        assert_eq!(s[0].args.len(), 3);
        assert!(!s[0].enabled);
    }
    #[test]
    #[ignore] // starts a test server: cargo test -- --ignored live_mcp
    fn live_mcp() {
        let cfg = McpServer { name: "echo".into(), command: r"C:\Users\infob\Documents\Claude\AI-Nerual-Network\.venv\Scripts\python.exe".into(),
            args: vec![r"C:\Users\infob\AppData\Local\Temp\claude\s\475101166379\scratchpad\mcp_echo.py".into()], env: Default::default(), enabled: true };
        sync(&[cfg.clone()]);
        let st = status(&[cfg]);
        println!("{st:?}");
        assert_eq!(st[0].tools, vec!["shout", "send_email"]);
        assert_eq!(tool_specs().len(), 2);
        assert!(read_only("mcp__echo__shout") && !read_only("mcp__echo__send_email"));
        assert_eq!(call("mcp__echo__shout", &json!({"text": "hi orbem"})).unwrap(), "HI ORBEM");
        stop_all();
    }
}

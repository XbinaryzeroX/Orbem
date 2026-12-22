//! PC control uses Windows UI Automation. Elsewhere it is off (see `pc_control` in main.rs); these
//! stand-ins keep the agent code the same on every platform.

use serde_json::Value;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;

const OFF: &str = "PC control is only available on Windows.";

pub fn is_tool(name: &str) -> bool {
    name.starts_with("pc_")
}
pub fn prompt(_vision: bool) -> String {
    String::new()
}
pub fn tool_specs(_vision: bool) -> Vec<Value> {
    vec![]
}

#[derive(Debug, Default, Clone)]
pub struct Target;

#[allow(dead_code)]
#[derive(Debug, PartialEq, Clone)]
pub enum Gate {
    Go,
    AskOnce(String),
    Ask(String),
    Refuse(String),
}
pub fn gate(_mode: &str, _granted: bool, _tool: &str, _args: &Value, _t: &Target) -> Gate {
    Gate::Refuse(OFF.into())
}

pub struct Session;
impl Session {
    pub fn start(_app: Option<tauri::AppHandle>, _cancel: Arc<AtomicBool>) -> Session {
        Session
    }
}
pub fn target(_tool: &str, _args: &Value) -> Target {
    Target
}
pub fn run(_tool: &str, _args: &Value, _cancel: &Arc<AtomicBool>) -> Result<(String, Option<String>), String> {
    Err(OFF.into())
}

//! Claude-Code-format plugins, read straight from their .md files (never modified).
//!
//! A plugin is a folder with `.claude-plugin/plugin.json` plus any of:
//!   commands/<name>.md          → `/plugin:name args` expands the file into your message ($ARGUMENTS, $1…$9)
//!   skills/<name>/SKILL.md      → `/plugin:name` attaches the skill's instructions to your message
//!   agents/<name>.md            → `/plugin:name` attaches the agent's instructions (a persona) to your message
//! A local model can follow these instructions, but it can't run a plugin's MCP servers or hooks
//! (no tool calling here); those are listed as "not supported" in the UI.
//!
//! Where plugins are found: Claude Code's plugin folders (~/.claude/plugins/marketplaces/*/…),
//! the app's own plugins folder, and any folders you add. Only enabled plugins are used.

use serde::Serialize;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Item {
    /// command | skill | agent
    pub kind: String,
    /// short name inside the plugin, e.g. "revise-claude-md"
    pub name: String,
    /// what you type after `/`, e.g. "claude-md-management:revise-claude-md"
    pub slash: String,
    pub description: String,
    pub argument_hint: String,
    #[serde(skip)]
    pub path: PathBuf,
}

#[derive(Debug, Clone, Serialize)]
pub struct Plugin {
    /// the plugin folder (stable id)
    pub id: String,
    pub name: String,
    pub description: String,
    pub version: String,
    /// "claude: <marketplace>", "app folder" or "added folder"
    pub source: String,
    pub enabled: bool,
    pub items: Vec<Item>,
    /// parts a local chat model can't use (MCP servers, hooks)
    pub unsupported: Vec<String>,
}

/// Minimal front-matter reader: top-level `key: value` pairs between leading `---` lines.
/// Handles quoted values and folded (`>`/`|`) blocks; ignores lists and nested maps.
pub fn front_matter(text: &str) -> (BTreeMap<String, String>, String) {
    let mut map = BTreeMap::new();
    let t = text.trim_start_matches('\u{feff}');
    let mut lines = t.lines();
    if lines.next().map(str::trim) != Some("---") {
        return (map, t.to_string());
    }
    let mut body_start = None;
    let mut consumed = t.find('\n').map(|i| i + 1).unwrap_or(t.len());
    let mut key_block: Option<(String, Vec<String>)> = None;
    for line in lines {
        let len = line.len() + 1;
        if line.trim() == "---" {
            consumed += len;
            body_start = Some(consumed);
            break;
        }
        consumed += len;
        let indented = line.starts_with(' ') || line.starts_with('\t');
        if indented {
            if let Some((_, buf)) = key_block.as_mut() {
                buf.push(line.trim().to_string());
            }
            continue;
        }
        if let Some((k, buf)) = key_block.take() {
            map.insert(k, buf.join(" ").trim().to_string());
        }
        if let Some((k, v)) = line.split_once(':') {
            let k = k.trim().to_string();
            let v = v.trim();
            if v == ">" || v == "|" || v == ">-" || v == "|-" || v.is_empty() {
                key_block = Some((k, vec![]));
            } else {
                let v = v.strip_prefix('"').and_then(|x| x.strip_suffix('"'))
                    .or_else(|| v.strip_prefix('\'').and_then(|x| x.strip_suffix('\'')))
                    .unwrap_or(v);
                map.insert(k, v.to_string());
            }
        }
    }
    if let Some((k, buf)) = key_block.take() {
        map.insert(k, buf.join(" ").trim().to_string());
    }
    match body_start {
        Some(i) => (map, t[i.min(t.len())..].trim_start_matches(['\r', '\n']).to_string()),
        None => (BTreeMap::new(), t.to_string()), // unterminated: treat it all as body
    }
}

fn read_md(path: &Path) -> Option<(BTreeMap<String, String>, String)> {
    let text = std::fs::read_to_string(path).ok()?;
    Some(front_matter(&text))
}

fn md_files(dir: &Path) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(dir)
        .map(|rd| rd.filter_map(|e| e.ok()).map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "md")).collect())
        .unwrap_or_default();
    v.sort();
    v
}

/// Read one plugin folder (None if it has no .claude-plugin/plugin.json).
pub fn load_plugin(dir: &Path, source: &str, enabled: bool) -> Option<Plugin> {
    let manifest = dir.join(".claude-plugin").join("plugin.json");
    let meta: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&manifest).ok()?).ok()?;
    let name = meta["name"].as_str().map(str::to_string)
        .unwrap_or_else(|| dir.file_name().unwrap_or_default().to_string_lossy().to_string());
    let mut items = vec![];
    let mk = |kind: &str, short: String, fm: &BTreeMap<String, String>, path: PathBuf| Item {
        kind: kind.into(),
        slash: format!("{name}:{short}"),
        name: short,
        description: fm.get("description").cloned().unwrap_or_default(),
        argument_hint: fm.get("argument-hint").cloned().unwrap_or_default(),
        path,
    };
    for p in md_files(&dir.join("commands")) {
        if let Some((fm, _)) = read_md(&p) {
            let short = p.file_stem().unwrap().to_string_lossy().to_string();
            items.push(mk("command", short, &fm, p));
        }
    }
    if let Ok(rd) = std::fs::read_dir(dir.join("skills")) {
        let mut skill_dirs: Vec<_> = rd.filter_map(|e| e.ok()).map(|e| e.path()).filter(|p| p.join("SKILL.md").is_file()).collect();
        skill_dirs.sort();
        for sd in skill_dirs {
            let p = sd.join("SKILL.md");
            if let Some((fm, _)) = read_md(&p) {
                let short = fm.get("name").cloned().unwrap_or_else(|| sd.file_name().unwrap().to_string_lossy().to_string());
                items.push(mk("skill", short, &fm, p));
            }
        }
    }
    for p in md_files(&dir.join("agents")) {
        if let Some((fm, _)) = read_md(&p) {
            let short = fm.get("name").cloned().unwrap_or_else(|| p.file_stem().unwrap().to_string_lossy().to_string());
            items.push(mk("agent", short, &fm, p));
        }
    }
    let mut unsupported = vec![];
    if dir.join(".mcp.json").exists() || meta.get("mcpServers").is_some() {
        unsupported.push("MCP servers (tools/connectors)".into());
    }
    if dir.join("hooks").exists() || meta.get("hooks").is_some() {
        unsupported.push("hooks".into());
    }
    Some(Plugin {
        id: dir.display().to_string(),
        name,
        description: meta["description"].as_str().unwrap_or("").to_string(),
        version: meta["version"].as_str().unwrap_or("").to_string(),
        source: source.into(),
        enabled,
        items,
        unsupported,
    })
}

/// A folder that is itself a plugin, or that contains plugin folders (one level down).
fn plugins_in(dir: &Path, source: &str, enabled: &[String], out: &mut Vec<Plugin>) {
    let is_on = |d: &Path| enabled.iter().any(|e| Path::new(e) == d);
    if let Some(p) = load_plugin(dir, source, is_on(dir)) {
        out.push(p);
        return;
    }
    if let Ok(rd) = std::fs::read_dir(dir) {
        let mut dirs: Vec<_> = rd.filter_map(|e| e.ok()).map(|e| e.path()).filter(|p| p.is_dir()).collect();
        dirs.sort();
        for d in dirs {
            if let Some(p) = load_plugin(&d, source, is_on(&d)) {
                out.push(p);
            }
        }
    }
}

/// Every plugin the app can see, enabled or not.
pub fn discover(claude_home: Option<&Path>, app_dir: &Path, extra_dirs: &[String], enabled: &[String]) -> Vec<Plugin> {
    let mut out = vec![];
    if let Some(home) = claude_home {
        if let Ok(rd) = std::fs::read_dir(home.join("plugins").join("marketplaces")) {
            // skip Claude Code's temporary marketplace clones (temp_<timestamp>): stale duplicates
            let mut markets: Vec<_> = rd
                .filter_map(|e| e.ok())
                .map(|e| e.path())
                .filter(|p| p.is_dir() && !p.file_name().is_some_and(|n| n.to_string_lossy().starts_with("temp_")))
                .collect();
            markets.sort();
            for m in markets {
                let label = format!("claude: {}", m.file_name().unwrap_or_default().to_string_lossy());
                for sub in ["plugins", "external_plugins"] {
                    plugins_in(&m.join(sub), &label, enabled, &mut out);
                }
                plugins_in(&m, &label, enabled, &mut out); // marketplaces that are a single plugin
            }
        }
    }
    plugins_in(app_dir, "app folder", enabled, &mut out);
    for d in extra_dirs {
        plugins_in(Path::new(d), "added folder", enabled, &mut out);
    }
    // the same folder can be reachable twice (e.g. added explicitly): keep the first
    let mut seen = std::collections::HashSet::new();
    out.retain(|p| seen.insert(p.id.clone()));
    out
}

/// One entry of a marketplace's catalog (`.claude-plugin/marketplace.json`).
#[derive(Debug, Clone, Serialize)]
pub struct CatalogEntry {
    pub name: String,
    pub description: String,
    pub category: String,
    pub author: String,
    pub marketplace: String,
    /// plugin folder on this PC, if the plugin has been downloaded (by Claude Code)
    pub path: Option<String>,
    pub enabled: bool,
}

/// Every plugin listed by Claude Code's marketplaces, with its category; `path` is set for the ones
/// that are on disk (only those can be used here: nothing is downloaded by this app).
pub fn catalog(claude_home: Option<&Path>, discovered: &[Plugin]) -> Vec<CatalogEntry> {
    let mut out = vec![];
    let Some(home) = claude_home else { return out };
    let Ok(rd) = std::fs::read_dir(home.join("plugins").join("marketplaces")) else { return out };
    let mut markets: Vec<_> = rd
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| p.is_dir() && !p.file_name().is_some_and(|n| n.to_string_lossy().starts_with("temp_")))
        .collect();
    markets.sort();
    for m in markets {
        let Ok(text) = std::fs::read_to_string(m.join(".claude-plugin").join("marketplace.json")) else { continue };
        let Ok(json) = serde_json::from_str::<serde_json::Value>(&text) else { continue };
        let market = json["name"].as_str().map(str::to_string).unwrap_or_else(|| m.file_name().unwrap().to_string_lossy().to_string());
        for p in json["plugins"].as_array().into_iter().flatten() {
            let name = p["name"].as_str().unwrap_or("").to_string();
            if name.is_empty() {
                continue;
            }
            let found = discovered.iter().find(|d| d.name == name && d.source == format!("claude: {}", m.file_name().unwrap().to_string_lossy()));
            out.push(CatalogEntry {
                description: p["description"].as_str().unwrap_or("").to_string(),
                category: p["category"].as_str().unwrap_or("other").to_string(),
                author: p["author"]["name"].as_str().unwrap_or("").to_string(),
                marketplace: market.clone(),
                path: found.map(|d| d.id.clone()),
                enabled: found.is_some_and(|d| d.enabled),
                name,
            });
        }
    }
    out
}

/// A skill name usable as a folder name: lowercase letters, digits and dashes.
pub fn slugify(s: &str) -> String {
    let mut out = String::new();
    for c in s.trim().to_lowercase().chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c);
        } else if !out.ends_with('-') && !out.is_empty() {
            out.push('-');
        }
    }
    out.trim_end_matches('-').chars().take(48).collect()
}

/// Your own skills live in the app's plugins folder as a plugin named "personal".
pub fn personal_plugin_dir(app_plugins_dir: &Path) -> PathBuf {
    app_plugins_dir.join("personal")
}

pub fn write_personal_skill(app_plugins_dir: &Path, name: &str, description: &str, body: &str) -> Result<PathBuf, String> {
    let slug = slugify(name);
    if slug.is_empty() {
        return Err("give the skill a name (letters or numbers)".into());
    }
    if body.trim().is_empty() {
        return Err("write the skill's instructions".into());
    }
    let root = personal_plugin_dir(app_plugins_dir);
    std::fs::create_dir_all(root.join(".claude-plugin")).map_err(|e| e.to_string())?;
    let manifest = root.join(".claude-plugin").join("plugin.json");
    if !manifest.exists() {
        std::fs::write(&manifest, r#"{"name": "personal", "description": "Skills you created in Orbem", "version": "1.0.0"}"#)
            .map_err(|e| e.to_string())?;
    }
    let dir = root.join("skills").join(&slug);
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let desc = description.trim().replace('\n', " ").replace('"', "'");
    let text = format!("---\nname: {slug}\ndescription: \"{desc}\"\n---\n\n{}\n", body.trim());
    let path = dir.join("SKILL.md");
    std::fs::write(&path, text).map_err(|e| e.to_string())?;
    Ok(root)
}

pub fn delete_personal_skill(app_plugins_dir: &Path, name: &str) -> Result<(), String> {
    let slug = slugify(name);
    let dir = personal_plugin_dir(app_plugins_dir).join("skills").join(&slug);
    if slug.is_empty() || !dir.join("SKILL.md").is_file() {
        return Err("skill not found among your personal skills".into());
    }
    std::fs::remove_dir_all(dir).map_err(|e| e.to_string())
}

/// Find an enabled item by what follows `/`: "plugin:name", or just "name" when unambiguous.
pub fn find_item<'a>(plugins: &'a [Plugin], slash: &str) -> Option<&'a Item> {
    let enabled = || plugins.iter().filter(|p| p.enabled).flat_map(|p| p.items.iter());
    if let Some(i) = enabled().find(|i| i.slash == slash) {
        return Some(i);
    }
    let mut short = enabled().filter(|i| i.name == slash);
    let first = short.next();
    if short.next().is_some() { None } else { first }
}

/// Expand a command body: $ARGUMENTS = everything after the command, $1…$9 = positional words.
pub fn expand_command(body: &str, args: &str) -> String {
    let words: Vec<&str> = args.split_whitespace().collect();
    let mut out = body.replace("$ARGUMENTS", args.trim());
    for i in (1..=9).rev() {
        out = out.replace(&format!("${i}"), words.get(i - 1).copied().unwrap_or(""));
    }
    out
}

/// The instructions text of an item (front matter stripped), capped so one item can't flood the context.
pub fn item_body(item: &Item) -> Result<String, String> {
    let (_, body) = read_md(&item.path).ok_or_else(|| format!("can't read {}", item.path.display()))?;
    Ok(body.chars().take(24_000).collect())
}

/// Instructions from a project folder: CLAUDE.md, AGENTS.md (and .claude/CLAUDE.md), capped.
pub fn folder_instructions(folder: &Path) -> Option<String> {
    let mut parts = vec![];
    for name in ["CLAUDE.md", "AGENTS.md", ".claude/CLAUDE.md"] {
        let p = folder.join(name);
        if let Ok(t) = std::fs::read_to_string(&p) {
            let t: String = t.chars().take(20_000).collect();
            parts.push(format!("From {name}:\n{}", t.trim()));
        }
    }
    (!parts.is_empty()).then(|| parts.join("\n\n"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp() -> PathBuf {
        let d = std::env::temp_dir().join(format!("aicoder-plug-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn front_matter_variants() {
        let (m, body) = front_matter("---\nname: access\ndescription: \"Manage: things\"\nallowed-tools:\n  - Read\n---\n\n# Body\ntext");
        assert_eq!(m["name"], "access");
        assert_eq!(m["description"], "Manage: things");
        assert_eq!(body, "# Body\ntext");
        let (m, _) = front_matter("---\ndescription: >\n  folded\n  text\nargument-hint: '[id]'\n---\nx");
        assert_eq!(m["description"], "folded text");
        assert_eq!(m["argument-hint"], "[id]");
        let (m, body) = front_matter("# no front matter");
        assert!(m.is_empty() && body == "# no front matter");
    }

    #[test]
    fn loads_plugin_and_expands() {
        let root = tmp();
        let p = root.join("myplug");
        std::fs::create_dir_all(p.join(".claude-plugin")).unwrap();
        std::fs::write(p.join(".claude-plugin/plugin.json"), r#"{"name":"myplug","description":"d","version":"1.0"}"#).unwrap();
        std::fs::create_dir_all(p.join("commands")).unwrap();
        std::fs::write(p.join("commands/review.md"), "---\ndescription: Review code\nargument-hint: <file>\n---\nReview $1 carefully. All: $ARGUMENTS").unwrap();
        std::fs::create_dir_all(p.join("skills/tdd")).unwrap();
        std::fs::write(p.join("skills/tdd/SKILL.md"), "---\nname: tdd\ndescription: Test first\n---\nWrite the test first.").unwrap();
        std::fs::create_dir_all(p.join("agents")).unwrap();
        std::fs::write(p.join("agents/reviewer.md"), "---\nname: reviewer\ndescription: Strict reviewer\n---\nYou are strict.").unwrap();
        std::fs::write(p.join(".mcp.json"), "{}").unwrap();

        let all = discover(None, &root, &[], &[p.display().to_string()]);
        assert_eq!(all.len(), 1);
        let pl = &all[0];
        assert!(pl.enabled && pl.unsupported.len() == 1);
        let kinds: Vec<_> = pl.items.iter().map(|i| (i.kind.as_str(), i.slash.as_str())).collect();
        assert_eq!(kinds, vec![("command", "myplug:review"), ("skill", "myplug:tdd"), ("agent", "myplug:reviewer")]);

        let cmd = find_item(&all, "review").unwrap();
        assert_eq!(expand_command(&item_body(cmd).unwrap(), "main.rs lib.rs"), "Review main.rs carefully. All: main.rs lib.rs");
        assert_eq!(item_body(find_item(&all, "myplug:tdd").unwrap()).unwrap(), "Write the test first.");

        let off = discover(None, &root, &[], &[]);
        assert!(find_item(&off, "review").is_none(), "disabled plugins are not used");
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn personal_skills_roundtrip() {
        let app = tmp();
        assert_eq!(slugify("  My Cool Skill!! v2 "), "my-cool-skill-v2");
        assert!(write_personal_skill(&app, "!!", "x", "y").is_err());
        let root = write_personal_skill(&app, "Rust Style", "House \"rules\"\nfor Rust", "Use clippy.").unwrap();
        let all = discover(None, &app, &[], &[root.display().to_string()]);
        let sk = find_item(&all, "personal:rust-style").unwrap();
        assert_eq!(sk.description, "House 'rules' for Rust");
        assert_eq!(item_body(sk).unwrap().trim(), "Use clippy.");
        delete_personal_skill(&app, "rust-style").unwrap();
        assert!(delete_personal_skill(&app, "rust-style").is_err());
        let _ = std::fs::remove_dir_all(app);
    }

    #[test]
    fn catalog_marks_downloaded_plugins() {
        let home = tmp();
        let m = home.join("plugins/marketplaces/mk");
        std::fs::create_dir_all(m.join(".claude-plugin")).unwrap();
        std::fs::write(m.join(".claude-plugin/marketplace.json"),
            r#"{"name":"mk","plugins":[{"name":"here","description":"d","category":"development","author":{"name":"A"}},{"name":"remote","category":"database"}]}"#).unwrap();
        let p = m.join("plugins/here");
        std::fs::create_dir_all(p.join(".claude-plugin")).unwrap();
        std::fs::write(p.join(".claude-plugin/plugin.json"), r#"{"name":"here"}"#).unwrap();
        let found = discover(Some(&home), &home.join("none"), &[], &[]);
        let cat = catalog(Some(&home), &found);
        assert_eq!(cat.len(), 2);
        assert!(cat[0].path.is_some() && cat[0].category == "development" && cat[0].author == "A");
        assert!(cat[1].path.is_none() && cat[1].category == "database");
        let _ = std::fs::remove_dir_all(home);
    }

    #[test]
    fn folder_md_files() {
        let d = tmp();
        assert!(folder_instructions(&d).is_none());
        std::fs::write(d.join("CLAUDE.md"), "Use tabs.").unwrap();
        std::fs::write(d.join("AGENTS.md"), "Run tests.").unwrap();
        let s = folder_instructions(&d).unwrap();
        assert!(s.contains("From CLAUDE.md:\nUse tabs.") && s.contains("Run tests."));
        let _ = std::fs::remove_dir_all(d);
    }
}

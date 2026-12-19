//! The models the app can switch between, found on disk: Granite (Python engine, with or without
//! your adapter), every chat GGUF in <project>\.cache\gguf (llama.cpp engine), and the diffusion
//! models (Dream 7B, DiffuCoder 7B; Python engine) once all their weight files are downloaded.

use serde::Serialize;
use std::path::{Path, PathBuf};

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct ModelEntry {
    /// granite | gguf | diffusion
    pub choice: String,
    /// GGUF file or diffusion model folder ("" for Granite)
    pub path: String,
    /// for granite: whether this entry loads your adapter
    pub adapter: bool,
    pub label: String,
    pub desc: String,
    /// can read images (a GGUF with its image reader, an mmproj file, next to it)
    pub vision: bool,
    /// context window: the default and the largest offered (0 = set elsewhere, e.g. Granite's own setting)
    pub ctx_default: u32,
    pub ctx_max: u32,
    /// the length the model was trained on (beyond it, YaRN stretching)
    pub ctx_trained: u32,
    /// fast mode is available (its speed-up helper is downloaded)
    pub fast: bool,
}

/// Known GGUFs: (lowercase filename prefix, label, description)
const KNOWN_GGUF: &[(&str, &str, &str)] = &[
    ("qwen4-35b-a3b-abliterated", "Qwen4-35B-A3B Abliterated", "Qwen4 with fewer refusals · 35B, 3B active · GPU + CPU"),
    ("qwen4-35b-a3b-cyber", "Qwen4-35B-A3B Cyber", "Qwen4 for authorized security work, fewer refusals · GPU + CPU"),
    ("qwen4-35b-a3b", "Qwen4-35B-A3B", "Qwen4 MoE: 35B, 3B active per word · GPU + CPU"),
    ("qwen3.8-27b", "Qwen3.8-27B", "Biggest and smartest · GPU + CPU, slow"),
    ("qwen3.6-35b-a3b", "Qwen3.6-35B-A3B", "Fast coder: 35B but only 3B work per word · GPU + CPU"),
    ("gemma-4-12b", "Gemma 4 12B", "Google's all-round model · fully on the GPU"),
    ("granite-4.2-8b", "Granite · Fast", "Base Granite on llama.cpp: much faster, no adapter"),
];

/// Context windows (tokens): (filename prefix, trained, default, largest offered). Measured on this PC
/// (RTX 3060 12 GB + 64 GB RAM, 8-bit context cache) on 2026-12-09: Qwen3.6 at 512K loads in 7 s and
/// writes 39 tok/s (45 at 256K); Gemma 4 at 256K 40 tok/s; Qwen3.8 at 256K 2.9 tok/s (about 4 at 8K).
/// Past the trained length, YaRN rope scaling stretches the model (slightly weaker on short prompts).
const GGUF_CTX: &[(&str, u32, u32, u32)] = &[
    ("qwen3.6-35b-a3b", 262_144, 524_288, 1_048_576),
    ("qwen3.8-27b", 262_144, 262_144, 262_144),
    ("gemma-4-12b", 262_144, 262_144, 262_144),
    ("granite-4.2-8b", 131_072, 131_072, 131_072),
];

/// (trained, default, max) context for a GGUF file. Models not in the table: the trained length read
/// from the file's own header (default up to 128K, no stretching); unreadable: 8K by default, up to 32K.
pub fn gguf_ctx_limits(gguf: &Path) -> (u32, u32, u32) {
    let n = gguf.file_name().and_then(|n| n.to_str()).unwrap_or("").to_ascii_lowercase();
    if let Some(&(_, t, d, m)) = GGUF_CTX.iter().find(|(p, ..)| n.starts_with(p)) {
        return (t, d, m);
    }
    match gguf_trained_ctx(gguf) {
        Some(t) if t >= 2_048 => (t, t.min(131_072), t),
        _ => (32_768, 8_192, 32_768),
    }
}

/// `<architecture>.context_length` from a GGUF file's header (cached per path).
pub fn gguf_trained_ctx(gguf: &Path) -> Option<u32> {
    use std::collections::HashMap;
    use std::sync::{Mutex, OnceLock};
    static CACHE: OnceLock<Mutex<HashMap<PathBuf, Option<u32>>>> = OnceLock::new();
    let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Some(v) = cache.lock().unwrap().get(gguf) {
        return *v;
    }
    let v = read_gguf_ctx(gguf);
    cache.lock().unwrap().insert(gguf.to_path_buf(), v);
    v
}

fn read_gguf_ctx(gguf: &Path) -> Option<u32> {
    use std::io::{BufReader, Read};
    let mut r = BufReader::with_capacity(1 << 20, std::fs::File::open(gguf).ok()?);
    let mut b4 = [0u8; 4];
    let mut b8 = [0u8; 8];
        r.read_exact(&mut b4).ok()?;
    if &b4 != b"GGUF" {
        return None;
    }
    let _version = { r.read_exact(&mut b4).ok()?; u32::from_le_bytes(b4) };
    let _tensors = { r.read_exact(&mut b8).ok()?; u64::from_le_bytes(b8) };
    let kvs = { r.read_exact(&mut b8).ok()?; u64::from_le_bytes(b8) };
    fn read_u64(r: &mut impl Read) -> Option<u64> { let mut b = [0u8; 8]; r.read_exact(&mut b).ok()?; Some(u64::from_le_bytes(b)) }
    fn read_u32(r: &mut impl Read) -> Option<u32> { let mut b = [0u8; 4]; r.read_exact(&mut b).ok()?; Some(u32::from_le_bytes(b)) }
    fn read_str(r: &mut impl Read) -> Option<String> {
        let n = read_u64(r)? as usize;
        if n > 1 << 20 { return None; }
        let mut v = vec![0u8; n];
        r.read_exact(&mut v).ok()?;
        Some(String::from_utf8_lossy(&v).into_owned())
    }
    fn skip(r: &mut impl Read, n: u64) -> Option<()> { std::io::copy(&mut r.take(n), &mut std::io::sink()).ok().filter(|&k| k == n).map(|_| ()) }
    // value types: 0 u8, 1 i8, 2 u16, 3 i16, 4 u32, 5 i32, 6 f32, 7 bool, 8 string, 9 array, 10 u64, 11 i64, 12 f64
    fn size_of(t: u32) -> Option<u64> { Some(match t { 0 | 1 | 7 => 1, 2 | 3 => 2, 4 | 5 | 6 => 4, 10 | 11 | 12 => 8, _ => return None }) }
    fn read_int(r: &mut impl Read, t: u32) -> Option<Option<u64>> {
        Some(match t {
            4 | 5 => Some(read_u32(r)? as u64),
            10 | 11 => Some(read_u64(r)?),
            8 => { read_str(r)?; None }
            9 => {
                let et = read_u32(r)?;
                let n = read_u64(r)?;
                if et == 8 { for _ in 0..n { let l = read_u64(r)?; skip(r, l)?; } } else { skip(r, n * size_of(et)?)?; }
                None
            }
            t => { skip(r, size_of(t)?)?; None }
        })
    }
    let mut arch = String::new();
    for _ in 0..kvs.min(10_000) {
        let key = read_str(&mut r)?;
        let t = read_u32(&mut r)?;
        if key == "general.architecture" && t == 8 {
            arch = read_str(&mut r)?;
            continue;
        }
        let v = read_int(&mut r, t)?;
        if !arch.is_empty() && key == format!("{arch}.context_length") {
            return v.map(|x| x.min(u32::MAX as u64) as u32);
        }
    }
    None
}

/// Known diffusion models: (HF cache folder, label, description)
const KNOWN_DIFFUSION: &[(&str, &str, &str)] = &[
    ("models--Dream-org--Dream-v0-Instruct-7B", "Dream 7B", "Diffusion: the whole answer sharpens at once · experimental"),
    ("models--apple--DiffuCoder-7B-cpGRPO", "DiffuCoder 7B", "Apple's diffusion coder · experimental, research-only licence"),
];

/// The image reader ("mmproj" file) for a GGUF chat model, if it's in the same folder:
/// mmproj-<model name>….gguf, e.g. mmproj-gemma-4-12b-it-qat-q4_0.gguf for gemma-4-12b-it-qat-q4_0.gguf.
pub fn find_mmproj(gguf: &Path) -> Option<PathBuf> {
    let name = gguf.file_name()?.to_str()?.to_ascii_lowercase();
    let files: Vec<PathBuf> = std::fs::read_dir(gguf.parent()?).ok()?.flatten().map(|e| e.path()).collect();
    let mmprojs: Vec<&PathBuf> = files.iter().filter(|p| p.file_name().and_then(|n| n.to_str())
        .is_some_and(|n| { let n = n.to_ascii_lowercase(); n.starts_with("mmproj") && n.ends_with(".gguf") })).collect();
    if let Some(key) = KNOWN_GGUF.iter().map(|(p, _, _)| *p).find(|p| name.starts_with(p)) {
        let k = key.split("-abliterated").next().unwrap_or(key);
        if let Some(m) = mmprojs.iter().find(|p| p.file_name().unwrap().to_string_lossy().to_ascii_lowercase().contains(k)) {
            return Some((*m).clone());
        }
    }
    // a model in a folder of its own (one chat model there): its folder's single mmproj file
    let models = files.iter().filter(|p| p.file_name().and_then(|n| n.to_str()).is_some_and(is_chat_gguf)).count();
    (models == 1 && mmprojs.len() == 1).then(|| mmprojs[0].clone())
}

/// Fast mode's helper for a GGUF model, if downloaded: ("draft-dflash" | "draft-mtp", file). DFlash
/// is preferred (Qwen3.6: 44 -> 67 tok/s on this PC), then MTP (Qwen3.8: 3.8 -> 9.5 tok/s).
pub fn find_draft(gguf: &Path) -> Option<(&'static str, PathBuf)> {
    let name = gguf.file_name()?.to_str()?.to_ascii_lowercase();
    let key = KNOWN_GGUF.iter().map(|(p, _, _)| *p).find(|p| name.starts_with(p))?;
    let files: Vec<PathBuf> = std::fs::read_dir(gguf.parent()?).ok()?.flatten().map(|e| e.path()).collect();
    for (prefix, kind) in [("dflash-", "draft-dflash"), ("mtp-", "draft-mtp")] {
        if let Some(f) = files.iter().find(|p| p.file_name().and_then(|n| n.to_str()).is_some_and(|n| {
            let n = n.to_ascii_lowercase();
            n.starts_with(prefix) && n.ends_with(".gguf") && n.contains(key)
        })) {
            return Some((kind, f.clone()));
        }
    }
    None
}

/// For a split GGUF (name-00002-of-00003.gguf): (part, parts).
pub fn split_part(name: &str) -> Option<(u32, u32)> {
    let stem = name.strip_suffix(".gguf").or_else(|| name.strip_suffix(".GGUF"))?;
    let (head, total) = stem.rsplit_once("-of-")?;
    let part = head.rsplit_once('-')?.1;
    if part.len() == 5 && total.len() == 5 { Some((part.parse().ok()?, total.parse().ok()?)) } else { None }
}

fn is_chat_gguf(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    n.ends_with(".gguf") && !["mmproj", "mtp-", "dflash", "-draft"].iter().any(|k| n.contains(k))
        && split_part(&n).is_none_or(|(part, _)| part == 1)   // the other parts load with the first
}

pub fn gguf_label(file_name: &str) -> (String, String) {
    let n = file_name.to_ascii_lowercase();
    KNOWN_GGUF
        .iter()
        .find(|(p, _, _)| n.starts_with(p))
        .map(|(_, l, d)| (l.to_string(), d.to_string()))
        .unwrap_or_else(|| (file_name.trim_end_matches(".gguf").to_string(), "GGUF model on llama.cpp".into()))
        .clone()
}

/// The newest snapshot of a cached HF model whose every weight shard is on disk.
fn complete_snapshot(hub: &Path, folder: &str) -> Option<PathBuf> {
    let snaps = std::fs::read_dir(hub.join(folder).join("snapshots")).ok()?;
    snaps.flatten().map(|e| e.path()).find(|p| {
        let Ok(index) = std::fs::read_to_string(p.join("model.safetensors.index.json")) else { return false };
        let Ok(v) = serde_json::from_str::<serde_json::Value>(&index) else { return false };
        let Some(map) = v["weight_map"].as_object() else { return false };
        p.join("modeling_dream.py").is_file() && map.values().filter_map(|f| f.as_str()).all(|f| p.join(f).is_file())
    })
}

/// GGUF files in a folder and its subfolders (a few levels down, e.g. AI-Models\<model>\<quant>\).
fn ggufs_under(dir: &Path, depth: u32, out: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let p = e.path();
        if p.is_dir() {
            let skip = p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with('.'));
            if depth > 0 && !skip {
                ggufs_under(&p, depth - 1, out);
            }
        } else if p.extension().is_some_and(|x| x.eq_ignore_ascii_case("gguf")) {
            out.push(p);
        }
    }
}

/// The model folders scanned besides the project cache: your AI-Models folder, plus any you add.
pub fn model_dirs(extra: &[String]) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::env::var_os("USERPROFILE").map(|h| PathBuf::from(h).join("AI-Models")).into_iter().collect();
    v.extend(extra.iter().map(|s| PathBuf::from(s.trim())).filter(|p| !p.as_os_str().is_empty()));
    v
}

#[cfg(test)]
pub fn list(project_root: &Path, adapter_name: &str) -> Vec<ModelEntry> {
    list_with(project_root, adapter_name, &[])
}

/// Every model: the project cache plus `dirs` (the app passes model_dirs(): AI-Models + your folders).
pub fn list_with(project_root: &Path, adapter_name: &str, dirs: &[PathBuf]) -> Vec<ModelEntry> {
    let mut out = vec![
        ModelEntry { choice: "granite".into(), path: String::new(), adapter: false, label: "Granite · Base".into(),
                     desc: "Granite-4.2-8B, fully on the GPU".into(), vision: false, ctx_default: 0, ctx_max: 0, ctx_trained: 0, fast: false },
        ModelEntry { choice: "granite".into(), path: String::new(), adapter: true, label: "Granite · My adapter".into(),
                     desc: format!("Granite + your trained {adapter_name}"), vision: false, ctx_default: 0, ctx_max: 0, ctx_trained: 0, fast: false },
    ];
    let mut ggufs: Vec<PathBuf> = std::fs::read_dir(project_root.join(".cache").join("gguf"))
        .map(|rd| rd.flatten().map(|e| e.path()).filter(|p| p.is_file()).collect())
        .unwrap_or_default();
    for d in dirs {
        ggufs_under(d, 4, &mut ggufs);
    }
    ggufs.retain(|p| p.file_name().and_then(|n| n.to_str()).is_some_and(is_chat_gguf));
    // known models in the order above, then any others by name
    let rank = |p: &PathBuf| {
        let n = p.file_name().unwrap().to_string_lossy().to_ascii_lowercase();
        KNOWN_GGUF.iter().position(|(k, _, _)| n.starts_with(k)).unwrap_or(KNOWN_GGUF.len())
    };
    ggufs.sort_by_key(|p| (rank(p), p.clone()));
    for p in ggufs {
        let fname = p.file_name().unwrap().to_string_lossy().to_string();
        let (mut label, desc) = gguf_label(&fname);
        // show the quality level of known models kept in their own folders, and drop "-00001-of-00002"
        if let Some((_, n)) = split_part(&fname.to_ascii_lowercase()) {
            let tail = format!("-00001-of-{n:05}");
            label = label.replace(&tail, "");
        }
        if KNOWN_GGUF.iter().any(|(k, _, _)| fname.to_ascii_lowercase().starts_with(k)) {
            let q = fname.to_ascii_lowercase();
            if let Some(i) = q.find("ud-q").or_else(|| q.find("ud-iq")) {
                let quant: String = fname[i..].split(['-', '.']).take(2).collect::<Vec<_>>().join("-").to_uppercase();
                if !label.contains(&quant) { label = format!("{label} · {quant}"); }
            }
        }
        let vision = find_mmproj(&p).is_some();
        let (ctx_trained, ctx_default, ctx_max) = gguf_ctx_limits(&p);
        let fast = find_draft(&p).is_some();
        out.push(ModelEntry { choice: "gguf".into(), path: p.display().to_string(), adapter: false, label, desc, vision,
                              ctx_default, ctx_max, ctx_trained, fast });
    }
    let hub = project_root.join(".cache").join("huggingface").join("hub");
    for (folder, label, desc) in KNOWN_DIFFUSION {
        if let Some(p) = complete_snapshot(&hub, folder) {
            out.push(ModelEntry { choice: "diffusion".into(), path: p.display().to_string(), adapter: false,
                                  label: label.to_string(), desc: desc.to_string(), vision: false,
                                  ctx_default: 0, ctx_max: 0, ctx_trained: 0, fast: false });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn split_models_and_folders() {
        assert_eq!(split_part("qwen4-35b-a3b-abliterated-ud-q8_k_xl-00002-of-00002.gguf"), Some((2, 2)));
        assert_eq!(split_part("model.gguf"), None);
        assert!(is_chat_gguf("Qwen4-35B-A3B-abliterated-UD-Q8_K_XL-00001-of-00002.gguf"));
        assert!(!is_chat_gguf("Qwen4-35B-A3B-abliterated-UD-Q8_K_XL-00002-of-00002.gguf"));
        let root = std::env::temp_dir().join(format!("orbem-models-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let d = root.join("AI").join("Qwen4-35B-A3B-abliterated-GGUF").join("UD-Q8_K_XL");
        std::fs::create_dir_all(&d).unwrap();
        for f in ["Qwen4-35B-A3B-abliterated-UD-Q8_K_XL-00001-of-00002.gguf", "Qwen4-35B-A3B-abliterated-UD-Q8_K_XL-00002-of-00002.gguf", "mmproj-BF16.gguf"] {
            std::fs::write(d.join(f), b"x").unwrap();
        }
        let l = list_with(&root, "a", &[root.join("AI")]);
        let q: Vec<_> = l.iter().filter(|m| m.choice == "gguf").collect();
        assert_eq!(q.len(), 1, "only the first part is a model");
        assert_eq!(q[0].label, "Qwen4-35B-A3B Abliterated · UD-Q8_K_XL");
        assert!(q[0].vision, "the folder's mmproj is its image reader");
        let c = root.join("AI").join("Qwen4-35B-A3B-Cyber-GGUF").join("Q4_K_M");
        std::fs::create_dir_all(&c).unwrap();
        for f in ["Qwen4-35B-A3B-Cyber-Q4_K_M.gguf", "mmproj-Qwen4-35B-A3B-BF16.gguf"] {
            std::fs::write(c.join(f), b"x").unwrap();
        }
        let l = list_with(&root, "a", &[root.join("AI")]);
        assert!(l.iter().any(|m| m.label == "Qwen4-35B-A3B Cyber" && m.vision));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn finds_models_on_disk() {
        let root = std::env::temp_dir().join(format!("aicoder-models-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let g = root.join(".cache").join("gguf");
        std::fs::create_dir_all(&g).unwrap();
        for f in ["Qwen3.6-35B-A3B-Q4_K_M.gguf", "gemma-4-12b-it-qat-q4_0.gguf", "mmproj-gemma-4-12b-it.gguf", "mtp-Qwen3.6.gguf", "Qwen3.8-27B-Q4_K_M.gguf"] {
            std::fs::write(g.join(f), "x").unwrap();
        }
        // a diffusion model with one of its two shards missing doesn't count yet
        let snap = root.join(".cache/huggingface/hub/models--Dream-org--Dream-v0-Instruct-7B/snapshots/abc");
        std::fs::create_dir_all(&snap).unwrap();
        std::fs::write(snap.join("modeling_dream.py"), "").unwrap();
        std::fs::write(snap.join("model.safetensors.index.json"), r#"{"weight_map":{"a":"m1.safetensors","b":"m2.safetensors"}}"#).unwrap();
        std::fs::write(snap.join("m1.safetensors"), "").unwrap();
        let labels = |v: Vec<ModelEntry>| v.into_iter().map(|m| m.label).collect::<Vec<_>>();
        assert_eq!(labels(list(&root, "rft-v1")), ["Granite · Base", "Granite · My adapter", "Qwen3.8-27B", "Qwen3.6-35B-A3B", "Gemma 4 12B"]);
        std::fs::write(snap.join("m2.safetensors"), "").unwrap();
        let all = list(&root, "rft-v1");
        assert_eq!(all.last().unwrap().label, "Dream 7B");
        assert_eq!(all.last().unwrap().choice, "diffusion");
        // gemma has its image reader next to it; the Qwens don't here
        let vision: Vec<_> = all.iter().filter(|m| m.vision).map(|m| m.label.as_str()).collect();
        assert_eq!(vision, ["Gemma 4 12B"]);
        assert!(find_mmproj(&g.join("gemma-4-12b-it-qat-q4_0.gguf")).is_some());
        assert!(find_mmproj(&g.join("Qwen3.8-27B-Q4_K_M.gguf")).is_none());
        let _ = std::fs::remove_dir_all(root);
    }
    #[test]
    #[ignore] // reads the real Qwen4 file: cargo test -- --ignored live_gguf_ctx
    fn live_gguf_ctx() {
        let p = Path::new(r"C:\Users\infob\AI-Models\Qwen4-35B-A3B-abliterated-GGUF\UD-Q8_K_XL\Qwen4-35B-A3B-abliterated-UD-Q8_K_XL-00001-of-00002.gguf");
        let t = std::time::Instant::now();
        println!("trained ctx {:?} in {:?}; limits {:?}; vision {:?}", read_gguf_ctx(p), t.elapsed(), gguf_ctx_limits(p), find_mmproj(p));
        assert!(read_gguf_ctx(p).is_some());
        for m in list_with(Path::new(r"C:\no-project"), "a", &model_dirs(&[])).iter().filter(|m| m.choice == "gguf") {
            println!("{} | vision {} | ctx {} of {} | {}", m.label, m.vision, m.ctx_default, m.ctx_trained, m.path);
        }
    }
}

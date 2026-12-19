//! Documents: PDFs and large files the model searches instead of reading whole (RAG).
//! Text is split into overlapping chunks; each chunk gets an embedding from nomic-embed-text, run by a
//! small CPU-only llama-server (no GPU memory taken from the chat model). Search combines meaning
//! (cosine similarity) with keyword matches. Without the embedding model it falls back to keywords only.

use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

pub const EMBED_FILE: &str = "nomic-embed-text-v1.5.Q8_0.gguf";
const CHUNK: usize = 1200;
const OVERLAP: usize = 200;

pub fn embed_model(project_root: &str) -> PathBuf {
    Path::new(project_root).join(".cache").join("gguf").join("embed").join(EMBED_FILE)
}

/// Text from a PDF (pdf-extract).
pub fn pdf_text(bytes: &[u8]) -> Result<String, String> {
    let text = pdf_extract::extract_text_from_mem(bytes).map_err(|e| format!("could not read this PDF: {e}"))?;
    let text = text.replace('\u{0}', "");
    if text.trim().is_empty() {
        return Err("this PDF has no text layer (it may be scanned images); Orbem can't read it yet".into());
    }
    Ok(text)
}

/// Overlapping chunks of about CHUNK characters, cut at paragraph or sentence ends where possible.
pub fn chunks(text: &str) -> Vec<String> {
    let chars: Vec<char> = text.chars().collect();
    let mut out = vec![];
    let mut start = 0;
    while start < chars.len() {
        let mut end = (start + CHUNK).min(chars.len());
        if end < chars.len() {
            // prefer a paragraph break, then a sentence end, in the last third of the window
            let lo = start + CHUNK * 2 / 3;
            let window: String = chars[lo..end].iter().collect();
            if let Some(i) = window.rfind("\n\n").or_else(|| window.rfind(". ")).or_else(|| window.rfind('\n')) {
                end = lo + window[..i].chars().count() + 1;
            }
        }
        let piece: String = chars[start..end].iter().collect();
        let piece = piece.split_whitespace().collect::<Vec<_>>().join(" ");
        if !piece.is_empty() {
            out.push(piece);
        }
        if end >= chars.len() {
            break;
        }
        start = end.saturating_sub(OVERLAP).max(start + 1);
    }
    out
}

// ---- the embedding server (started on first use, CPU only) ----
struct Embedder {
    child: Child,
    port: u16,
}
fn embedder() -> &'static Mutex<Option<Embedder>> {
    static E: OnceLock<Mutex<Option<Embedder>>> = OnceLock::new();
    E.get_or_init(|| Mutex::new(None))
}

pub fn stop_embedder() {
    if let Some(mut e) = embedder().lock().unwrap().take() {
        let _ = e.child.kill();
        let _ = e.child.wait();
    }
}

fn embedder_port(project_root: &str) -> Result<u16, String> {
    let mut g = embedder().lock().unwrap();
    if let Some(e) = g.as_mut() {
        if matches!(e.child.try_wait(), Ok(None)) {
            return Ok(e.port);
        }
    }
    let model = embed_model(project_root);
    if !model.is_file() {
        return Err("the document search model is not downloaded".into());
    }
    let exe = crate::llama::server_exe(project_root);
    let port = std::net::TcpListener::bind("127.0.0.1:0").and_then(|l| l.local_addr()).map_err(|e| e.to_string())?.port();
    let mut cmd = Command::new(&exe);
    cmd.args(["-m", &model.display().to_string(), "--host", "127.0.0.1", "--port", &port.to_string(), "--embedding",
              "--pooling", "mean", "-c", "2048", "-b", "2048", "-ub", "2048", "-ngl", "0", "-t", "4", "--no-webui"])
        .current_dir(exe.parent().unwrap()).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000 | 0x0000_4000); // no window, below-normal priority
    }
    let child = cmd.spawn().map_err(|e| format!("could not start the document search model: {e}"))?;
    let t0 = Instant::now();
    loop {
        if let Ok(mut r) = ureq::get(&format!("http://127.0.0.1:{port}/health")).call() {
            if r.body_mut().read_to_string().is_ok_and(|b| b.contains("ok")) {
                break;
            }
        }
        if t0.elapsed() > Duration::from_secs(60) {
            return Err("the document search model did not start".into());
        }
        std::thread::sleep(Duration::from_millis(300));
    }
    *g = Some(Embedder { child, port });
    Ok(port)
}

/// Embeddings for some texts (nomic needs a task prefix: "search_document: " or "search_query: ").
pub fn embed(project_root: &str, texts: &[String]) -> Result<Vec<Vec<f32>>, String> {
    let port = embedder_port(project_root)?;
    let agent: ureq::Agent = ureq::Agent::config_builder().timeout_global(Some(Duration::from_secs(300))).build().into();
    let mut out = Vec::with_capacity(texts.len());
    for batch in texts.chunks(16) {
        let mut r = agent.post(&format!("http://127.0.0.1:{port}/v1/embeddings")).header("Content-Type", "application/json")
            .send(json!({"input": batch}).to_string()).map_err(|e| format!("embedding failed: {e}"))?;
        let v: Value = serde_json::from_str(&r.body_mut().read_to_string().map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
        let data = v["data"].as_array().ok_or("embedding failed: no data")?;
        for d in data {
            let e: Vec<f32> = d["embedding"].as_array().ok_or("embedding failed")?.iter().map(|x| x.as_f64().unwrap_or(0.0) as f32).collect();
            out.push(normalize(e));
        }
    }
    Ok(out)
}

fn normalize(mut v: Vec<f32>) -> Vec<f32> {
    let n = v.iter().map(|x| x * x).sum::<f32>().sqrt();
    if n > 0.0 {
        v.iter_mut().for_each(|x| *x /= n);
    }
    v
}

pub fn to_blob(v: &[f32]) -> Vec<u8> {
    v.iter().flat_map(|x| x.to_le_bytes()).collect()
}
pub fn from_blob(b: &[u8]) -> Vec<f32> {
    b.chunks_exact(4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect()
}

fn words(s: &str) -> Vec<String> {
    s.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| w.len() > 2).map(String::from).collect()
}

/// Rank chunks for a query: meaning (when embeddings exist) plus keyword overlap.
/// `chunks`: (document name, chunk index, text, embedding or empty).
pub fn rank<'a>(query: &str, qvec: Option<&[f32]>, chunks: &'a [(String, i64, String, Vec<f32>)], top: usize) -> Vec<&'a (String, i64, String, Vec<f32>)> {
    let qw = words(query);
    let mut scored: Vec<(f32, &(String, i64, String, Vec<f32>))> = chunks.iter().map(|c| {
        let cw = words(&c.2);
        let hits = qw.iter().filter(|w| cw.contains(w)).count() as f32;
        let kw = if qw.is_empty() { 0.0 } else { hits / qw.len() as f32 };
        let sem = match qvec {
            Some(q) if c.3.len() == q.len() => c.3.iter().zip(q).map(|(a, b)| a * b).sum::<f32>(),
            _ => 0.0,
        };
        (if qvec.is_some() { sem * 0.8 + kw * 0.2 } else { kw }, c)
    }).collect();
    scored.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));
    scored.into_iter().take(top).filter(|(s, _)| *s > 0.0).map(|(_, c)| c).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn chunking_overlaps_and_covers() {
        let text = (0..400).map(|i| format!("Sentence number {i} is here. ")).collect::<String>();
        let c = chunks(&text);
        assert!(c.len() > 5);
        assert!(c.iter().all(|p| p.chars().count() <= CHUNK + 5));
        assert!(c.last().unwrap().contains("399"));
    }
    #[test]
    fn keyword_ranking_without_embeddings() {
        let cs = vec![("a".to_string(), 0, "the cat sat on the mat".to_string(), vec![]),
                      ("b".to_string(), 1, "quarterly revenue grew by twelve percent".to_string(), vec![])];
        let r = rank("how much did revenue grow", None, &cs, 3);
        assert_eq!(r[0].0, "b");
        assert_eq!(to_blob(&[1.0, -2.5]).len(), 8);
        assert_eq!(from_blob(&to_blob(&[1.0, -2.5])), vec![1.0, -2.5]);
    }
    #[test]
    #[ignore] // starts the CPU embedding model: cargo test -- --ignored live_embed
    fn live_embed() {
        let root = r"C:\Users\infob\Documents\Claude\AI-Nerual-Network";
        let docs = ["The quarterly revenue rose 12% thanks to strong sales in Asia.", "Our cat sleeps on the windowsill all afternoon.", "Installation requires Windows 11 and 16 GB of RAM."];
        let v = embed(root, &docs.iter().map(|d| format!("search_document: {d}")).collect::<Vec<_>>()).unwrap();
        let cs: Vec<_> = docs.iter().zip(v).enumerate().map(|(i, (d, e))| ("doc".to_string(), i as i64, d.to_string(), e)).collect();
        let q = embed(root, &["search_query: how much money did the company make".to_string()]).unwrap().pop().unwrap();
        let r = rank("how much money did the company make", Some(&q), &cs, 3);
        println!("dims {} best: {}", q.len(), r[0].2);
        stop_embedder();
        assert!(r[0].2.contains("revenue"));
    }
}

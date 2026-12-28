//! GPU, CPU and RAM settings for llama.cpp models: what the machine has, which options the server gets,
//! and what a loaded model really uses.

use crate::settings::Settings;
use serde::Serialize;
use std::path::Path;
use std::process::Command;

const MIB: u64 = 1 << 20;

/// A graphics card as llama.cpp sees it. On Windows its free memory leaves out what other apps use.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Gpu {
    pub id: String,
    pub name: String,
    pub total_mib: u32,
    pub free_mib: u32,
}

fn quiet(mut c: Command) -> Option<String> {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    let o = c.stdin(std::process::Stdio::null()).output().ok()?;
    Some(format!("{}\n{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr)))
}

fn ask_server(exe: &Path, arg: &str) -> String {
    let mut c = Command::new(exe);
    c.arg(arg);
    if let Some(d) = exe.parent() {
        c.current_dir(d);
    }
    quiet(c).unwrap_or_default()
}

pub fn gpus(exe: &Path) -> Vec<Gpu> {
    parse_gpus(&ask_server(exe, "--list-devices"))
}

/// "  CUDA0: NVIDIA GeForce RTX 3060 (12287 MiB, 10705 MiB free)"
fn parse_gpus(text: &str) -> Vec<Gpu> {
    let from = text.find("Available devices:").unwrap_or(text.len());
    text[from..].lines().filter_map(|l| {
        let (id, rest) = l.trim().split_once(": ")?;
        let (name, mem) = rest.rsplit_once(" (")?;
        let (total, free) = mem.strip_suffix(" MiB free)")?.split_once(" MiB, ")?;
        Some(Gpu { id: id.into(), name: name.into(), total_mib: total.parse().ok()?, free_mib: free.parse().ok()? })
    }).collect()
}

/// GPU memory the PC assistant's model takes (MiB). llama.cpp doesn't see it on Windows, so the big model has to leave it free.
static ASSISTANT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
pub fn set_assistant_mib(n: u32) {
    ASSISTANT.store(n, std::sync::atomic::Ordering::SeqCst);
}
/// The settings the big model is placed with while the assistant's model is loaded: the memory llama.cpp keeps free
/// is what other programs really use now, less what it already counts as taken itself, and a little headroom.
pub fn beside_assistant(s: &Settings, exe: &Path) -> Settings {
    let n = ASSISTANT.load(std::sync::atomic::Ordering::SeqCst);
    if n == 0 {
        return s.clone();
    }
    let seen = gpus(exe).first().map(|g| g.total_mib.saturating_sub(g.free_mib));
    Settings { gguf_gpu_margin_mib: margin(s.gguf_gpu_margin_mib, n, gpu_used().first().copied(), seen), ..s.clone() }
}
fn margin(own: u32, assistant: u32, used: Option<u32>, seen: Option<u32>) -> u32 {
    match (used, seen) {
        (Some(u), Some(t)) => own.max((u + 500).saturating_sub(t)),
        _ => own + assistant,
    }
}
/// Really free memory on the fullest-free card, other programs counted (MiB).
pub fn free_mib(exe: &Path) -> u32 {
    let used = gpu_used();
    gpus(exe).iter().enumerate().map(|(i, g)| used.get(i).map_or(g.free_mib, |u| g.free_mib.min(g.total_mib.saturating_sub(*u)))).max().unwrap_or(0)
}

/// GPU memory in use by everything on the machine, per NVIDIA card (MiB).
pub fn gpu_used() -> Vec<u32> {
    let mut c = Command::new("nvidia-smi");
    c.args(["--query-gpu=memory.used", "--format=csv,noheader,nounits"]);
    let text = quiet(c).unwrap_or_default();
    // one unreadable card would shift the others, so all or nothing
    text.lines().map(str::trim).filter(|l| !l.is_empty()).map(|l| l.parse().ok()).collect::<Option<Vec<u32>>>().unwrap_or_default()
}

/// (total, free) RAM in MiB; in a container, the container's own limit.
pub fn ram() -> (u32, u32) {
    #[cfg(windows)]
    {
        use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
        let mut m = MEMORYSTATUSEX { dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
        if unsafe { GlobalMemoryStatusEx(&mut m) }.is_ok() {
            return ((m.ullTotalPhys / MIB) as u32, (m.ullAvailPhys / MIB) as u32);
        }
        (0, 0)
    }
    #[cfg(not(windows))]
    {
        let read = |p: &str| std::fs::read_to_string(p).unwrap_or_default();
        let info = read("/proc/meminfo");
        let kib = |key: &str| info.lines().find_map(|l| l.strip_prefix(key)?.trim().strip_suffix(" kB")?.parse::<u64>().ok()).unwrap_or(0);
        let (mut total, mut free) = (kib("MemTotal:") * 1024, kib("MemAvailable:") * 1024);
        if let Ok(max) = read("/sys/fs/cgroup/memory.max").trim().parse::<u64>() {
            let used = read("/sys/fs/cgroup/memory.current").trim().parse::<u64>().unwrap_or(0);
            // file cache counts as used there, but it is given back when needed
            let cache = read("/sys/fs/cgroup/memory.stat").lines().find_map(|l| l.strip_prefix("inactive_file ")?.parse::<u64>().ok()).unwrap_or(0);
            if max < total {
                total = max;
                free = free.min(max.saturating_sub(used.saturating_sub(cache)));
            }
        }
        ((total / MIB) as u32, (free / MIB) as u32)
    }
}

pub fn threads() -> u32 {
    std::thread::available_parallelism().map_or(1, |n| n.get() as u32)
}

/// Size of a GGUF model on disk in MiB, all parts of a split file together.
pub fn model_mib(gguf: &Path) -> u32 {
    let size = |p: &Path| std::fs::metadata(p).map_or(0, |m| m.len());
    let name = gguf.file_name().and_then(|n| n.to_str()).unwrap_or("");
    let bytes = match (crate::models::split_part(name), name.rfind("-of-")) {
        (Some((_, parts)), Some(of)) if of >= 5 => (1..=parts)
            .map(|i| size(&gguf.with_file_name(format!("{}{i:05}{}", &name[..of - 5], &name[of..])))).sum(),
        _ => size(gguf),
    };
    (bytes / MIB) as u32
}

/// The server options that come from the settings.
#[derive(Debug, PartialEq)]
pub struct Plan {
    pub args: Vec<String>,
    /// RAM for the prompt cache after the RAM limit was applied (MiB)
    pub cache_mib: u32,
}

/// Whether `plan` has to know the graphics cards.
pub fn needs_gpus(s: &Settings) -> bool {
    s.hw_mode != "cpu" && (s.hw_gpu_limit_mib > 0 || s.hw_ram_limit_mib > 0 || !s.hw_gpus.is_empty())
}

fn gb(mib: u32) -> String {
    format!("{:.1} GB", mib as f64 / 1024.0)
}

pub fn plan(s: &Settings, all: &[Gpu], model_mib: u32, load_mode: bool) -> Result<Plan, String> {
    let mut a: Vec<String> = vec![];
    let mut add = |x: &[&str]| a.extend(x.iter().map(|x| x.to_string()));
    let kv = s.hw_kv_type.as_str();
    add(&["-ctk", kv, "-ctv", kv]);
    let picked: Vec<&Gpu> = all.iter().filter(|g| s.hw_gpus.contains(&g.id)).collect();
    // a card that is gone (another PC, a driver change) must not keep the model from loading
    let used: Vec<&Gpu> = if picked.is_empty() { all.iter().collect() } else { picked };
    let cpu = s.hw_mode == "cpu";
    if !cpu && used.len() < all.len() {
        add(&["--device", &used.iter().map(|g| g.id.as_str()).collect::<Vec<_>>().join(",")]);
    }
    // what llama.cpp should leave free on each card, so that it uses at most the limit
    let leave = |g: &Gpu| match s.hw_gpu_limit_mib {
        0 => s.gguf_gpu_margin_mib,
        n => s.gguf_gpu_margin_mib.max(g.free_mib.saturating_sub(n)),
    };
    // the least that has to stay in RAM
    let mut in_ram = 0;
    match s.hw_mode.as_str() {
        "cpu" => {
            add(&["--device", "none", "--no-mmproj-offload", "--fit", "off"]);
            in_ram = model_mib;
        }
        "gpu" => add(&["-ngl", "all", "--fit", "off"]),
        "custom" => add(&["-ngl", &s.gguf_layers_now().to_string(), "--fit", "off"]),
        _ => {
            let target = if s.hw_gpu_limit_mib == 0 || used.is_empty() { s.gguf_gpu_margin_mib.to_string() }
                else { used.iter().map(|g| leave(g).to_string()).collect::<Vec<_>>().join(",") };
            add(&["--fit", "on", "--fit-target", &target]);
            if s.hw_ram_limit_mib > 0 {
                in_ram = model_mib.saturating_sub(used.iter().map(|g| g.free_mib.saturating_sub(leave(g))).sum());
            }
        }
    }
    if !cpu && s.hw_kv_place == "ram" {
        add(&["--no-kv-offload"]);
    }
    let mut cache_mib = s.hw_cache_ram_mib;
    if s.hw_ram_limit_mib > 0 {
        if in_ram > s.hw_ram_limit_mib {
            return Err(over("RAM", in_ram, s.hw_ram_limit_mib));
        }
        // the cache is the part that can shrink; 1 GB stays for the chat itself and working memory
        cache_mib = cache_mib.min(s.hw_ram_limit_mib.saturating_sub(in_ram + 1024));
    }
    add(&["--cache-ram", &cache_mib.to_string()]);
    match (s.hw_ram_mode.as_str(), load_mode) {
        ("lock", true) => add(&["--load-mode", "mmap+mlock"]),
        ("lock", false) => add(&["--mlock"]),
        ("full", true) => add(&["--load-mode", "none"]),
        ("full", false) => add(&["--no-mmap"]),
        _ => {}
    }
    if s.hw_threads > 0 {
        let n = s.hw_threads.to_string();
        add(&["-t", &n, "-tb", &n]);
    }
    match s.hw_priority.as_str() {
        "low" => add(&["--prio", "-1"]),
        "high" => add(&["--prio", "1"]),
        _ => {}
    }
    Ok(Plan { args: a, cache_mib })
}

/// llama.cpp renamed its loading options; ask only when a setting needs them.
pub fn has_load_mode(exe: &Path, s: &Settings) -> bool {
    s.hw_ram_mode != "auto" && ask_server(exe, "--help").contains("--load-mode")
}

fn over(what: &str, needs: u32, limit: u32) -> String {
    let other = if what == "RAM" { "let more of it run on the GPU" } else { "choose Automatic, so the rest runs on the CPU" };
    format!("This model needs about {} of {what}, more than your limit of {}. Raise the limit in Settings → GPU, CPU & RAM, {other}, \
        or pick a smaller model or context window.", gb(needs), gb(limit))
}

/// Memory a loaded model takes, from the server's log (MiB).
#[derive(Debug, Default, Clone, PartialEq)]
pub struct Use {
    pub gpus: std::collections::BTreeMap<String, f64>,
    pub ram: f64,
}

/// Adds up lines like "load_tensors:   CPU_Mapped model buffer size =  4686.50 MiB".
pub fn parse_use(log: &str) -> Use {
    let mut u = Use::default();
    for l in log.lines() {
        let Some((left, size)) = l.split_once("buffer size =") else { continue };
        let Some(mib) = size.trim().strip_suffix("MiB").and_then(|n| n.trim().parse::<f64>().ok()) else { continue };
        let Some(dev) = left.rsplit(": ").next().and_then(|d| d.split_whitespace().next()) else { continue };
        if dev.starts_with("CPU") || dev.ends_with("_Host") {
            u.ram += mib;
        } else {
            *u.gpus.entry(dev.to_string()).or_default() += mib;
        }
    }
    u
}

impl Use {
    pub fn gpu(&self) -> f64 {
        self.gpus.values().sum()
    }
    /// After loading: the real numbers against the limits. A little over is rounding, not a broken limit.
    pub fn check(&self, s: &Settings, cache_mib: u32) -> Result<(), String> {
        let ram = self.ram.ceil() as u32 + cache_mib;
        if s.hw_ram_limit_mib > 0 && ram as f64 > s.hw_ram_limit_mib as f64 * 1.05 {
            return Err(over("RAM", ram, s.hw_ram_limit_mib));
        }
        let most = self.gpus.values().fold(0.0, |a: f64, b| a.max(*b)).ceil() as u32;
        if s.hw_gpu_limit_mib > 0 && most as f64 > s.hw_gpu_limit_mib as f64 * 1.1 {
            return Err(over("GPU memory", most, s.hw_gpu_limit_mib));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gpu(n: u32, free: u32) -> Gpu {
        Gpu { id: format!("CUDA{n}"), name: "Card".into(), total_mib: 12_287, free_mib: free }
    }
    fn args(s: &Settings, g: &[Gpu], model: u32) -> String {
        plan(s, g, model, true).unwrap().args.join(" ")
    }

    #[test]
    fn defaults_start_the_model_as_before() {
        let s = Settings::default();
        assert!(!needs_gpus(&s));
        assert_eq!(args(&s, &[], 0), "-ctk q8_0 -ctv q8_0 --fit on --fit-target 1536 --cache-ram 2048");
    }

    #[test]
    fn every_place_to_run() {
        let mut s = Settings { hw_mode: "cpu".into(), hw_threads: 6, hw_priority: "low".into(), hw_kv_place: "ram".into(), ..Default::default() };
        assert_eq!(args(&s, &[], 0), "-ctk q8_0 -ctv q8_0 --device none --no-mmproj-offload --fit off --cache-ram 2048 -t 6 -tb 6 --prio -1");
        s = Settings { hw_mode: "gpu".into(), hw_kv_place: "ram".into(), hw_kv_type: "f16".into(), hw_ram_mode: "lock".into(), ..Default::default() };
        assert_eq!(args(&s, &[], 0), "-ctk f16 -ctv f16 -ngl all --fit off --no-kv-offload --cache-ram 2048 --load-mode mmap+mlock");
        assert!(plan(&s, &[], 0, false).unwrap().args.contains(&"--mlock".to_string()), "older llama.cpp");
        s = Settings { hw_mode: "custom".into(), gguf_path: "/m/a.gguf".into(), ..Default::default() };
        s.gguf_layers_by_model.insert("a.gguf".into(), 24);
        assert!(args(&s, &[], 0).contains("-ngl 24 --fit off"));
        s.gguf_path = "/m/b.gguf".into();
        assert!(args(&s, &[], 0).contains("-ngl 0 "), "layers belong to one model");
    }

    #[test]
    fn the_big_model_leaves_room_for_the_assistant() {
        // 4,700 in use (desktop and assistant), of which llama.cpp sees 1,036
        assert_eq!(margin(1536, 3_600, Some(4_700), Some(1_036)), 4_164);
        assert_eq!(margin(1536, 3_600, Some(1_200), Some(1_036)), 1536, "never less than the user's own choice");
        assert_eq!(margin(1536, 3_600, None, Some(1_036)), 5_136, "no way to measure: add what it needs");
    }

    #[test]
    fn gpu_limit_and_choice() {
        let s = Settings { hw_gpu_limit_mib: 4096, ..Default::default() };
        assert!(needs_gpus(&s));
        assert!(args(&s, &[gpu(0, 10_705)], 0).contains("--fit-target 6609 "), "10,705 free - 4,096 to use");
        assert!(args(&s, &[gpu(0, 5_000)], 0).contains("--fit-target 1536 "), "the headroom stays the minimum");
        let two = [gpu(0, 10_000), gpu(1, 8_000)];
        assert!(args(&s, &two, 0).contains("--fit-target 5904,3904 "));
        let one = Settings { hw_gpus: vec!["CUDA1".into()], ..s.clone() };
        assert!(args(&one, &two, 0).contains("--device CUDA1 --fit on --fit-target 3904 "));
        // a card that no longer exists is ignored
        let gone = Settings { hw_gpus: vec!["CUDA7".into()], ..Default::default() };
        assert!(!args(&gone, &two, 0).contains("--device"));
    }

    #[test]
    fn ram_limit_shrinks_the_cache_first_and_then_refuses() {
        let mut s = Settings { hw_mode: "cpu".into(), hw_ram_limit_mib: 8192, ..Default::default() };
        assert_eq!(plan(&s, &[], 4000, true).unwrap().cache_mib, 2048);
        assert_eq!(plan(&s, &[], 6144, true).unwrap().cache_mib, 1024);
        assert_eq!(plan(&s, &[], 8000, true).unwrap().cache_mib, 0);
        let e = plan(&s, &[], 20_480, true).unwrap_err();
        assert!(e.contains("20.0 GB of RAM") && e.contains("8.0 GB"), "{e}");
        // on Automatic, what fits on the GPU doesn't count
        s.hw_mode = "auto".into();
        assert!(plan(&s, &[gpu(0, 10_000)], 16_000, true).is_ok());
        assert!(plan(&s, &[gpu(0, 10_000)], 20_000, true).is_err());
    }

    #[test]
    fn reads_what_llama_cpp_reports() {
        let g = parse_gpus("0.0 I load_backend: loaded CUDA backend\nAvailable devices:\n  CUDA0: NVIDIA GeForce RTX 3060 (12287 MiB, 10705 MiB free)\n  Vulkan0: AMD Radeon(TM) Graphics (32310 MiB, 31000 MiB free)\n");
        assert_eq!(g[0], Gpu { id: "CUDA0".into(), name: "NVIDIA GeForce RTX 3060".into(), total_mib: 12287, free_mib: 10705 });
        assert_eq!((g.len(), g[1].name.as_str()), (2, "AMD Radeon(TM) Graphics"));
        assert!(parse_gpus("error: unknown argument").is_empty());
        // a real log of an 8B model with 13 of 41 layers on the GPU
        let u = parse_use("0.01.201.437 I load_tensors: offloaded 13/41 layers to GPU
0.01.201.441 I load_tensors:   CPU_Mapped model buffer size =  4686.50 MiB
0.01.201.443 I load_tensors:        CUDA0 model buffer size =  2192.27 MiB
0.03.142.809 I llama_context:  CUDA_Host  output buffer size =     0.77 MiB
0.03.176.651 I llama_kv_cache:        CPU KV buffer size =   238.00 MiB
0.03.206.546 I llama_kv_cache:      CUDA0 KV buffer size =   102.00 MiB
0.03.248.368 I sched_reserve:      CUDA0 compute buffer size =   143.08 MiB
0.03.248.373 I sched_reserve:  CUDA_Host compute buffer size =    36.02 MiB");
        assert!((u.gpu() - 2437.35).abs() < 0.01 && (u.ram - 4961.29).abs() < 0.01, "{u:?}");
        let s = Settings { hw_ram_limit_mib: 7168, hw_gpu_limit_mib: 2400, ..Default::default() };
        assert!(u.check(&s, 2048).is_ok());
        assert!(u.check(&Settings { hw_ram_limit_mib: 6144, ..s.clone() }, 2048).unwrap_err().contains("RAM"));
        assert!(u.check(&Settings { hw_gpu_limit_mib: 2000, ..s }, 2048).unwrap_err().contains("GPU memory"));
    }

    #[test]
    fn adds_up_split_models_and_reads_this_machine() {
        let d = std::env::temp_dir().join(format!("orbem-hw-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&d).unwrap();
        for i in 1..=2 {
            std::fs::write(d.join(format!("Big-Q4-{i:05}-of-00002.gguf")), vec![0u8; 3 << 20]).unwrap();
        }
        assert_eq!(model_mib(&d.join("Big-Q4-00001-of-00002.gguf")), 6);
        assert_eq!(model_mib(&d.join("missing.gguf")), 0);
        let _ = std::fs::remove_dir_all(d);
        let (total, free) = ram();
        assert!(total > 500 && free <= total && threads() >= 1);
    }
}

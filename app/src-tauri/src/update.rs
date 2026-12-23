//! The Update button: looks at the newest GitHub release and swaps the program file. The repository is private,
//! so everything goes through the user's own GitHub CLI; nothing is installed without a matching SHA-256.

use serde::Serialize;
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::Command;

const REPO: &str = "XbinaryzeroX/orbem";
pub const CURRENT: &str = env!("CARGO_PKG_VERSION");

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Release {
    pub tag: String,
    pub newer: bool,
    pub notes: String,
    pub size: u64,
    #[serde(skip)]
    asset: String,
    #[serde(skip)]
    sha256: String,
}

fn gh(args: &[&str]) -> Result<Vec<u8>, String> {
    let mut c = Command::new("gh");
    c.args(args).stdin(std::process::Stdio::null()).env("GH_PROMPT_DISABLED", "1").env("GH_NO_UPDATE_NOTIFIER", "1");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    let o = c.output().map_err(|_| "Updates need GitHub CLI. Install it from cli.github.com, then run: gh auth login")?;
    if o.status.success() {
        return Ok(o.stdout);
    }
    let why = String::from_utf8_lossy(&o.stderr).trim().to_string();
    Err(if why.contains("auth login") || why.contains("401") || why.contains("404") {
        "GitHub didn't let Orbem see its releases. In a terminal, run gh auth login with the account that owns Orbem.".into()
    } else {
        format!("GitHub didn't answer: {}", why.lines().next().unwrap_or("no details"))
    })
}

fn version(s: &str) -> Option<(u32, u32, u32)> {
    let mut p = s.strip_prefix('v').unwrap_or(s).split('.').map(|n| n.parse().ok());
    let v = (p.next()??, p.next()??, p.next()??);
    p.next().is_none().then_some(v)
}

/// Picks this system's file from GitHub's answer about the latest release.
fn read_release(v: &Value, windows: bool, current: &str) -> Result<Release, String> {
    let tag = v["tag_name"].as_str().unwrap_or("");
    let latest = version(tag).filter(|_| tag.starts_with('v')).ok_or("GitHub returned an unexpected version number")?;
    let asset = format!("orbem-{tag}-{}", if windows { "windows-x64.exe" } else { "linux-x64.tar.gz" });
    let newer = Some(latest) > version(current);
    let found = v["assets"].as_array().into_iter().flatten().find(|a| a["name"] == asset.as_str());
    let sha256 = found.and_then(|a| a["digest"].as_str()?.strip_prefix("sha256:")).filter(|h| h.len() == 64).unwrap_or("").to_string();
    if newer && sha256.is_empty() {
        return Err(format!("Orbem {tag} is out, but its {} file isn't ready yet. Try again later.", if windows { "Windows" } else { "Ubuntu" }));
    }
    Ok(Release { tag: tag.into(), newer, notes: v["body"].as_str().unwrap_or("").into(), size: found.and_then(|a| a["size"].as_u64()).unwrap_or(0), asset, sha256 })
}

pub fn check() -> Result<Release, String> {
    let v = gh(&["api", "--hostname", "github.com", &format!("repos/{REPO}/releases/latest")])?;
    read_release(&serde_json::from_slice(&v).map_err(|e| e.to_string())?, cfg!(windows), CURRENT)
}

pub fn sha256(file: &Path) -> Result<String, String> {
    use sha2::{Digest, Sha256};
    let mut f = std::fs::File::open(file).map_err(|e| e.to_string())?;
    let mut h = Sha256::new();
    std::io::copy(&mut f, &mut h).map_err(|e| e.to_string())?;
    Ok(h.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

fn beside(exe: &Path, extra: &str) -> PathBuf {
    let mut n = exe.file_name().unwrap_or_default().to_os_string();
    n.push(extra);
    exe.with_file_name(n)
}

/// Puts `new` where `exe` is and keeps the old one as .bak. A running program can be renamed, not overwritten.
fn swap(new: &Path, exe: &Path) -> Result<(), String> {
    let bak = beside(exe, ".bak");
    let _ = std::fs::remove_file(&bak);
    std::fs::rename(exe, &bak).map_err(|e| format!("could not set the old version aside: {e}"))?;
    std::fs::rename(new, exe).map_err(|e| {
        let _ = std::fs::rename(&bak, exe);
        format!("could not put the new version in place: {e}")
    })
}

/// Downloads the latest release next to the running program, checks it and swaps it in. Returns its tag.
pub fn install() -> Result<String, String> {
    if cfg!(debug_assertions) {
        return Err("This is a development build. Build it again to update it.".into());
    }
    let r = check()?;
    if !r.newer {
        return Err(format!("Orbem {CURRENT} is already the latest version."));
    }
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let dir = exe.with_file_name(format!(".orbem-update-{}", std::process::id()));
    std::fs::create_dir_all(&dir).map_err(|e| format!("Orbem can't write to its own folder: {e}"))?;
    let done = (|| {
        let file = dir.join(&r.asset);
        gh(&["release", "download", &r.tag, "--repo", &format!("github.com/{REPO}"), "--pattern", &r.asset, "--output", &file.display().to_string(), "--clobber"])?;
        if sha256(&file)? != r.sha256 {
            return Err("The download was damaged, so nothing was changed. Try again.".into());
        }
        let new = if cfg!(windows) { file } else {
            let ok = Command::new("tar").arg("-xzf").arg(&file).arg("-C").arg(&dir).arg("orbem/orbem").status().is_ok_and(|s| s.success());
            if !ok {
                return Err("could not unpack the new version".to_string());
            }
            dir.join("orbem").join("orbem")
        };
        swap(&new, &exe)
    })();
    let _ = std::fs::remove_dir_all(&dir);
    done.map(|_| r.tag)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn finds_the_right_file_and_only_newer_versions() {
        let hash = "a".repeat(64);
        let v = json!({"tag_name": "v0.10.0", "body": "New", "assets": [
            {"name": "orbem-v0.10.0-windows-x64.exe", "digest": format!("sha256:{hash}"), "size": 5}, {"name": "update.ps1", "digest": "sha256:00"}]});
        let r = read_release(&v, true, "0.9.9").unwrap();
        assert!(r.newer && r.sha256 == hash && r.size == 5, "0.10 is newer than 0.9");
        assert!(!read_release(&v, true, "0.10.0").unwrap().newer);
        assert!(!read_release(&v, true, "0.11.0").unwrap().newer);
        assert!(read_release(&v, false, "0.9.9").unwrap_err().contains("Ubuntu"), "no Linux file yet");
        assert!(read_release(&json!({"tag_name": "nightly"}), true, "0.9.9").is_err());
    }

    #[test]
    fn swaps_and_keeps_a_way_back() {
        let d = std::env::temp_dir().join(format!("orbem-upd-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&d).unwrap();
        let (exe, new, bak) = (d.join("orbem.exe"), d.join("new"), d.join("orbem.exe.bak"));
        std::fs::write(&exe, "old").unwrap();
        std::fs::write(&bak, "older").unwrap();
        std::fs::write(&new, "abc").unwrap();
        assert_eq!(sha256(&new).unwrap(), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
        swap(&new, &exe).unwrap();
        assert_eq!((std::fs::read_to_string(&exe).unwrap(), std::fs::read_to_string(&bak).unwrap()), ("abc".into(), "old".into()));
        assert!(swap(&d.join("missing"), &exe).is_err());
        assert_eq!(std::fs::read_to_string(&exe).unwrap(), "abc", "a failed swap puts the old one back");
        let _ = std::fs::remove_dir_all(d);
    }
}

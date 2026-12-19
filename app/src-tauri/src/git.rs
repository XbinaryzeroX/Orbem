//! Read-only git helpers for the Code Review page: status and diff of a folder. Uses the `git`
//! already installed on the PC; never changes the repository.

use serde::Serialize;
use std::path::Path;
use std::process::Command;

#[derive(Debug, Clone, Serialize)]
pub struct FileChange {
    /// git's two-letter status, e.g. " M", "A ", "??"
    pub status: String,
    pub path: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct RepoStatus {
    pub is_repo: bool,
    pub root: String,
    pub branch: String,
    pub files: Vec<FileChange>,
    pub error: Option<String>,
}

fn git(dir: &Path, args: &[&str]) -> Result<String, String> {
    let mut c = Command::new("git");
    c.arg("-C").arg(dir).args(args);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000);
    }
    let out = c.output().map_err(|e| format!("git is not available: {e}"))?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).trim().to_string());
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

/// Parse `git status --porcelain=v1` output.
pub fn parse_porcelain(s: &str) -> Vec<FileChange> {
    s.lines()
        .filter(|l| l.len() > 3)
        .map(|l| FileChange { status: l[..2].to_string(), path: l[3..].trim_matches('"').to_string() })
        .collect()
}

pub fn status(folder: &str) -> RepoStatus {
    let dir = Path::new(folder.trim());
    let mut st = RepoStatus { is_repo: false, root: String::new(), branch: String::new(), files: vec![], error: None };
    if !dir.is_dir() {
        st.error = Some(format!("folder not found: {folder}"));
        return st;
    }
    match git(dir, &["rev-parse", "--show-toplevel"]) {
        Ok(root) => {
            st.is_repo = true;
            st.root = root.trim().replace('/', "\\");
        }
        Err(e) => {
            st.error = Some(if e.contains("not a git repository") { "This folder isn't a git repository.".into() } else { e });
            return st;
        }
    }
    st.branch = git(dir, &["branch", "--show-current"]).map(|b| b.trim().to_string()).unwrap_or_default();
    match git(dir, &["status", "--porcelain=v1", "--untracked-files=all"]) {
        Ok(s) => st.files = parse_porcelain(&s),
        Err(e) => st.error = Some(e),
    }
    st
}

/// The changes to review: `working` = uncommitted changes (staged + unstaged, plus the content of
/// small new files), `last` = the last commit. Capped at 120k characters.
pub fn diff(folder: &str, scope: &str) -> Result<String, String> {
    let dir = Path::new(folder.trim());
    let mut out = match scope {
        "last" => git(dir, &["show", "--stat", "--patch", "--format=commit %H%nAuthor: %an%nDate: %ad%n%n%s%n%n%b", "HEAD"])?,
        _ => {
            let mut d = git(dir, &["diff", "HEAD", "--stat", "--patch"]).or_else(|_| git(dir, &["diff", "--stat", "--patch"]))?;
            // untracked files aren't in `git diff`: include small text ones
            for f in parse_porcelain(&git(dir, &["status", "--porcelain=v1", "--untracked-files=all"])?).into_iter().filter(|f| f.status == "??") {
                let p = dir.join(&f.path);
                if let Ok(meta) = std::fs::metadata(&p) {
                    if meta.len() < 60_000 {
                        if let Ok(text) = std::fs::read_to_string(&p) {
                            d.push_str(&format!("\n--- /dev/null\n+++ b/{} (new file)\n{}\n", f.path, text.lines().map(|l| format!("+{l}")).collect::<Vec<_>>().join("\n")));
                        }
                    }
                }
            }
            d
        }
    };
    if out.trim().is_empty() {
        return Err("no changes to review".into());
    }
    if out.chars().count() > 120_000 {
        out = out.chars().take(120_000).collect::<String>() + "\n[diff truncated at 120k characters]";
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn porcelain() {
        let f = parse_porcelain(" M src/main.rs\n?? new file.txt\nA  \"quoted name.rs\"\n");
        assert_eq!(f.len(), 3);
        assert_eq!((f[0].status.as_str(), f[0].path.as_str()), (" M", "src/main.rs"));
        assert_eq!(f[1].path, "new file.txt");
        assert_eq!(f[2].path, "quoted name.rs");
    }

    #[test]
    fn status_of_non_repo_and_repo() {
        let dir = std::env::temp_dir().join(format!("aicoder-git-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let s = status(&dir.display().to_string());
        assert!(!s.is_repo && s.error.is_some());
        if git(&dir, &["init", "-q"]).is_ok() {
            std::fs::write(dir.join("a.txt"), "hello\n").unwrap();
            let s = status(&dir.display().to_string());
            assert!(s.is_repo);
            assert_eq!(s.files[0].status, "??");
            let d = diff(&dir.display().to_string(), "working").unwrap();
            assert!(d.contains("+hello"));
        }
        let _ = std::fs::remove_dir_all(dir);
    }
}

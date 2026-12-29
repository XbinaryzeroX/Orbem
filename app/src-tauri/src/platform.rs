//! The few process calls that differ between Windows and Linux.

use std::process::Command;

/// The user's home folder.
pub fn home() -> Option<std::ffi::OsString> {
    std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" })
}

/// PowerShell: Windows PowerShell on Windows, PowerShell 7 (`pwsh`) elsewhere. On Linux the command leads
/// its own process group, so `kill_tree` can end everything it started. PowerShell 7 colours its output even
/// when nothing can show colours; NO_COLOR keeps those codes out of the terminal and out of what models read.
pub fn powershell() -> Command {
    if cfg!(windows) {
        return Command::new("powershell.exe");
    }
    let mut c = grouped("pwsh");
    c.env("NO_COLOR", "1");
    c
}

pub fn grouped(program: &str) -> Command {
    #[allow(unused_mut)]
    let mut c = Command::new(program);
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        c.process_group(0);
    }
    c
}

/// Ends a process and everything it started.
pub fn kill_tree(pid: u32) -> Command {
    let mut c;
    if cfg!(windows) {
        c = Command::new("taskkill");
        c.args(["/T", "/F", "/PID", &pid.to_string()]);
    } else {
        c = Command::new("kill");
        c.args(["-KILL", "--", &format!("-{pid}")]);
    }
    c
}

#[cfg(all(test, not(windows)))]
mod tests {
    #[test]
    fn powershell_output_has_no_colour_codes() {
        let o = super::powershell().args(["-NoLogo", "-NoProfile", "-NonInteractive", "-Command", "Get-Location; Get-Item /no/such/file"]).output().unwrap();
        let text = String::from_utf8_lossy(&[o.stdout, o.stderr].concat()).into_owned();
        assert!(text.contains("Path") && text.contains("/no/such/file"), "{text:?}");
        assert!(!text.contains('\x1b'), "{text:?}");
    }
}

/// Test paths are written the Windows way; off Windows, C:\x\y becomes /x/y.
#[cfg(test)]
pub fn test_path(p: &str) -> String {
    if cfg!(windows) { p.to_string() } else { p[2..].replace('\\', "/") }
}

/// Opens a folder in the file manager.
pub fn open_folder() -> Command {
    Command::new(if cfg!(windows) { "explorer.exe" } else { "xdg-open" })
}

/// Opens one of Orbem's own help links in the user's browser.
pub fn open_link(url: &str) -> Result<(), String> {
    let mut c = Command::new(if cfg!(windows) { "rundll32.exe" } else { "xdg-open" });
    if cfg!(windows) {
        c.arg("url.dll,FileProtocolHandler");
    }
    c.arg(url).spawn().map(|_| ()).map_err(|e| e.to_string())
}

//! The few process calls that differ between Windows and Linux.

use std::process::Command;

/// The user's home folder.
pub fn home() -> Option<std::ffi::OsString> {
    std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" })
}

/// PowerShell: Windows PowerShell on Windows, PowerShell 7 (`pwsh`) elsewhere. On Linux the command leads
/// its own process group, so `kill_tree` can end everything it started.
pub fn powershell() -> Command {
    if cfg!(windows) { Command::new("powershell.exe") } else { grouped("pwsh") }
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

/// Test paths are written the Windows way; off Windows, C:\x\y becomes /x/y.
#[cfg(test)]
pub fn test_path(p: &str) -> String {
    if cfg!(windows) { p.to_string() } else { p[2..].replace('\\', "/") }
}

/// Opens a folder in the file manager.
pub fn open_folder() -> Command {
    Command::new(if cfg!(windows) { "explorer.exe" } else { "xdg-open" })
}

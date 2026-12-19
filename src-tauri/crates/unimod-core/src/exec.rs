//! Hidden process launch for standalone trainers (execution mode 1, REA §6).
//!
//! Trainers are GUI apps: they are started with `CREATE_NO_WINDOW` and
//! `SW_HIDE` so no trainer window ever appears — the user drives them purely
//! through the app and the overlay via synthesized hotkeys.

use crate::error::{CoreError, Result};
use std::path::Path;

/// Quote one argument for the Windows command-line parser.
pub fn quote_arg(arg: &str) -> String {
    if !arg.is_empty() && !arg.contains([' ', '\t', '"']) {
        return arg.to_string();
    }
    let mut out = String::from("\"");
    let mut backslashes = 0usize;
    for ch in arg.chars() {
        match ch {
            '\\' => backslashes += 1,
            '"' => {
                out.extend(std::iter::repeat_n('\\', backslashes * 2 + 1));
                out.push('"');
                backslashes = 0;
            }
            _ => {
                out.extend(std::iter::repeat_n('\\', backslashes));
                backslashes = 0;
                out.push(ch);
            }
        }
    }
    out.extend(std::iter::repeat_n('\\', backslashes * 2));
    out.push('"');
    out
}

/// Build the full command line: `"exe" arg1 arg2`.
pub fn build_command_line(exe: &Path, args: &[String]) -> String {
    let mut line = quote_arg(&exe.to_string_lossy());
    for a in args {
        line.push(' ');
        line.push_str(&quote_arg(a));
    }
    line
}

#[cfg(windows)]
fn last_error(op: &str) -> CoreError {
    let err = std::io::Error::last_os_error();
    if err.raw_os_error() == Some(5) {
        CoreError::AccessDenied(op.to_string())
    } else {
        CoreError::Http(format!("{op}: {err}"))
    }
}

#[cfg(windows)]
pub fn spawn_hidden(exe: &Path, args: &[String]) -> Result<u32> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::{
        CreateProcessW, CREATE_NO_WINDOW, PROCESS_INFORMATION, STARTF_USESHOWWINDOW, STARTUPINFOW,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::SW_HIDE;

    if !exe.exists() {
        return Err(CoreError::Invalid(format!(
            "executable not found: {}",
            exe.display()
        )));
    }

    let mut wide_exe: Vec<u16> = exe.as_os_str().encode_wide().collect();
    wide_exe.push(0);
    let mut cmdline: Vec<u16> = build_command_line(exe, args).encode_utf16().collect();
    cmdline.push(0);

    unsafe {
        let mut si: STARTUPINFOW = std::mem::zeroed();
        si.cb = std::mem::size_of::<STARTUPINFOW>() as u32;
        si.dwFlags = STARTF_USESHOWWINDOW;
        si.wShowWindow = SW_HIDE as u16;
        let mut pi: PROCESS_INFORMATION = std::mem::zeroed();

        let ok = CreateProcessW(
            wide_exe.as_ptr(),
            cmdline.as_mut_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            0,
            CREATE_NO_WINDOW,
            std::ptr::null(),
            std::ptr::null(),
            &si,
            &mut pi,
        );
        if ok == 0 {
            return Err(last_error("CreateProcessW"));
        }
        let pid = pi.dwProcessId;
        CloseHandle(pi.hThread);
        CloseHandle(pi.hProcess);
        Ok(pid)
    }
}

#[cfg(not(windows))]
pub fn spawn_hidden(_exe: &Path, _args: &[String]) -> Result<u32> {
    Err(CoreError::Invalid(
        "hidden process launch is Windows-only".into(),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn quotes_only_when_needed() {
        assert_eq!(quote_arg("simple"), "simple");
        assert_eq!(quote_arg(r"C:\Program Files\Trainer.exe"), r#""C:\Program Files\Trainer.exe""#);
    }

    #[test]
    fn handles_embedded_quotes_and_trailing_slashes() {
        assert_eq!(quote_arg(r#"say "hi""#), r#""say \"hi\"""#);
        assert_eq!(quote_arg(r"C:\dir with space\"), r#""C:\dir with space\\""#);
    }

    #[test]
    fn builds_full_command_line() {
        let line = build_command_line(
            &PathBuf::from(r"C:\trainers\Game Trainer.exe"),
            &["-a".to_string(), "two words".to_string()],
        );
        assert_eq!(line, r#""C:\trainers\Game Trainer.exe" -a "two words""#);
    }
}

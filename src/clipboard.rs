//! The clipboard: an internal copy, plus the system clipboard.
//!
//! Copies go to the terminal's clipboard with OSC 52 (works over SSH and in
//! most modern terminals) and, when one is installed, to the system
//! clipboard through the platform's own helper program. Paste reads the
//! system clipboard through the same helpers, so text copied in other
//! programs can be pasted. No extra crates: the helpers are run as
//! ordinary programs.
//!
//!   Wayland  wl-copy / wl-paste (package wl-clipboard)
//!   X11      xclip or xsel
//!   macOS    pbcopy / pbpaste (built in)
//!   Windows  PowerShell Set-Clipboard / Get-Clipboard (built in)
//!
//! Terminals also paste directly (often Ctrl+Shift+V); that arrives as a
//! bracketed paste and needs none of this.

use std::io::{Read, Write};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// How long a helper may take before it is given up on.
const HELPER_TIMEOUT: Duration = Duration::from_millis(1500);

pub struct Clipboard {
    pub text: String,
    /// When true, copies are also sent to the terminal's clipboard.
    pub osc52: bool,
    /// Use the system clipboard helpers (off in tests).
    system: bool,
    /// What the system clipboard held just after our last copy. While it
    /// still holds that, our internal copy is the most recent one.
    after_copy: Option<String>,
}

/// The text to paste, or why there is none.
#[derive(Debug, PartialEq, Eq)]
pub enum Paste {
    Text(String),
    /// Nothing to paste; the message says how to fix it, if anything can.
    Empty(String),
}

impl Default for Clipboard {
    fn default() -> Self {
        Self::new()
    }
}

impl Clipboard {
    pub fn new() -> Self {
        Self { text: String::new(), osc52: true, system: !cfg!(test), after_copy: None }
    }

    pub fn set(&mut self, text: String) {
        if self.osc52 && text.len() < 100_000 {
            let seq = format!("\x1b]52;c;{}\x07", base64(text.as_bytes()));
            let mut out = std::io::stdout();
            let _ = out.write_all(seq.as_bytes());
            let _ = out.flush();
        }
        if self.system {
            write_system(&text);
            self.after_copy = read_system().ok();
        }
        self.text = text;
    }

    /// The text to paste: the system clipboard if something new was copied
    /// there (e.g. in another program), else our own copy.
    pub fn get(&mut self) -> Paste {
        let system = if self.system { read_system() } else { Err("no system clipboard".into()) };
        choose(system, self.after_copy.as_deref(), &self.text)
    }
}

/// Picks what to paste from the system clipboard (or why it can't be read),
/// its contents just after our last copy, and our internal copy.
fn choose(system: Result<String, String>, after_copy: Option<&str>, internal: &str) -> Paste {
    match system {
        Ok(s) if !s.is_empty() && after_copy != Some(s.as_str()) => Paste::Text(s),
        _ if !internal.is_empty() => Paste::Text(internal.to_owned()),
        Ok(_) => Paste::Empty("the clipboard is empty".into()),
        Err(why) => Paste::Empty(why),
    }
}

/// A helper program: name and arguments.
type Helper = (&'static str, &'static [&'static str]);

/// Helpers that read the system clipboard, best first, for this platform
/// and session. Empty when there is no graphical session (e.g. over SSH).
fn readers() -> Vec<Helper> {
    if cfg!(windows) {
        return vec![(
            "powershell",
            &["-NoProfile", "-NonInteractive", "-Command", "[Console]::OutputEncoding=[Text.Encoding]::UTF8; Get-Clipboard -Raw"],
        )];
    }
    if cfg!(target_os = "macos") {
        return vec![("pbpaste", &[])];
    }
    let mut v: Vec<Helper> = Vec::new();
    if has_env("WAYLAND_DISPLAY") {
        v.push(("wl-paste", &["--no-newline", "--type", "text"]));
    }
    if has_env("DISPLAY") {
        v.push(("xclip", &["-selection", "clipboard", "-out"]));
        v.push(("xsel", &["--clipboard", "--output"]));
    }
    v
}

fn writers() -> Vec<Helper> {
    if cfg!(windows) {
        return vec![(
            "powershell",
            &[
                "-NoProfile",
                "-NonInteractive",
                "-Command",
                "[Console]::InputEncoding=[Text.Encoding]::UTF8; Set-Clipboard -Value ([Console]::In.ReadToEnd())",
            ],
        )];
    }
    if cfg!(target_os = "macos") {
        return vec![("pbcopy", &[])];
    }
    let mut v: Vec<Helper> = Vec::new();
    if has_env("WAYLAND_DISPLAY") {
        v.push(("wl-copy", &["--type", "text/plain;charset=utf-8"]));
    }
    if has_env("DISPLAY") {
        v.push(("xclip", &["-selection", "clipboard", "-in"]));
        v.push(("xsel", &["--clipboard", "--input"]));
    }
    v
}

fn has_env(k: &str) -> bool {
    std::env::var_os(k).is_some_and(|v| !v.is_empty())
}

/// What to do so paste can read the system clipboard.
fn install_hint() -> String {
    if cfg!(windows) || cfg!(target_os = "macos") {
        "the system clipboard could not be read; your terminal's paste also works".into()
    } else if has_env("WAYLAND_DISPLAY") {
        "to paste from other programs install wl-clipboard (Arch: sudo pacman -S wl-clipboard; \
         Debian/Ubuntu: sudo apt install wl-clipboard); your terminal's paste (often Ctrl+Shift+V) also works"
            .into()
    } else if has_env("DISPLAY") {
        "to paste from other programs install xclip (Arch: sudo pacman -S xclip; \
         Debian/Ubuntu: sudo apt install xclip); your terminal's paste (often Ctrl+Shift+V) also works"
            .into()
    } else {
        "no system clipboard here (no graphical session); use your terminal's paste, often Ctrl+Shift+V".into()
    }
}

/// Reads the system clipboard. Err holds a message for the user when no
/// helper is installed.
fn read_system() -> Result<String, String> {
    let mut ran = false;
    for (prog, args) in readers() {
        let mut cmd = Command::new(prog);
        cmd.args(args);
        match run(cmd, None) {
            Ok(out) => {
                let mut s = String::from_utf8_lossy(&out).replace("\r\n", "\n");
                if cfg!(windows) && s.ends_with('\n') {
                    s.pop(); // PowerShell ends its output with a newline
                }
                return Ok(s);
            }
            // Installed but failed (e.g. the clipboard holds no text): empty.
            Err(RunError::Failed) => ran = true,
            Err(RunError::Missing) => {}
        }
    }
    if ran { Ok(String::new()) } else { Err(install_hint()) }
}

/// Copies to the system clipboard with the first helper that works.
fn write_system(text: &str) {
    for (prog, args) in writers() {
        let mut cmd = Command::new(prog);
        cmd.args(args);
        if run(cmd, Some(text)).is_ok() {
            return;
        }
    }
}

enum RunError {
    /// Not installed.
    Missing,
    /// Ran but failed or took too long.
    Failed,
}

/// Runs a helper away from the terminal (its input, output and errors are
/// not the terminal's), optionally feeding it `input`. Returns what it
/// printed when reading; copy helpers may stay in the background holding
/// their output, so theirs is not collected.
fn run(mut cmd: Command, input: Option<&str>) -> Result<Vec<u8>, RunError> {
    let reading = input.is_none();
    cmd.stdin(if reading { Stdio::null() } else { Stdio::piped() })
        .stdout(if reading { Stdio::piped() } else { Stdio::null() })
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Err(RunError::Missing),
        Err(_) => return Err(RunError::Failed),
    };
    if let (Some(text), Some(mut stdin)) = (input, child.stdin.take()) {
        let _ = stdin.write_all(text.as_bytes());
    }
    // Read the output on another thread so a large clipboard can't fill the
    // pipe and stall the helper while we wait for it.
    let reader = child.stdout.take().map(|mut out| {
        std::thread::spawn(move || {
            let mut buf = Vec::new();
            let _ = out.read_to_end(&mut buf);
            buf
        })
    });
    let start = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(st)) => break Some(st),
            Ok(None) if start.elapsed() < HELPER_TIMEOUT => std::thread::sleep(Duration::from_millis(5)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                break None;
            }
        }
    };
    let out = reader.and_then(|r| r.join().ok()).unwrap_or_default();
    match status {
        Some(st) if st.success() => Ok(out),
        _ => Err(RunError::Failed),
    }
}

pub fn base64(input: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b = [chunk[0], *chunk.get(1).unwrap_or(&0), *chunk.get(2).unwrap_or(&0)];
        let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
        out.push(T[(n >> 18) as usize & 63] as char);
        out.push(T[(n >> 12) as usize & 63] as char);
        out.push(if chunk.len() > 1 { T[(n >> 6) as usize & 63] as char } else { '=' });
        out.push(if chunk.len() > 2 { T[n as usize & 63] as char } else { '=' });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_vectors() {
        assert_eq!(base64(b""), "");
        assert_eq!(base64(b"f"), "Zg==");
        assert_eq!(base64(b"fo"), "Zm8=");
        assert_eq!(base64(b"foo"), "Zm9v");
        assert_eq!(base64(b"foobar"), "Zm9vYmFy");
    }

    #[test]
    fn paste_source() {
        let t = |s: &str| Paste::Text(s.into());
        // Copied in another program: the system clipboard wins.
        assert_eq!(choose(Ok("from browser".into()), Some("ours"), "ours"), t("from browser"));
        assert_eq!(choose(Ok("from browser".into()), None, ""), t("from browser"));
        // Unchanged since our copy: our copy (identical, or newer when the
        // system copy failed).
        assert_eq!(choose(Ok("older".into()), Some("older"), "ours"), t("ours"));
        // No helper installed: our copy, else the hint.
        assert_eq!(choose(Err("install wl-clipboard".into()), None, "ours"), t("ours"));
        assert_eq!(choose(Err("install wl-clipboard".into()), None, ""), Paste::Empty("install wl-clipboard".into()));
        assert!(matches!(choose(Ok(String::new()), None, ""), Paste::Empty(_)));
    }

    #[test]
    fn helpers_run_with_a_timeout() {
        if cfg!(windows) {
            return;
        }
        let mut c = Command::new("sh");
        c.args(["-c", "cat; printf done"]);
        assert_eq!(run(c, None).ok().as_deref(), Some(&b"done"[..]));
        let mut c = Command::new("sh");
        c.args(["-c", "cat > /dev/null"]);
        assert!(run(c, Some("fed")).is_ok());
        let mut c = Command::new("sh");
        c.args(["-c", "exit 3"]);
        assert!(matches!(run(c, None), Err(RunError::Failed)));
        assert!(matches!(run(Command::new("tk-no-such-program"), None), Err(RunError::Missing)));
        let start = Instant::now();
        let mut c = Command::new("sleep");
        c.arg("10");
        assert!(matches!(run(c, None), Err(RunError::Failed)));
        assert!(start.elapsed() < Duration::from_secs(5), "a hung helper is killed");
    }
}

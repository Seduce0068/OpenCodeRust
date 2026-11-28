use anyhow::Context;
use base64::{engine::general_purpose::STANDARD, Engine};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

pub struct ClipboardContent {
    pub data: String,
    pub mime: String,
}

pub struct Clipboard;

impl Clipboard {
    pub fn read() -> anyhow::Result<ClipboardContent> {
        if let Ok(image_data) = read_image_from_clipboard() {
            return Ok(ClipboardContent {
                data: image_data,
                mime: "image/png".to_string(),
            });
        }

        let text = Self::read_text()?;
        Ok(ClipboardContent {
            data: text,
            mime: "text/plain".to_string(),
        })
    }

    pub fn read_text() -> anyhow::Result<String> {
        if cfg!(target_os = "macos") {
            return read_with_command("pbpaste", &[]);
        }

        if cfg!(target_os = "windows") {
            return read_with_command(
                "powershell",
                &["-NoProfile", "-Command", "Get-Clipboard -Raw"],
            );
        }

        if std::env::var("WAYLAND_DISPLAY").is_ok() {
            if let Ok(text) = read_with_command("wl-paste", &["-n"]) {
                return Ok(text);
            }
        }

        if let Ok(text) = read_with_command("xclip", &["-selection", "clipboard", "-o"]) {
            return Ok(text);
        }

        read_with_command("xsel", &["--clipboard", "--output"])
    }

    pub fn write_text(text: &str) -> anyhow::Result<()> {
        // Always attempt OSC 52 first — works over SSH when the terminal
        // emulator supports it, even without native clipboard tools.
        write_osc52(text);

        if cfg!(target_os = "macos") {
            return write_with_command("pbcopy", &[], text);
        }

        if cfg!(target_os = "windows") {
            return write_with_command(
                "powershell",
                &[
                    "-NoProfile",
                    "-Command",
                    "[Console]::InputEncoding = [System.Text.Encoding]::UTF8; Set-Clipboard -Value ([Console]::In.ReadToEnd())",
                ],
                text,
            );
        }

        // Linux: try native clipboard tools, fall back to OSC 52 only.
        if std::env::var("WAYLAND_DISPLAY").is_ok()
            && write_with_command("wl-copy", &[], text).is_ok()
        {
            return Ok(());
        }

        if write_with_command("xclip", &["-selection", "clipboard"], text).is_ok() {
            return Ok(());
        }

        if write_with_command("xsel", &["--clipboard", "--input"], text).is_ok() {
            return Ok(());
        }

        // No native tool available — OSC 52 was already sent above,
        // so the clipboard write likely succeeded via the terminal emulator.
        Ok(())
    }
}

/// Build the OSC 52 clipboard-write sequence for `text`.
///
/// Pure string construction only: base64-encode the payload and wrap it in the
/// OSC 52 `]52;c;...BEL` control sequence, optionally nested in a tmux
/// `DCS ... ST` wrapper. Kept free of environment access and I/O so it can be
/// tested without touching the terminal or launching clipboard commands.
fn build_osc52_sequence(text: &str, wrap_for_tmux: bool) -> String {
    let encoded = base64::engine::general_purpose::STANDARD.encode(text.as_bytes());
    let osc52 = format!("\x1b]52;c;{encoded}\x07");

    if wrap_for_tmux {
        format!("\x1bPtmux;\x1b{osc52}\x1b\\")
    } else {
        osc52
    }
}

fn write_osc52(text: &str) {
    let wrap_for_tmux = std::env::var("TMUX").is_ok() || std::env::var("STY").is_ok();
    let sequence = build_osc52_sequence(text, wrap_for_tmux);

    let _ = std::io::stdout()
        .write_all(sequence.as_bytes())
        .and_then(|_| std::io::stdout().flush());
}

fn read_with_command(program: &str, args: &[&str]) -> anyhow::Result<String> {
    let output = Command::new(program)
        .args(args)
        .output()
        .with_context(|| format!("failed to execute clipboard read command: {program}"))?;

    if !output.status.success() {
        anyhow::bail!(
            "clipboard read command `{}` failed with status {}",
            program,
            output.status
        );
    }

    Ok(String::from_utf8_lossy(&output.stdout).to_string())
}

fn write_with_command(program: &str, args: &[&str], text: &str) -> anyhow::Result<()> {
    let mut child = Command::new(program)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .with_context(|| format!("failed to execute clipboard write command: {program}"))?;

    // Keep the stdin write error instead of returning early: an early `?`
    // would skip `child.wait()`, and `Child`'s `Drop` does not reap the
    // process, leaving a zombie. The `stdin` guard is dropped at the end of
    // this match, closing the pipe's write end so the child sees EOF and can
    // exit before we wait on it.
    let write_result = match child.stdin.take() {
        Some(mut stdin) => stdin
            .write_all(text.as_bytes())
            .with_context(|| format!("failed to write text to clipboard command stdin: {program}")),
        None => Ok(()),
    };

    // Always reap the child, on both the success and the write-failure path.
    // This is the same `wait()` call as before, unchanged on the success path.
    let wait_result = child
        .wait()
        .with_context(|| format!("failed waiting for clipboard command: {program}"));

    // Propagate the original stdin-write error (same message and type as
    // before) ahead of any wait error, restoring the previous error behaviour.
    write_result?;

    let status = wait_result?;
    if !status.success() {
        anyhow::bail!(
            "clipboard write command `{}` failed with status {}",
            program,
            status
        );
    }
    Ok(())
}

fn read_raw_with_command(program: &str, args: &[&str]) -> anyhow::Result<Vec<u8>> {
    let output = Command::new(program)
        .args(args)
        .output()
        .with_context(|| format!("failed to execute clipboard image read command: {program}"))?;

    if !output.status.success() {
        anyhow::bail!(
            "clipboard image read command `{}` failed with status {}",
            program,
            output.status
        );
    }

    if output.stdout.is_empty() {
        anyhow::bail!(
            "clipboard image read command `{}` returned empty output",
            program
        );
    }

    Ok(output.stdout)
}

fn read_image_from_clipboard() -> anyhow::Result<String> {
    if cfg!(target_os = "macos") {
        return read_image_macos();
    }

    if cfg!(target_os = "windows") {
        return read_image_windows();
    }

    // Linux: try Wayland first, then X11
    if std::env::var("WAYLAND_DISPLAY").is_ok() {
        if let Ok(data) = read_raw_with_command("wl-paste", &["-t", "image/png"]) {
            return Ok(STANDARD.encode(&data));
        }
    }

    let data = read_raw_with_command(
        "xclip",
        &["-selection", "clipboard", "-t", "image/png", "-o"],
    )?;
    Ok(STANDARD.encode(&data))
}

/// Owns the temporary file used by the macOS clipboard image read.
///
/// The path is unique per process and invocation (PID + nanoseconds), so
/// concurrent reads cannot overwrite each other's file. `Drop` removes the
/// file on success and on every early-return/error path; the file may never
/// have been created (e.g. `osascript` failed before writing), so a missing
/// file is intentionally ignored.
struct TempImageGuard {
    path: PathBuf,
}

impl TempImageGuard {
    fn create() -> anyhow::Result<Self> {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let path = std::env::temp_dir().join(format!(
            "opencode_clipboard_image_{}_{}.png",
            std::process::id(),
            nanos
        ));
        // O_EXCL で予約し、同時実行しても同じパスを得ないようにする（R4）。
        // 予約した空ファイルは osascript が `set eof 0` で上書きする。
        std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
            .with_context(|| "failed to reserve clipboard image temp file")?;
        Ok(Self { path })
    }
}

/// AppleScript のダブルクォート文字列へ安全に埋め込めるようエスケープする。
fn escape_applescript_string(value: &str) -> String {
    value.replace('\\', "\\\\").replace('"', "\\\"")
}

impl Drop for TempImageGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

/// Runs `f` with a unique temporary image path and guarantees cleanup via
/// `TempImageGuard`, including when `f` returns an error.
fn with_temp_image_path<T>(f: impl FnOnce(&Path) -> anyhow::Result<T>) -> anyhow::Result<T> {
    let guard = TempImageGuard::create()?;
    f(&guard.path)
}

fn read_image_macos() -> anyhow::Result<String> {
    with_temp_image_path(|temp_path| {
        let temp_str = temp_path.to_str().context("temp path is not valid UTF-8")?;
        let temp_str = escape_applescript_string(temp_str);

        let script = format!(
            concat!(
                "set imageData to the clipboard as «class PNGf»\n",
                "set filePath to POSIX file \"{}\"\n",
                "set fileRef to open for access filePath with write permission\n",
                "set eof fileRef to 0\n",
                "write imageData to fileRef\n",
                "close access fileRef"
            ),
            temp_str
        );

        let output = Command::new("osascript")
            .arg("-e")
            .arg(&script)
            .output()
            .context("failed to execute osascript for clipboard image")?;

        if !output.status.success() {
            anyhow::bail!(
                "osascript clipboard image read failed with status {}",
                output.status
            );
        }

        let png_bytes =
            std::fs::read(temp_path).context("failed to read clipboard image temp file")?;

        if png_bytes.is_empty() {
            anyhow::bail!("clipboard image temp file was empty");
        }

        Ok(STANDARD.encode(&png_bytes))
    })
}

fn read_image_windows() -> anyhow::Result<String> {
    let ps_script = concat!(
        "Add-Type -AssemblyName System.Windows.Forms; ",
        "$img = [System.Windows.Forms.Clipboard]::GetImage(); ",
        "if ($img -eq $null) { exit 1 }; ",
        "$ms = New-Object System.IO.MemoryStream; ",
        "$img.Save($ms, [System.Drawing.Imaging.ImageFormat]::Png); ",
        "[Convert]::ToBase64String($ms.ToArray())"
    );

    let output = Command::new("powershell")
        .args(["-NoProfile", "-Command", ps_script])
        .output()
        .context("failed to execute PowerShell for clipboard image")?;

    if !output.status.success() {
        anyhow::bail!(
            "PowerShell clipboard image read failed with status {}",
            output.status
        );
    }

    let b64 = String::from_utf8_lossy(&output.stdout).trim().to_string();
    if b64.is_empty() {
        anyhow::bail!("PowerShell clipboard image read returned empty output");
    }

    Ok(b64)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn temp_image_paths_are_unique() {
        let a = TempImageGuard::create().unwrap();
        let b = TempImageGuard::create().unwrap();
        assert_ne!(a.path, b.path);
        assert!(a
            .path
            .file_name()
            .unwrap()
            .to_str()
            .unwrap()
            .contains(&std::process::id().to_string()));
    }

    #[test]
    fn temp_image_file_is_removed_on_error() {
        let captured = std::cell::RefCell::new(None);
        let result: anyhow::Result<()> = with_temp_image_path(|path| {
            *captured.borrow_mut() = Some(path.to_path_buf());
            std::fs::write(path, b"png-bytes")?;
            // Mirrors an osascript status failure / read failure: the guard
            // must still remove the file when the callback exits with Err.
            anyhow::bail!("simulated clipboard read failure");
        });
        assert!(result.is_err());

        let path = captured
            .borrow()
            .as_ref()
            .cloned()
            .expect("callback did not run");
        assert!(!path.exists(), "temp file leaked after error path");
    }

    #[test]
    fn temp_image_file_is_removed_after_success() {
        let captured = std::cell::RefCell::new(None);
        let result: anyhow::Result<()> = with_temp_image_path(|path| {
            *captured.borrow_mut() = Some(path.to_path_buf());
            std::fs::write(path, b"png-bytes")?;
            Ok(())
        });
        assert!(result.is_ok());

        let path = captured
            .borrow()
            .as_ref()
            .cloned()
            .expect("callback did not run");
        assert!(!path.exists(), "temp file leaked after success path");
    }

    #[test]
    fn clipboard_content_holds_data_and_mime() {
        let content = ClipboardContent {
            data: "hello".to_string(),
            mime: "text/plain".to_string(),
        };
        assert_eq!(content.data.as_str(), "hello");
        assert_eq!(content.mime.as_str(), "text/plain");
    }

    #[test]
    fn clipboard_content_preserves_base64_image_payload() {
        let content = ClipboardContent {
            data: "aGVsbG8=".to_string(),
            mime: "image/png".to_string(),
        };
        assert_eq!(content.data.as_str(), "aGVsbG8=");
        assert_eq!(content.mime.as_str(), "image/png");
    }

    #[test]
    fn osc52_sequence_encodes_text_without_tmux_wrapping() {
        let sequence = build_osc52_sequence("hello", false);
        assert_eq!(sequence, "\x1b]52;c;aGVsbG8=\x07");
    }

    #[test]
    fn osc52_sequence_handles_empty_text() {
        assert_eq!(build_osc52_sequence("", false), "\x1b]52;c;\x07");
    }

    #[test]
    fn osc52_sequence_uses_standard_base64_padding() {
        assert_eq!(
            build_osc52_sequence("foobar", false),
            "\x1b]52;c;Zm9vYmFy\x07"
        );
        assert_eq!(build_osc52_sequence("f", false), "\x1b]52;c;Zg==\x07");
    }

    #[test]
    fn osc52_sequence_wraps_for_tmux() {
        let sequence = build_osc52_sequence("hello", true);
        assert_eq!(sequence, "\x1bPtmux;\x1b\x1b]52;c;aGVsbG8=\x07\x1b\\");
    }

    #[test]
    fn osc52_sequence_tmux_wrapping_of_empty_text() {
        assert_eq!(
            build_osc52_sequence("", true),
            "\x1bPtmux;\x1b\x1b]52;c;\x07\x1b\\"
        );
    }

    #[cfg(unix)]
    #[test]
    fn write_with_command_reaps_child_when_stdin_write_fails() {
        use std::time::{Duration, Instant};

        // The child closes its stdin read end, then sleeps before exiting.
        // A payload larger than the pipe capacity is guaranteed to fail with
        // EPIPE once the read end is closed. If `write_with_command` skipped
        // `wait()` on the write error, it would return almost immediately;
        // with the reap in place it blocks until the child exits (~1s), which
        // is what the elapsed-time assertion verifies.
        let oversized_payload = "x".repeat(1024 * 1024);
        let started = Instant::now();
        let result =
            write_with_command("/bin/sh", &["-c", "exec 0<&-; sleep 1"], &oversized_payload);
        let elapsed = started.elapsed();

        let err = result.expect_err("oversized stdin write to a closed pipe must fail");
        let rendered = format!("{err:#}");
        assert!(
            rendered.contains("failed to write text to clipboard command stdin"),
            "original stdin-write error must be preserved, got: {rendered}"
        );
        assert!(
            elapsed >= Duration::from_millis(600),
            "child was not waited for (elapsed {elapsed:?}); zombie risk"
        );
    }

    // `/bin/true` / `/bin/false` は stdin を読まず即終了するため、書き込み側が
    // Broken pipe になる競合がフレークを起こす。stdin を確実に消費する
    // コマンドへ置き換え、成功／非ゼロ終了の分岐だけを検証する。
    #[cfg(unix)]
    #[test]
    fn write_with_command_success_path_is_unchanged() {
        write_with_command("/bin/sh", &["-c", "cat >/dev/null"], "hello").unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn write_with_command_nonzero_status_message_is_unchanged() {
        let err =
            write_with_command("/bin/sh", &["-c", "cat >/dev/null; exit 1"], "hello").unwrap_err();
        let rendered = format!("{err:#}");
        assert!(
            rendered.contains("clipboard write command `/bin/sh` failed with status"),
            "nonzero-status message changed, got: {rendered}"
        );
    }
}

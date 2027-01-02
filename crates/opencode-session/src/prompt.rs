use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};
use tokio::io::{AsyncRead, AsyncReadExt};
use tokio::sync::{Mutex, RwLock};
use tokio_util::sync::CancellationToken;

use base64::Engine;
use futures::StreamExt;
use opencode_plugin::{HookContext, HookEvent};
use opencode_provider::{apply_caching, ProviderType};
use opencode_provider::{
    get_model_context_limit, ChatRequest, Content, ContentPart, Message, Provider, Role,
    StreamEvent, ToolDefinition,
};

use crate::compaction::{
    CompactionConfig, CompactionEngine, MessageForPrune, ModelLimits, PruneToolPart, TokenUsage,
    ToolPartStatus,
};
use crate::llm::tool_attachments_to_file_parts;
use crate::message_v2::{
    AssistantTime, AssistantTokens, CacheTokens, CompactionPart as V2CompactionPart, MessageInfo,
    MessagePath, MessageWithParts, ModelRef as V2ModelRef, Part as V2Part, StepFinishPart,
    StepStartPart, StepTokens, UserTime,
};
use crate::snapshot::Snapshot;
use crate::summary::{summarize_into_session, SummarizeInput};
use crate::system::SystemPrompt;
use crate::{
    MessageRole, PartType, Session, SessionMessage, SessionStateManager, SessionStatus, TodoInfo,
    OUTPUT_TOKEN_MAX,
};

/// `ChatRequest.max_tokens` の既定値を解決する。
///
/// `agent.max_tokens` が明示指定されていればその値を優先し、未指定なら
/// `LlmProcessor` と同じ共有定数 `OUTPUT_TOKEN_MAX` を使う。
fn resolve_chat_max_tokens(agent_max_tokens: Option<u64>) -> u64 {
    agent_max_tokens.unwrap_or(OUTPUT_TOKEN_MAX)
}

// 永続化済み assistant tool_call の引数デコード失敗は引数値を一切ログに出さず、
// 同一メッセージ内では最初の 1 回だけ固定文言の構造化 warn を出す。
fn warn_persisted_tool_arguments_decode_failure_once(warned: &mut bool) {
    if *warned {
        return;
    }
    *warned = true;
    tracing::warn!(
        event = "session_persisted_tool_arguments_decode_failed",
        "persisted tool arguments decode failed"
    );
}

/// 永続化済み tool_call 引数を `Value` へデコードする。
/// 失敗時は従来どおり `{}` を返し、値を含まない固定 warn を 1 回だけ出す。
fn parse_persisted_tool_arguments(tc_args: &str, warned: &mut bool) -> serde_json::Value {
    if tc_args.trim().is_empty() {
        // 引数なしツール呼び出しの空引数は不正ではない（R4）。
        return serde_json::json!({});
    }
    match serde_json::from_str(tc_args) {
        Ok(value) => value,
        Err(_) => {
            warn_persisted_tool_arguments_decode_failure_once(warned);
            serde_json::json!({})
        }
    }
}

// Permission callback type for tool execution
pub type PermissionCallback = Option<
    Arc<
        dyn Fn(
                opencode_tool::PermissionRequest,
            ) -> std::pin::Pin<
                Box<dyn std::future::Future<Output = Result<(), opencode_tool::ToolError>> + Send>,
            > + Send
            + Sync,
    >,
>;

// Question callback type for tool execution
pub type QuestionCallback = Option<
    Arc<
        dyn Fn(
                Vec<opencode_tool::QuestionDef>,
            ) -> std::pin::Pin<
                Box<
                    dyn std::future::Future<
                            Output = Result<Vec<Vec<String>>, opencode_tool::ToolError>,
                        > + Send,
                >,
            > + Send
            + Sync,
    >,
>;

// Helper trait to convert Arc<dyn Fn> into a proper Fn callback
trait IntoCallback {
    type Output;
    fn into_callback(self) -> Self::Output;
}

impl IntoCallback
    for Arc<
        dyn Fn(
                opencode_tool::PermissionRequest,
            ) -> std::pin::Pin<
                Box<dyn std::future::Future<Output = Result<(), opencode_tool::ToolError>> + Send>,
            > + Send
            + Sync,
    >
{
    type Output = Box<
        dyn Fn(
                opencode_tool::PermissionRequest,
            ) -> std::pin::Pin<
                Box<dyn std::future::Future<Output = Result<(), opencode_tool::ToolError>> + Send>,
            > + Send
            + Sync
            + 'static,
    >;

    fn into_callback(self) -> Self::Output {
        let arc = self;
        Box::new(move |req| {
            let arc = arc.clone();
            arc(req)
        })
    }
}

impl IntoCallback
    for Option<
        Arc<
            dyn Fn(
                    opencode_tool::PermissionRequest,
                ) -> std::pin::Pin<
                    Box<
                        dyn std::future::Future<Output = Result<(), opencode_tool::ToolError>>
                            + Send,
                    >,
                > + Send
                + Sync,
        >,
    >
{
    type Output = Box<
        dyn Fn(
                opencode_tool::PermissionRequest,
            ) -> std::pin::Pin<
                Box<dyn std::future::Future<Output = Result<(), opencode_tool::ToolError>> + Send>,
            > + Send
            + Sync
            + 'static,
    >;

    fn into_callback(self) -> Self::Output {
        match self {
            Some(arc) => arc.into_callback(),
            // コールバック未指定は「権限確認を上位へ委譲しない」明示的な選択であり、
            // ここでは no-op とする。実運用の HTTP 経路（opencode-server::routes）
            // は必ず PermissionBroker を Some で渡し、broker は無応答時に Reject
            // を返すため fail-closed である。拒否を保証したい呼び出し側は
            // permission_callback を設定すること。
            None => Box::new(|_req| Box::pin(async { Ok(()) })),
        }
    }
}

const MAX_STEPS: u32 = 100;

#[derive(Debug, Clone)]
pub struct PromptInput {
    pub session_id: String,
    pub message_id: Option<String>,
    pub model: Option<ModelRef>,
    pub agent: Option<String>,
    pub no_reply: bool,
    pub system: Option<String>,
    pub variant: Option<String>,
    pub parts: Vec<PartInput>,
    pub tools: Option<HashMap<String, bool>>,
}

#[derive(Debug, Clone)]
pub struct ModelRef {
    pub provider_id: String,
    pub model_id: String,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum PartInput {
    Text {
        text: String,
    },
    File {
        url: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        filename: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        mime: Option<String>,
    },
    Agent {
        name: String,
    },
    Subtask {
        prompt: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        description: Option<String>,
        agent: String,
    },
}

impl TryFrom<serde_json::Value> for PartInput {
    type Error = String;

    fn try_from(value: serde_json::Value) -> Result<Self, Self::Error> {
        serde_json::from_value(value).map_err(|e| format!("Invalid PartInput: {}", e))
    }
}

impl PartInput {
    /// Parse a JSON array of parts into a `Vec<PartInput>`, skipping invalid entries.
    pub fn parse_array(value: &serde_json::Value) -> Vec<PartInput> {
        match value.as_array() {
            Some(arr) => arr
                .iter()
                .filter_map(|v| serde_json::from_value(v.clone()).ok())
                .collect(),
            None => Vec::new(),
        }
    }
}

struct PromptState {
    cancel_token: CancellationToken,
}

#[derive(Debug, Clone)]
struct PendingSubtask {
    part_index: usize,
    subtask_id: String,
    agent: String,
    prompt: String,
    description: String,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, Default)]
struct PersistedSubsession {
    agent: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    model: Option<String>,
    #[serde(default)]
    disabled_tools: Vec<String>,
    #[serde(default)]
    history: Vec<PersistedSubsessionTurn>,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
struct PersistedSubsessionTurn {
    prompt: String,
    output: String,
}

/// LLM parameters derived from agent configuration.
#[derive(Debug, Clone, Default)]
pub struct AgentParams {
    pub max_tokens: Option<u64>,
    pub temperature: Option<f32>,
    pub top_p: Option<f32>,
}

pub type SessionUpdateHook = Arc<dyn Fn(&Session) + Send + Sync + 'static>;

/// ファイルの更新時刻とサイズ。mtime だけでは内容不変の時刻更新や mtime を保つ
/// 外部変更を区別できないため、両方を突き合わせる（IOORDER-03 / R4 指摘）。
type FileStamp = (SystemTime, u64);

/// read が記録したファイル stamp の共有マップ。キーは (session_id, 正規化済み file_path)。
type FileTimeMap = Arc<Mutex<HashMap<(String, String), FileStamp>>>;

/// read / assert で共有するキー正規化ヘルパ。
///
/// `std::fs::canonicalize` が成功すれば絶対・`.` / `..` 解消済みのパスを使い、
/// 失敗した場合（新規ファイル等）は元の path 文字列へフォールバックする。
/// これにより `./foo` と `foo` のような表記差でキーが割れ、assert が no-op に
/// なることを防ぐ。
fn normalized_file_time_key(path: &str) -> String {
    match std::fs::canonicalize(path) {
        Ok(canonical) => canonical.to_string_lossy().into_owned(),
        Err(_) => path.to_string(),
    }
}

/// `ToolContext` へ `file_time_read` / `file_time_assert` コールバックを注入する（IOORDER-03）。
///
/// - read: ファイルの (mtime, size) を `(session_id, 正規化済み file_path)` をキーに記録する。
/// - assert: 記録済みキーについて現在の (mtime, size) と比較し、不一致なら固定文言の
///   `ExecutionError("File changed since read")` を返す。未記録キーは従来どおり
///   no-op（Ok）として扱い、後方互換性を保つ。
///
/// いずれのコールバックも [`normalized_file_time_key`] でキーを正規化するため、
/// `./foo` と `foo` の表記差で stale 検出が効かなくなることはない。
/// メタデータ取得に失敗した場合も固定文言のエラーを返す（安全側）。パスやトークン値は
/// エラー文言へ一切含めない。
fn with_file_time_tracking(
    mut tool_context: opencode_tool::ToolContext,
    file_times: FileTimeMap,
) -> opencode_tool::ToolContext {
    let read_times = file_times.clone();
    tool_context = tool_context.with_file_time_read(move |session_id, file_path| {
        let times = read_times.clone();
        Box::pin(async move {
            let path = std::path::Path::new(&file_path);
            let metadata = match std::fs::metadata(path) {
                Ok(metadata) => metadata,
                Err(_) => {
                    return Err(opencode_tool::ToolError::ExecutionError(
                        "Failed to read file time".to_string(),
                    ));
                }
            };
            let mtime = match metadata.modified() {
                Ok(mtime) => mtime,
                Err(_) => {
                    return Err(opencode_tool::ToolError::ExecutionError(
                        "Failed to read file time".to_string(),
                    ));
                }
            };
            let stamp = (mtime, metadata.len());
            let key = (session_id, normalized_file_time_key(&file_path));
            times.lock().await.insert(key, stamp);
            Ok(())
        })
    });

    tool_context = tool_context.with_file_time_assert(move |session_id, file_path| {
        let times = file_times.clone();
        Box::pin(async move {
            let key = (session_id, normalized_file_time_key(&file_path));
            let recorded = {
                let guard = times.lock().await;
                guard.get(&key).copied()
            };
            let Some(recorded) = recorded else {
                // このセッションで read していないファイルは no-op のまま。
                return Ok(());
            };
            let path = std::path::Path::new(&file_path);
            let metadata = match std::fs::metadata(path) {
                Ok(metadata) => metadata,
                Err(_) => {
                    // メタデータが取得できない場合は stale として扱う（安全側）。
                    return Err(opencode_tool::ToolError::ExecutionError(
                        "File changed since read".to_string(),
                    ));
                }
            };
            let mtime = match metadata.modified() {
                Ok(mtime) => mtime,
                Err(_) => {
                    return Err(opencode_tool::ToolError::ExecutionError(
                        "File changed since read".to_string(),
                    ));
                }
            };
            let current = (mtime, metadata.len());
            if current == recorded {
                Ok(())
            } else {
                Err(opencode_tool::ToolError::ExecutionError(
                    "File changed since read".to_string(),
                ))
            }
        })
    });

    tool_context
}

pub struct SessionPrompt {
    state: Arc<Mutex<HashMap<String, PromptState>>>,
    session_state: Arc<RwLock<SessionStateManager>>,
    mcp_clients: Option<Arc<opencode_mcp::McpClientRegistry>>,
    lsp_registry: Option<Arc<opencode_lsp::LspClientRegistry>>,
    /// `todowrite` / `todoread` が参照する TODO 更新コールバック。
    todo_update: Option<opencode_tool::TodoUpdateCallback>,
    /// `todoread` が参照する TODO 取得コールバック。
    todo_get: Option<opencode_tool::TodoGetCallback>,
    /// read が記録したファイル stamp（mtime, size）。IOORDER-03 の stale 検出用。
    file_times: FileTimeMap,
    /// Compaction execution policy supplied by the server config. `new()`
    /// keeps the historical defaults so existing callers are unaffected.
    compaction_config: CompactionConfig,
    /// Optional `Config.tool_output` thresholds propagated into `ToolContext`.
    tool_output_config: Option<opencode_tool::ToolOutputConfig>,
    /// Optional `Config.media` limits propagated into `ToolContext`.
    media_config: Option<opencode_tool::MediaConfig>,
    /// Whether per-step git snapshots are recorded for summary/revert.
    snapshots_enabled: bool,
}

impl SessionPrompt {
    pub fn new(session_state: Arc<RwLock<SessionStateManager>>) -> Self {
        Self {
            state: Arc::new(Mutex::new(HashMap::new())),
            session_state,
            mcp_clients: None,
            lsp_registry: None,
            todo_update: None,
            todo_get: None,
            file_times: Arc::new(Mutex::new(HashMap::new())),
            compaction_config: CompactionConfig::default(),
            tool_output_config: None,
            media_config: None,
            snapshots_enabled: false,
        }
    }

    /// Override the compaction policy (`auto` / `prune` / `reserved`) used by
    /// the prompt loop. Unset options are already resolved by the caller, so
    /// passing the executor-side config here is sufficient.
    pub fn with_compaction_config(mut self, config: CompactionConfig) -> Self {
        self.compaction_config = config;
        self
    }

    /// Propagate optional `Config.tool_output` thresholds into tool executions
    /// performed by the prompt loop (`ReadTool` / `BashTool`).
    pub fn with_tool_output_config(
        mut self,
        config: Option<opencode_tool::ToolOutputConfig>,
    ) -> Self {
        self.tool_output_config = config;
        self
    }

    /// Propagate optional `Config.media` limits into tool executions performed
    /// by the prompt loop.
    pub fn with_media_config(mut self, config: Option<opencode_tool::MediaConfig>) -> Self {
        self.media_config = config;
        self
    }

    /// Enable per-step git snapshots. `Config.snapshots` is upstream's switch;
    /// the server passes it in, while library callers default to off.
    pub fn with_snapshots_enabled(mut self, enabled: bool) -> Self {
        self.snapshots_enabled = enabled;
        self
    }

    pub fn with_mcp_clients(mut self, clients: Arc<opencode_mcp::McpClientRegistry>) -> Self {
        self.mcp_clients = Some(clients);
        self
    }

    pub fn with_lsp_registry(mut self, registry: Arc<opencode_lsp::LspClientRegistry>) -> Self {
        self.lsp_registry = Some(registry);
        self
    }

    /// [`crate::TodoManager`] を `Arc` で受け取り、ツール実行時の TODO 状態として配線する。
    ///
    /// `TodoManager` の内部状態は `Arc<RwLock<_>>` で共有されているため、同じ
    /// インスタンスを指す `Arc` を他スレッドから参照しても更新結果は共通する。
    pub fn with_todo_manager(self, manager: Arc<crate::TodoManager>) -> Self {
        let update_manager = manager.clone();
        let get_manager = manager;
        let update: opencode_tool::TodoUpdateCallback = Arc::new(move |session_id, todos| {
            let manager = update_manager.clone();
            Box::pin(async move {
                let items = todos
                    .into_iter()
                    .map(|todo| TodoInfo {
                        content: todo.content,
                        status: todo.status,
                        priority: todo.priority,
                    })
                    .collect();
                manager.update(&session_id, items).await;
                Ok(())
            })
        });
        let get: opencode_tool::TodoGetCallback = Arc::new(move |session_id| {
            let manager = get_manager.clone();
            Box::pin(async move {
                Ok(manager
                    .get(&session_id)
                    .await
                    .into_iter()
                    .map(|todo| opencode_tool::TodoItemData {
                        content: todo.content,
                        status: todo.status,
                        priority: todo.priority,
                    })
                    .collect())
            })
        });
        self.with_todo_hooks(update, get)
    }

    /// TODO の更新・取得を任意のコールバックへ委譲する。
    ///
    /// サーバ側の `ServerState::todo_manager` のように既存インスタンスを
    /// 所有権ごと渡せない場合に、その状態へ直接配線するために使う。
    pub fn with_todo_hooks(
        mut self,
        update: opencode_tool::TodoUpdateCallback,
        get: opencode_tool::TodoGetCallback,
    ) -> Self {
        self.todo_update = Some(update);
        self.todo_get = Some(get);
        self
    }

    pub async fn assert_not_busy(&self, session_id: &str) -> anyhow::Result<()> {
        let state = self.state.lock().await;
        if state.contains_key(session_id) {
            return Err(anyhow::anyhow!("Session {} is busy", session_id));
        }
        Ok(())
    }

    pub async fn create_user_message(
        &self,
        input: &PromptInput,
        session: &mut Session,
    ) -> anyhow::Result<()> {
        // Collect text parts for the primary message
        let text = input
            .parts
            .iter()
            .filter_map(|p| match p {
                PartInput::Text { text } => Some(text.clone()),
                _ => None,
            })
            .collect::<Vec<_>>()
            .join("\n");

        let has_non_text = input
            .parts
            .iter()
            .any(|p| !matches!(p, PartInput::Text { .. }));

        if text.is_empty() && !has_non_text {
            return Err(anyhow::anyhow!("No content in prompt"));
        }

        let project_root = session.directory.clone();

        // Create the user message with text (or empty if only non-text parts)
        let msg = if text.is_empty() {
            session.add_user_message(" ")
        } else {
            session.add_user_message(&text)
        };

        // Add non-text parts to the message
        for part in &input.parts {
            match part {
                PartInput::Text { .. } => {} // already handled above
                PartInput::File {
                    url,
                    filename,
                    mime,
                } => {
                    self.add_file_part(
                        msg,
                        url,
                        filename.as_deref(),
                        mime.as_deref(),
                        &project_root,
                    )
                    .await;
                }
                PartInput::Agent { name } => {
                    msg.add_agent(name.clone());
                    // Add synthetic text instructing the LLM to invoke the agent
                    msg.add_text(format!(
                        "Use the above message and context to generate a prompt and call the task tool with subagent: {}",
                        name
                    ));
                }
                PartInput::Subtask {
                    prompt,
                    description,
                    agent,
                } => {
                    let subtask_id = format!("sub_{}", uuid::Uuid::new_v4());
                    let description = description.clone().unwrap_or_else(|| prompt.clone());
                    msg.add_subtask(subtask_id.clone(), description.clone());
                    let mut pending = msg
                        .metadata
                        .get("pending_subtasks")
                        .and_then(|v| v.as_array())
                        .cloned()
                        .unwrap_or_default();
                    pending.push(serde_json::json!({
                        "id": subtask_id,
                        "agent": agent,
                        "prompt": prompt,
                        "description": description,
                    }));
                    msg.metadata.insert(
                        "pending_subtasks".to_string(),
                        serde_json::Value::Array(pending),
                    );
                }
            }
        }

        Ok(())
    }

    async fn add_file_part(
        &self,
        msg: &mut SessionMessage,
        raw_url: &str,
        filename: Option<&str>,
        mime: Option<&str>,
        project_root: &str,
    ) {
        let filename = filename
            .filter(|name| !name.is_empty())
            .map(ToString::to_string)
            .unwrap_or_else(|| Self::filename_from_url(raw_url));
        let mime = mime
            .filter(|m| !m.is_empty())
            .unwrap_or("application/octet-stream")
            .to_string();

        // RFC 3986 schemes are case-insensitive. Normalise only for dispatch;
        // downstream parsers accept mixed case and `raw_url` is kept verbatim.
        let scheme = raw_url.to_ascii_lowercase();
        if scheme.starts_with("mcp://") {
            self.add_mcp_resource_part(msg, raw_url, &filename, &mime)
                .await;
            return;
        }

        if scheme.starts_with("data:") {
            self.add_data_url_part(msg, raw_url, &filename, &mime).await;
            return;
        }

        if scheme.starts_with("file://") {
            self.add_file_url_part(msg, raw_url, &filename, &mime, project_root)
                .await;
            return;
        }

        msg.add_file(raw_url.to_string(), filename, mime);
    }

    async fn add_mcp_resource_part(
        &self,
        msg: &mut SessionMessage,
        raw_url: &str,
        filename: &str,
        mime: &str,
    ) {
        let Some((client_name, uri)) = Self::parse_mcp_resource_url(raw_url) else {
            msg.add_text(format!("Failed to parse MCP resource URL: {}", raw_url));
            msg.add_file(raw_url.to_string(), filename.to_string(), mime.to_string());
            return;
        };

        msg.add_text(format!("Reading MCP resource: {} ({})", filename, uri));

        let Some(registry) = &self.mcp_clients else {
            msg.add_text(
                "MCP client registry is not configured; unable to read resource content."
                    .to_string(),
            );
            msg.add_file(raw_url.to_string(), filename.to_string(), mime.to_string());
            return;
        };

        let Some(client) = registry.get(&client_name).await else {
            msg.add_text(format!("MCP client `{}` is not connected.", client_name));
            msg.add_file(raw_url.to_string(), filename.to_string(), mime.to_string());
            return;
        };

        match client.read_resource(&uri).await {
            Ok(result) => {
                let mut text_chunks = Vec::new();
                let mut binary_chunks = Vec::new();
                for content in result.contents {
                    if let Some(text) = content.text {
                        if !text.trim().is_empty() {
                            text_chunks.push(text);
                        }
                        continue;
                    }

                    if content.blob.is_some() {
                        binary_chunks.push(
                            content
                                .mime_type
                                .clone()
                                .unwrap_or_else(|| mime.to_string()),
                        );
                    }
                }

                if !text_chunks.is_empty() {
                    msg.add_text(SystemPrompt::mcp_resource_reminder(
                        filename,
                        &uri,
                        &text_chunks.join("\n\n"),
                    ));
                }

                let has_binary = !binary_chunks.is_empty();
                for mime in binary_chunks {
                    msg.add_text(format!("[Binary content: {}]", mime));
                }

                if text_chunks.is_empty() && !has_binary {
                    msg.add_text(format!("MCP resource `{}` returned no readable text.", uri));
                }
            }
            Err(err) => {
                msg.add_text(format!("Failed to read MCP resource `{}`: {}", uri, err));
            }
        }

        msg.add_file(raw_url.to_string(), filename.to_string(), mime.to_string());
    }

    async fn add_data_url_part(
        &self,
        msg: &mut SessionMessage,
        raw_url: &str,
        filename: &str,
        mime: &str,
    ) {
        if let Some(text) = Self::decode_data_url_text(raw_url, mime) {
            msg.add_text(format!(
                "Called the Read tool with the following input: {}",
                serde_json::json!({ "filePath": filename })
            ));
            msg.add_text(text);
        }

        msg.add_file(raw_url.to_string(), filename.to_string(), mime.to_string());
    }

    async fn add_file_url_part(
        &self,
        msg: &mut SessionMessage,
        raw_url: &str,
        filename: &str,
        mime: &str,
        project_root: &str,
    ) {
        let parsed = match url::Url::parse(raw_url) {
            Ok(url) => url,
            Err(err) => {
                msg.add_text(format!("Invalid file URL `{}`: {}", raw_url, err));
                msg.add_file(raw_url.to_string(), filename.to_string(), mime.to_string());
                return;
            }
        };

        let file_path = match parsed.to_file_path() {
            Ok(path) => path,
            Err(_) => {
                msg.add_text(format!("Invalid file path URL `{}`", raw_url));
                msg.add_file(raw_url.to_string(), filename.to_string(), mime.to_string());
                return;
            }
        };

        let metadata = match tokio::fs::metadata(&file_path).await {
            Ok(meta) => meta,
            Err(err) => {
                msg.add_text(format!(
                    "Read tool failed to read {} with error: {}",
                    file_path.display(),
                    err
                ));
                msg.add_file(raw_url.to_string(), filename.to_string(), mime.to_string());
                return;
            }
        };

        if metadata.is_dir() {
            let listing = Self::read_directory_preview(&file_path).await;
            msg.add_text(format!(
                "Called the Read tool with the following input: {}",
                serde_json::json!({ "filePath": file_path.display().to_string() })
            ));
            msg.add_text(listing);
            msg.add_file(
                raw_url.to_string(),
                filename.to_string(),
                "application/x-directory".to_string(),
            );
            return;
        }

        let bytes = match Self::read_file_bounded(&file_path, Self::MAX_FILE_ATTACHMENT_BYTES).await
        {
            Ok(bytes) => bytes,
            Err(err) => {
                msg.add_text(format!(
                    "Read tool failed to read {} with error: {}",
                    file_path.display(),
                    err
                ));
                msg.add_file(raw_url.to_string(), filename.to_string(), mime.to_string());
                return;
            }
        };

        if Self::is_binary_asset_mime(mime) {
            let data_url = format!(
                "data:{};base64,{}",
                mime,
                base64::engine::general_purpose::STANDARD.encode(bytes)
            );
            msg.add_file(data_url, filename.to_string(), mime.to_string());
            return;
        }

        let mut text = String::from_utf8_lossy(&bytes).to_string();
        let mut read_args = serde_json::json!({
            "filePath": file_path.display().to_string(),
        });

        if let Some((start, end)) = self.resolve_file_line_window(&file_path, &parsed).await {
            text = Self::slice_lines(&text, start, end);
            if let Some(obj) = read_args.as_object_mut() {
                obj.insert("offset".to_string(), serde_json::json!(start));
                if let Some(end) = end {
                    obj.insert(
                        "limit".to_string(),
                        serde_json::json!(end.saturating_sub(start).saturating_add(1)),
                    );
                }
            }
        }

        msg.add_text(format!(
            "Called the Read tool with the following input: {}",
            read_args
        ));
        msg.add_text(text);
        Self::inject_instruction_prompt(msg, &file_path, Path::new(project_root));
        msg.add_file(raw_url.to_string(), filename.to_string(), mime.to_string());
    }

    const MAX_FILE_ATTACHMENT_BYTES: u64 = 16 * 1024 * 1024;

    async fn read_file_bounded(file_path: &Path, max_bytes: u64) -> std::io::Result<Vec<u8>> {
        let file = tokio::fs::File::open(file_path).await?;
        let meta = file.metadata().await?;
        if meta.len() > max_bytes {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                format!(
                    "file size ({} bytes) exceeds maximum attachment limit ({} bytes)",
                    meta.len(),
                    max_bytes
                ),
            ));
        }

        let mut buf = Vec::with_capacity((meta.len().min(max_bytes) as usize).min(64 * 1024));
        let mut reader = file.take(max_bytes.saturating_add(1));
        reader.read_to_end(&mut buf).await?;
        if (buf.len() as u64) > max_bytes {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                format!(
                    "file exceeds maximum attachment limit ({} bytes)",
                    max_bytes
                ),
            ));
        }
        Ok(buf)
    }

    fn inject_instruction_prompt(msg: &mut SessionMessage, file_path: &Path, project_root: &Path) {
        let mut loaded = Self::loaded_instruction_paths(msg);
        let mut prompt_chunks = Vec::new();

        for instruction in crate::instruction::resolve_agents_for_file(file_path, project_root) {
            if loaded.insert(instruction.path.clone()) {
                prompt_chunks.push(format!(
                    "Instructions from: {}\n{}",
                    instruction.path, instruction.content
                ));
            }
        }

        if prompt_chunks.is_empty() {
            return;
        }

        msg.add_text(SystemPrompt::system_reminder(&prompt_chunks.join("\n\n")));
        Self::store_loaded_instruction_paths(msg, loaded);
    }

    fn loaded_instruction_paths(msg: &SessionMessage) -> HashSet<String> {
        msg.metadata
            .get("loaded_instruction_files")
            .and_then(|value| value.as_array())
            .map(|items| {
                items
                    .iter()
                    .filter_map(|item| item.as_str().map(ToString::to_string))
                    .collect()
            })
            .unwrap_or_default()
    }

    fn store_loaded_instruction_paths(msg: &mut SessionMessage, loaded: HashSet<String>) {
        if loaded.is_empty() {
            return;
        }

        let mut paths: Vec<String> = loaded.into_iter().collect();
        paths.sort();
        msg.metadata.insert(
            "loaded_instruction_files".to_string(),
            serde_json::json!(paths),
        );
    }

    async fn resolve_file_line_window(
        &self,
        file_path: &Path,
        file_url: &url::Url,
    ) -> Option<(usize, Option<usize>)> {
        let (start, mut end) = Self::parse_line_window(file_url)?;
        if end == Some(start) {
            if let Some(symbol_end) = self.lookup_symbol_end_line(file_path, start).await {
                end = Some(symbol_end);
            }
        }
        Some((start, end))
    }

    async fn lookup_symbol_end_line(&self, file_path: &Path, start_line: usize) -> Option<usize> {
        let registry = self.lsp_registry.as_ref()?;
        let clients = registry.list().await;
        if clients.is_empty() {
            return None;
        }

        let content = Self::read_file_bounded(file_path, Self::MAX_FILE_ATTACHMENT_BYTES)
            .await
            .ok()
            .and_then(|bytes| String::from_utf8(bytes).ok());
        for (_, client) in clients {
            if let Some(content) = content.as_deref() {
                let language = opencode_lsp::detect_language(file_path);
                let _ = client.open_document(file_path, content, language).await;
            }

            let symbols = match client.document_symbol(file_path).await {
                Ok(symbols) => symbols,
                Err(_) => continue,
            };

            for symbol in symbols {
                let symbol_start = symbol.location.range.start.line as usize + 1;
                if symbol_start != start_line {
                    continue;
                }

                let symbol_end = symbol.location.range.end.line as usize + 1;
                if symbol_end >= start_line {
                    return Some(symbol_end);
                }
            }
        }

        None
    }

    fn parse_line_window(file_url: &url::Url) -> Option<(usize, Option<usize>)> {
        let start = file_url.query_pairs().find_map(|(key, value)| {
            if key != "start" {
                return None;
            }
            value.parse::<usize>().ok().map(|n| n.max(1))
        })?;

        let end = file_url.query_pairs().find_map(|(key, value)| {
            if key != "end" {
                return None;
            }
            value.parse::<usize>().ok().map(|n| n.max(1))
        });

        Some((start, end))
    }

    fn decode_data_url_text(url: &str, mime: &str) -> Option<String> {
        if !Self::is_text_mime(mime) {
            return None;
        }

        let (metadata, payload) = url.split_once(',')?;
        if metadata.contains(";base64") {
            let bytes = base64::engine::general_purpose::STANDARD
                .decode(payload.as_bytes())
                .ok()?;
            return Some(String::from_utf8_lossy(&bytes).to_string());
        }

        Some(payload.to_string())
    }

    fn parse_mcp_resource_url(url: &str) -> Option<(String, String)> {
        let parsed = url::Url::parse(url).ok()?;
        if parsed.scheme() != "mcp" {
            return None;
        }

        let client_name = parsed.host_str()?.to_string();
        let mut uri = parsed.path().trim_start_matches('/').to_string();
        if let Some(query) = parsed.query() {
            if !query.is_empty() {
                if !uri.is_empty() {
                    uri.push('?');
                }
                uri.push_str(query);
            }
        }

        if uri.is_empty() {
            return None;
        }

        Some((client_name, uri))
    }

    fn filename_from_url(url: &str) -> String {
        if let Ok(parsed) = url::Url::parse(url) {
            if let Some(last) = parsed
                .path_segments()
                .and_then(|segments| segments.filter(|segment| !segment.is_empty()).next_back())
            {
                return last.to_string();
            }
        }
        String::new()
    }

    fn is_text_mime(mime: &str) -> bool {
        mime.starts_with("text/")
            || matches!(
                mime,
                "application/json"
                    | "application/xml"
                    | "application/javascript"
                    | "application/typescript"
                    | "application/x-sh"
                    | "application/x-shellscript"
            )
    }

    fn is_binary_asset_mime(mime: &str) -> bool {
        mime.starts_with("image/") || mime == "application/pdf"
    }

    fn slice_lines(text: &str, start: usize, end: Option<usize>) -> String {
        let lines: Vec<&str> = text.lines().collect();
        if lines.is_empty() {
            return String::new();
        }

        let start_idx = start.saturating_sub(1).min(lines.len());
        let end_idx = end.unwrap_or(lines.len()).min(lines.len());
        if start_idx >= end_idx {
            return String::new();
        }

        lines[start_idx..end_idx].join("\n")
    }

    async fn read_directory_preview(path: &Path) -> String {
        let mut entries = match tokio::fs::read_dir(path).await {
            Ok(entries) => entries,
            Err(err) => return format!("Failed to list directory {}: {}", path.display(), err),
        };

        let mut names = Vec::new();
        while let Ok(Some(entry)) = entries.next_entry().await {
            names.push(entry.file_name().to_string_lossy().to_string());
            if names.len() >= 200 {
                names.push("... (truncated)".to_string());
                break;
            }
        }

        if names.is_empty() {
            return format!("Directory is empty: {}", path.display());
        }

        names.sort();
        names.join("\n")
    }

    /// Registers a run for `session_id` and returns its cancellation token.
    ///
    /// The busy check and the insertion share one lock acquisition, so two
    /// concurrent callers can never both install a token for the same session.
    async fn start(&self, session_id: &str) -> Option<CancellationToken> {
        let mut state = self.state.lock().await;
        let entry = match state.entry(session_id.to_string()) {
            std::collections::hash_map::Entry::Occupied(_) => return None,
            std::collections::hash_map::Entry::Vacant(entry) => entry,
        };
        let token = CancellationToken::new();
        entry.insert(PromptState {
            cancel_token: token.clone(),
        });
        Some(token)
    }

    async fn resume(&self, session_id: &str) -> Option<CancellationToken> {
        let state = self.state.lock().await;
        state.get(session_id).map(|s| s.cancel_token.clone())
    }

    pub async fn is_running(&self, session_id: &str) -> bool {
        let state = self.state.lock().await;
        state.contains_key(session_id)
    }

    async fn finish_run(&self, session_id: &str) {
        let mut state = self.state.lock().await;
        state.remove(session_id);
        drop(state);

        let mut session_state = self.session_state.write().await;
        session_state.set_idle(session_id);
    }

    pub async fn cancel(&self, session_id: &str) {
        let mut state = self.state.lock().await;
        if let Some(prompt_state) = state.remove(session_id) {
            prompt_state.cancel_token.cancel();
        }

        let mut session_state = self.session_state.write().await;
        session_state.set_idle(session_id);
    }

    pub async fn prompt(
        &self,
        input: PromptInput,
        session: &mut Session,
        provider: Arc<dyn Provider>,
        system_prompt: Option<String>,
        tools: Vec<ToolDefinition>,
        agent_params: AgentParams,
    ) -> anyhow::Result<()> {
        self.prompt_with_update_hook(
            input,
            session,
            provider,
            system_prompt,
            tools,
            agent_params,
            None,
            None,
            None,
        )
        .await
    }

    pub async fn prompt_with_update_hook(
        &self,
        input: PromptInput,
        session: &mut Session,
        provider: Arc<dyn Provider>,
        system_prompt: Option<String>,
        tools: Vec<ToolDefinition>,
        agent_params: AgentParams,
        update_hook: Option<SessionUpdateHook>,
        permission_callback: PermissionCallback,
        question_callback: QuestionCallback,
    ) -> anyhow::Result<()> {
        // `start` performs the busy check and the registration under a single
        // lock, so no separate pre-check may run outside that critical section.
        let token = match self.start(&input.session_id).await {
            Some(token) => token,
            None => return Err(anyhow::anyhow!("Session {} is busy", input.session_id)),
        };

        // `start` が登録した実行トークンは、メッセージ生成が失敗した場合も
        // 解放しなければ後続 prompt が永久に "Session busy" で拒否される。
        if let Err(err) = self.create_user_message(&input, session).await {
            self.finish_run(&input.session_id).await;
            return Err(err);
        }
        session.touch();
        Self::emit_session_update(update_hook.as_ref(), session);

        if input.no_reply {
            self.finish_run(&input.session_id).await;
            return Ok(());
        }

        {
            let mut session_state = self.session_state.write().await;
            session_state.set_busy(&input.session_id);
        }

        let session_id = input.session_id.clone();
        let model_id = input
            .model
            .as_ref()
            .map(|m| m.model_id.clone())
            .unwrap_or_else(|| "default".to_string());
        let provider_id = input
            .model
            .as_ref()
            .map(|m| m.provider_id.clone())
            .unwrap_or_else(|| "anthropic".to_string());

        let result = Self::loop_inner(
            session_id.clone(),
            token,
            provider,
            model_id,
            provider_id,
            session,
            input.agent.as_deref(),
            system_prompt,
            tools,
            &agent_params,
            update_hook,
            permission_callback,
            question_callback,
            self.todo_update.clone(),
            self.todo_get.clone(),
            self.file_times.clone(),
            self.compaction_config.clone(),
            self.tool_output_config.clone(),
            self.media_config.clone(),
            self.snapshots_enabled,
        )
        .await;

        self.finish_run(&session_id).await;

        if let Err(e) = result {
            tracing::error!("Prompt loop error for session {}: {}", session_id, e);
            return Err(e);
        }

        Ok(())
    }

    pub async fn resume_session(
        &self,
        session_id: &str,
        session: &mut Session,
        provider: Arc<dyn Provider>,
        system_prompt: Option<String>,
        tools: Vec<ToolDefinition>,
        agent_params: AgentParams,
    ) -> anyhow::Result<()> {
        let token = self.resume(session_id).await;

        let token = match token {
            Some(t) => t,
            None => {
                return Err(anyhow::anyhow!(
                    "Session {} is not running, cannot resume",
                    session_id
                ));
            }
        };

        let model = session.messages.iter().rev().find_map(|m| match m.role {
            MessageRole::User => session
                .metadata
                .get("model_provider")
                .and_then(|p| p.as_str())
                .zip(session.metadata.get("model_id").and_then(|i| i.as_str()))
                .map(|(provider_id, model_id)| ModelRef {
                    provider_id: provider_id.to_string(),
                    model_id: model_id.to_string(),
                }),
            _ => None,
        });

        let model_id = model
            .as_ref()
            .map(|m| m.model_id.clone())
            .unwrap_or_else(|| "default".to_string());
        let provider_id = model
            .as_ref()
            .map(|m| m.provider_id.clone())
            .unwrap_or_else(|| "anthropic".to_string());

        let session_id = session_id.to_string();
        let resume_agent = session
            .metadata
            .get("agent")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string());

        {
            let mut session_state = self.session_state.write().await;
            session_state.set_busy(&session_id);
        }

        let result = Self::loop_inner(
            session_id.clone(),
            token,
            provider,
            model_id,
            provider_id,
            session,
            resume_agent.as_deref(),
            system_prompt,
            tools,
            &agent_params,
            None,
            None,
            None,
            self.todo_update.clone(),
            self.todo_get.clone(),
            self.file_times.clone(),
            self.compaction_config.clone(),
            self.tool_output_config.clone(),
            self.media_config.clone(),
            self.snapshots_enabled,
        )
        .await;

        self.finish_run(&session_id).await;

        if let Err(e) = result {
            tracing::error!("Resume prompt loop error for session {}: {}", session_id, e);
            return Err(e);
        }

        Ok(())
    }

    async fn loop_inner(
        session_id: String,
        token: CancellationToken,
        provider: Arc<dyn Provider>,
        model_id: String,
        provider_id: String,
        session: &mut Session,
        agent_name: Option<&str>,
        system_prompt: Option<String>,
        tools: Vec<ToolDefinition>,
        agent_params: &AgentParams,
        update_hook: Option<SessionUpdateHook>,
        permission_callback: PermissionCallback,
        question_callback: QuestionCallback,
        todo_update: Option<opencode_tool::TodoUpdateCallback>,
        todo_get: Option<opencode_tool::TodoGetCallback>,
        file_times: FileTimeMap,
        compaction_config: CompactionConfig,
        tool_output_config: Option<opencode_tool::ToolOutputConfig>,
        media_config: Option<opencode_tool::MediaConfig>,
        snapshots_enabled: bool,
    ) -> anyhow::Result<()> {
        let mut step = 0u32;
        let provider_type = ProviderType::from_provider_id(&provider_id);
        let mut post_first_step_ran = false;
        // Finish snapshot of the previous step is taken lazily: the next loop
        // turn (or loop exit) sees the file state after tool execution.
        let mut pending_snapshot: Option<(usize, String)> = None;

        loop {
            if let Some((message_index, start)) = pending_snapshot.take() {
                if let Ok(finish) = Snapshot::track(Path::new(&session.directory)) {
                    Self::record_step_snapshots(session, message_index, &start, &finish);
                }
            }
            if token.is_cancelled() {
                tracing::info!("Prompt loop cancelled for session {}", session_id);
                break;
            }

            let mut filtered_messages = Self::filter_compacted_messages(&session.messages);

            let last_user = filtered_messages
                .iter()
                .rev()
                .find(|m| matches!(m.role, MessageRole::User));

            let last_assistant = filtered_messages
                .iter()
                .rev()
                .find(|m| matches!(m.role, MessageRole::Assistant));

            let last_user = match last_user {
                Some(m) => m,
                None => return Err(anyhow::anyhow!("No user message found")),
            };

            if Self::process_pending_subtasks(session, provider.clone(), &model_id, &provider_id)
                .await?
            {
                tracing::info!("Processed pending subtask parts for session {}", session_id);
                continue;
            }

            if let Some(assistant) = last_assistant {
                let has_finish = assistant.parts.iter().any(|p| match &p.part_type {
                    PartType::Text { text, .. } => !text.is_empty(),
                    _ => false,
                });

                if has_finish && last_user.id < assistant.id {
                    tracing::info!("Prompt loop complete for session {}", session_id);
                    break;
                }
            }

            step += 1;
            if step > MAX_STEPS {
                tracing::warn!("Max steps reached for session {}", session_id);
                break;
            }

            if Self::should_compact(
                &compaction_config,
                &filtered_messages,
                provider.as_ref(),
                &model_id,
                agent_params.max_tokens,
            ) {
                tracing::info!(
                    "Context overflow detected, triggering compaction for session {}",
                    session_id
                );
                match Self::trigger_compaction(session, &filtered_messages) {
                    Some(summary) => {
                        // 要約本文にはローカルパスが含まれ得るため全文を出さず、
                        // 長さのみを記録する（compaction.rs と同方針、R4）。
                        tracing::info!(
                            session_id = %session_id,
                            summary_length = summary.len(),
                            "Compaction complete"
                        );

                        // Notify plugins that compaction occurred (mirrors TS Plugin.trigger).
                        let _ = opencode_plugin::trigger_collect(
                            HookContext::new(HookEvent::SessionCompacting)
                                .with_session(&session_id)
                                .with_data("auto", serde_json::json!(true))
                                .with_data("completed", serde_json::json!(true)),
                        )
                        .await;
                    }
                    None => {
                        // コンパクションが走らなかった（例: メッセージ不足）場合も、
                        // 明示開始された Compacting は終端化する（R4）。
                    }
                }
                // Terminalize only the explicit compaction lifecycle started by
                // start_compaction. Auto-compaction paths only stamp time.compacting
                // and must keep their existing status/timestamp behavior.
                // 成功・失敗いずれでも Compacting が残らないようにする（R4）。
                Self::finish_compaction_if_explicit(session);
            }

            tracing::info!("Prompt loop step {} for session {}", step, session_id);

            // Plugin hook: chat.messages.transform — let plugins modify messages before sending
            let message_hook_outputs = opencode_plugin::trigger_collect(
                HookContext::new(HookEvent::ChatMessagesTransform)
                    .with_session(&session_id)
                    .with_data("message_count", serde_json::json!(filtered_messages.len()))
                    .with_data("messages", serde_json::json!(&filtered_messages)),
            )
            .await;
            apply_chat_messages_hook_outputs(&mut filtered_messages, message_hook_outputs);

            let mut prompt_messages = filtered_messages;
            if let Some(agent) = agent_name {
                let was_plan = was_plan_agent(&prompt_messages);
                prompt_messages = insert_reminders(&prompt_messages, agent, was_plan);
            }

            let mut chat_messages =
                Self::build_chat_messages(&prompt_messages, system_prompt.as_deref())?;

            apply_caching(&mut chat_messages, provider_type);
            let resolved_tools =
                merge_tool_definitions(tools.clone(), Self::mcp_tools_from_session(session));

            let request = ChatRequest {
                model: model_id.clone(),
                messages: chat_messages,
                max_tokens: Some(resolve_chat_max_tokens(agent_params.max_tokens)),
                temperature: agent_params.temperature,
                system: None,
                tools: if resolved_tools.is_empty() {
                    None
                } else {
                    Some(resolved_tools.clone())
                },
                stream: Some(true),
                top_p: agent_params.top_p,
                variant: None,
                provider_options: None,
            };

            // Stream the response (matching TS streamText approach).
            let mut stream = match provider.chat_stream(request).await {
                Ok(s) => s,
                Err(e) => {
                    tracing::error!("Provider error for session {}: {}", session_id, e);
                    return Err(anyhow::anyhow!("{}", e));
                }
            };

            // Create assistant message placeholder before consuming the stream so
            // callers can observe incremental output updates.
            let assistant_index = session.messages.len();
            let assistant_message_id =
                opencode_core::id::create(opencode_core::id::Prefix::Message, true, None);
            let mut assistant_metadata = HashMap::new();
            assistant_metadata.insert(
                "model_provider".to_string(),
                serde_json::json!(&provider_id),
            );
            assistant_metadata.insert("model_id".to_string(), serde_json::json!(&model_id));
            if let Some(agent) = agent_name {
                assistant_metadata.insert("agent".to_string(), serde_json::json!(agent));
                assistant_metadata.insert("mode".to_string(), serde_json::json!(agent));
            }
            session.messages.push(SessionMessage {
                id: assistant_message_id,
                session_id: session_id.clone(),
                role: MessageRole::Assistant,
                parts: Vec::new(),
                created_at: chrono::Utc::now(),
                metadata: assistant_metadata,
                usage: None,
            });
            session.touch();
            Self::emit_session_update(update_hook.as_ref(), session);

            if snapshots_enabled {
                if let Ok(start) = Snapshot::track(Path::new(&session.directory)) {
                    pending_snapshot = Some((assistant_index, start));
                }
            }

            // Consume stream events to build the assistant message incrementally.
            // tool_calls keyed by id: (name, input_json_fragments)
            let mut tool_calls: HashMap<String, (String, String)> = HashMap::new();
            // Responses API の ToolResult 添付を tool_call_id 単位で一時保持し、
            // 今回のツール実行結果 Part に渡す。ループを跨いで誤って付与しない
            // よう、ツール実行後に必ずクリアする。
            let mut stream_tool_attachments: HashMap<String, Vec<serde_json::Value>> =
                HashMap::new();
            let mut finish_reason: Option<String> = None;
            let mut prompt_tokens: u64 = 0;
            let mut completion_tokens: u64 = 0;
            let mut last_emit = Instant::now() - Duration::from_millis(50);

            while let Some(event_result) = stream.next().await {
                if token.is_cancelled() {
                    tracing::info!("Stream cancelled for session {}", session_id);
                    break;
                }
                match event_result {
                    Ok(StreamEvent::TextDelta(text)) => {
                        if let Some(assistant) = session.messages.get_mut(assistant_index) {
                            Self::append_delta_part(assistant, false, &text);
                        }
                        session.touch();
                        Self::maybe_emit_session_update(
                            update_hook.as_ref(),
                            session,
                            &mut last_emit,
                            false,
                        );
                    }
                    Ok(StreamEvent::TextStart) | Ok(StreamEvent::TextEnd) => {}
                    Ok(StreamEvent::ReasoningStart { .. }) => {}
                    Ok(StreamEvent::ReasoningDelta { text, .. }) => {
                        if let Some(assistant) = session.messages.get_mut(assistant_index) {
                            Self::append_delta_part(assistant, true, &text);
                        }
                        session.touch();
                        Self::maybe_emit_session_update(
                            update_hook.as_ref(),
                            session,
                            &mut last_emit,
                            false,
                        );
                    }
                    Ok(StreamEvent::ReasoningEnd { .. }) => {}
                    Ok(StreamEvent::ToolCallStart { id, name }) => match tool_calls.entry(id) {
                        std::collections::hash_map::Entry::Vacant(entry) => {
                            entry.insert((name, String::new()));
                        }
                        std::collections::hash_map::Entry::Occupied(mut entry) => {
                            if entry.get().0.is_empty() {
                                entry.get_mut().0 = name;
                            }
                        }
                    },
                    Ok(StreamEvent::ToolCallDelta { id, input }) => {
                        let entry = tool_calls
                            .entry(id)
                            .or_insert_with(|| (String::new(), String::new()));
                        entry.1.push_str(&input);
                    }
                    Ok(StreamEvent::ToolCallEnd { id, name, input }) => {
                        let args_str = serde_json::to_string(&input).unwrap_or_default();
                        tool_calls.insert(id, (name, args_str));
                    }
                    Ok(StreamEvent::ToolInputStart { id, tool_name }) => {
                        match tool_calls.entry(id) {
                            std::collections::hash_map::Entry::Vacant(entry) => {
                                entry.insert((tool_name, String::new()));
                            }
                            std::collections::hash_map::Entry::Occupied(mut entry) => {
                                if entry.get().0.is_empty() {
                                    entry.get_mut().0 = tool_name;
                                }
                            }
                        }
                    }
                    Ok(StreamEvent::ToolInputDelta { id, delta }) => {
                        let entry = tool_calls
                            .entry(id)
                            .or_insert_with(|| (String::new(), String::new()));
                        entry.1.push_str(&delta);
                    }
                    Ok(StreamEvent::ToolInputEnd { .. }) => {}
                    Ok(StreamEvent::FinishStep {
                        finish_reason: fr,
                        usage,
                        ..
                    }) => {
                        finish_reason = fr;
                        prompt_tokens = usage.prompt_tokens;
                        completion_tokens = usage.completion_tokens;
                    }
                    Ok(StreamEvent::Usage {
                        prompt_tokens: pt,
                        completion_tokens: ct,
                    }) => {
                        prompt_tokens = pt;
                        completion_tokens = ct;
                    }
                    Ok(StreamEvent::Done | StreamEvent::Finish) => break,
                    Ok(StreamEvent::Start) => {}
                    Ok(StreamEvent::Error(msg)) => {
                        tracing::error!("Stream error for session {}: {}", session_id, msg);
                        return Err(anyhow::anyhow!("Provider error: {}", msg));
                    }
                    // ToolResult/ToolError come from Responses API; legacy stream
                    // doesn't produce them — tool execution is handled below.
                    // ToolResult の attachments だけを収集し、Part 生成時に渡す。
                    Ok(StreamEvent::ToolResult {
                        tool_call_id,
                        output,
                        ..
                    }) => {
                        if let Some(values) = output.attachments.as_deref() {
                            if !values.is_empty() {
                                stream_tool_attachments
                                    .entry(tool_call_id)
                                    .or_default()
                                    .extend(values.iter().cloned());
                            }
                        }
                    }
                    Ok(StreamEvent::ToolError { .. }) => {}
                    Ok(StreamEvent::StartStep) => {}
                    Err(e) => {
                        tracing::error!("Stream error for session {}: {}", session_id, e);
                        return Err(anyhow::anyhow!("{}", e));
                    }
                }
            }

            // Finalize the placeholder assistant message with tool calls and usage.
            if let Some(assistant_msg) = session.messages.get_mut(assistant_index) {
                let mut tool_args_warned = false;
                for (tc_id, (tc_name, tc_args)) in &tool_calls {
                    let input = parse_persisted_tool_arguments(tc_args, &mut tool_args_warned);
                    assistant_msg.parts.push(crate::MessagePart {
                        id: opencode_core::id::create(opencode_core::id::Prefix::Part, true, None),
                        part_type: PartType::ToolCall {
                            id: tc_id.clone(),
                            name: tc_name.clone(),
                            input,
                        },
                        created_at: chrono::Utc::now(),
                        message_id: None,
                    });
                }
                if let Some(reason) = finish_reason.clone() {
                    assistant_msg
                        .metadata
                        .insert("finish_reason".to_string(), serde_json::json!(reason));
                }
                assistant_msg.metadata.insert(
                    "completed_at".to_string(),
                    serde_json::json!(chrono::Utc::now().timestamp_millis()),
                );
                assistant_msg.metadata.insert(
                    "usage".to_string(),
                    serde_json::json!({
                        "prompt_tokens": prompt_tokens,
                        "completion_tokens": completion_tokens,
                    }),
                );
                assistant_msg.usage = Some(crate::message::MessageUsage {
                    input_tokens: prompt_tokens,
                    output_tokens: completion_tokens,
                    ..Default::default()
                });
            }

            let mut has_tool_calls = session
                .messages
                .get(assistant_index)
                .map(|message| {
                    message
                        .parts
                        .iter()
                        .any(|p| matches!(p.part_type, PartType::ToolCall { .. }))
                })
                .unwrap_or(false);

            session.touch();
            Self::emit_session_update(update_hook.as_ref(), session);

            if !post_first_step_ran {
                Self::ensure_title(session, provider.clone(), &model_id).await;
                let _ = Self::summarize_session(
                    session,
                    &session_id,
                    &provider_id,
                    &model_id,
                    provider.as_ref(),
                )
                .await;
                post_first_step_ran = true;
            }

            // Plugin hook: chat.message — notify plugins of new assistant message
            if let Some(assistant_message) = session.messages.get(assistant_index).cloned() {
                let hook_outputs = opencode_plugin::trigger_collect(
                    HookContext::new(HookEvent::ChatMessage)
                        .with_session(&session_id)
                        .with_data("model_id", serde_json::json!(&model_id))
                        .with_data("provider_id", serde_json::json!(&provider_id))
                        .with_data("message_id", serde_json::json!(&assistant_message.id))
                        .with_data("has_tool_calls", serde_json::json!(has_tool_calls))
                        .with_data("message", serde_json::json!(&assistant_message))
                        .with_data("parts", serde_json::json!(&assistant_message.parts)),
                )
                .await;
                if let Some(current_message) = session.messages.get_mut(assistant_index) {
                    apply_chat_message_hook_outputs(current_message, hook_outputs);
                }
                has_tool_calls = session
                    .messages
                    .get(assistant_index)
                    .map(|message| {
                        message
                            .parts
                            .iter()
                            .any(|p| matches!(p.part_type, PartType::ToolCall { .. }))
                    })
                    .unwrap_or(false);
            }

            if has_tool_calls {
                tracing::info!("Processing tool calls for session {}", session_id);

                let mut tool_context = opencode_tool::ToolContext::new(
                    session_id.clone(),
                    session
                        .messages
                        .last()
                        .map(|m| m.id.clone())
                        .unwrap_or_default(),
                    session.directory.clone(),
                )
                .with_agent(String::new())
                .with_abort(token.clone())
                .with_tool_output(tool_output_config.clone())
                .with_media(media_config.clone())
                .with_ask(
                    permission_callback
                        .clone()
                        .unwrap_or_else(|| Arc::new(|_req| Box::pin(async { Ok(()) })))
                        .into_callback(),
                );
                // ルートセッションは深さ 0。子セッション側で深さが更新されると
                // `task` ツールが上限を判定できる（トークン値・パスは格納しない）。
                tool_context.extra.insert(
                    opencode_tool::task::SUBAGENT_DEPTH_KEY.into(),
                    serde_json::json!(0u32),
                );

                if let Some(callback) = question_callback.clone() {
                    tool_context = tool_context.with_ask_question(
                        move |questions: Vec<opencode_tool::QuestionDef>| callback(questions),
                    );
                }

                // `todowrite` / `todoread` をセッション単位の状態へ配線する。
                // ループは複数周するため Option は clone して毎回注入する。
                if let Some(callback) = todo_update.clone() {
                    tool_context = tool_context
                        .with_todo_update(move |session_id, todos| callback(session_id, todos));
                }
                if let Some(callback) = todo_get.clone() {
                    tool_context =
                        tool_context.with_todo_get(move |session_id| callback(session_id));
                }

                // IOORDER-03: read が記録した mtime を write/edit/apply_patch の
                // stale 検出へ配線する。ループは複数周するため Arc を clone して注入。
                tool_context = with_file_time_tracking(tool_context, file_times.clone());

                let registry = Arc::new(opencode_tool::create_default_registry().await);
                if let Err(e) = Self::execute_tool_calls_with_attachments(
                    session,
                    registry,
                    tool_context,
                    provider.clone(),
                    &provider_id,
                    &model_id,
                    &stream_tool_attachments,
                )
                .await
                {
                    tracing::error!("Tool execution error for session {}: {}", session_id, e);
                }
                // 次のステップで同じ ID が使われても添付が混入しないようにする。
                stream_tool_attachments.clear();
                session.touch();
                Self::emit_session_update(update_hook.as_ref(), session);
                continue;
            }

            if finish_reason.as_deref() != Some("tool-calls") {
                tracing::info!(
                    "Prompt loop complete for session {} with finish: {:?}",
                    session_id,
                    finish_reason
                );
                break;
            }
        }

        if let Some((message_index, start)) = pending_snapshot.take() {
            if let Ok(finish) = Snapshot::track(Path::new(&session.directory)) {
                Self::record_step_snapshots(session, message_index, &start, &finish);
            }
        }

        // Abort handling: mark any pending tool calls as error when cancelled.
        // Mirrors TS processor.ts lines 393-409 where incomplete tool parts
        // are set to error status with "Tool execution aborted".
        if token.is_cancelled() {
            Self::abort_pending_tool_calls(session);
        }

        Self::prune_after_loop(session, &compaction_config);
        session.touch();
        Self::emit_session_update(update_hook.as_ref(), session);

        Ok(())
    }

    /// Store a step's start/finish snapshot hashes on its assistant message.
    /// Summary and revert read these metadata keys.
    fn record_step_snapshots(
        session: &mut Session,
        message_index: usize,
        start: &str,
        finish: &str,
    ) {
        if let Some(message) = session.messages.get_mut(message_index) {
            message
                .metadata
                .insert("step_start_snapshot".to_string(), serde_json::json!(start));
            message.metadata.insert(
                "step_finish_snapshot".to_string(),
                serde_json::json!(finish),
            );
        }
    }

    fn emit_session_update(update_hook: Option<&SessionUpdateHook>, session: &Session) {
        if let Some(hook) = update_hook {
            hook(session);
        }
    }

    fn maybe_emit_session_update(
        update_hook: Option<&SessionUpdateHook>,
        session: &Session,
        last_emit: &mut Instant,
        force: bool,
    ) {
        let elapsed = last_emit.elapsed();
        if force || elapsed >= Duration::from_millis(50) {
            Self::emit_session_update(update_hook, session);
            *last_emit = Instant::now();
        }
    }

    fn append_delta_part(message: &mut SessionMessage, reasoning: bool, delta: &str) {
        if delta.is_empty() {
            return;
        }

        for part in message.parts.iter_mut().rev() {
            match (&mut part.part_type, reasoning) {
                (PartType::Reasoning { text }, true) => {
                    text.push_str(delta);
                    return;
                }
                (PartType::Text { text, .. }, false) => {
                    text.push_str(delta);
                    return;
                }
                _ => {}
            }
        }

        message.parts.push(crate::MessagePart {
            id: opencode_core::id::create(opencode_core::id::Prefix::Part, true, None),
            part_type: if reasoning {
                PartType::Reasoning {
                    text: delta.to_string(),
                }
            } else {
                PartType::Text {
                    text: delta.to_string(),
                    synthetic: None,
                    ignored: None,
                }
            },
            created_at: chrono::Utc::now(),
            message_id: None,
        });
    }

    /// Mark any tool calls that lack a corresponding tool result as aborted.
    ///
    /// When the prompt loop is cancelled mid-execution, some tool calls in the
    /// assistant messages may not have received their results yet. This mirrors
    /// the TS abort handling in processor.ts that sets incomplete tool parts to
    /// error status with "Tool execution aborted".
    fn abort_pending_tool_calls(session: &mut Session) {
        // Collect all tool call IDs that already have a result
        let mut resolved_call_ids: std::collections::HashSet<String> =
            std::collections::HashSet::new();
        for msg in &session.messages {
            for part in &msg.parts {
                if let PartType::ToolResult { tool_call_id, .. } = &part.part_type {
                    resolved_call_ids.insert(tool_call_id.clone());
                }
            }
        }

        // Find unresolved tool calls and add error results
        let mut pending_calls: Vec<String> = Vec::new();
        for msg in &session.messages {
            for part in &msg.parts {
                if let PartType::ToolCall { id, .. } = &part.part_type {
                    if !resolved_call_ids.contains(id) {
                        pending_calls.push(id.clone());
                    }
                }
            }
        }

        if pending_calls.is_empty() {
            return;
        }

        tracing::info!(
            count = pending_calls.len(),
            "Marking pending tool calls as aborted"
        );

        // Add error results for each pending tool call to the last assistant message
        if let Some(last_assistant) = session
            .messages
            .iter_mut()
            .rev()
            .find(|m| matches!(m.role, MessageRole::Assistant))
        {
            for call_id in pending_calls {
                last_assistant.add_tool_result(&call_id, "Tool execution aborted", true);
            }
        }
    }

    pub async fn execute_tool_calls(
        session: &mut Session,
        tool_registry: Arc<opencode_tool::ToolRegistry>,
        ctx: opencode_tool::ToolContext,
        provider: Arc<dyn Provider>,
        provider_id: &str,
        model_id: &str,
    ) -> anyhow::Result<()> {
        let no_attachments: HashMap<String, Vec<serde_json::Value>> = HashMap::new();
        Self::execute_tool_calls_with_attachments(
            session,
            tool_registry,
            ctx,
            provider,
            provider_id,
            model_id,
            &no_attachments,
        )
        .await
    }

    /// `task` ツール引数から subagent 名を取り出す。
    ///
    /// `TaskTool` の正規パラメータは `subagent_type` だが、プロンプト側の
    /// 指示文は `subagent` という語を使うため、両方を受け付ける。
    /// 値が文字列でない場合は `None` を返し、Agent part の更新は行わない。
    fn task_tool_subagent_name(input: &serde_json::Value) -> Option<String> {
        let name = input
            .get("subagent_type")
            .or_else(|| input.get("subagent"))
            .and_then(|value| value.as_str())?;
        Some(name.to_string())
    }

    /// `execute_tool_calls` と同じ処理に、stream で受け取った添付を結び付ける。
    async fn execute_tool_calls_with_attachments(
        session: &mut Session,
        tool_registry: Arc<opencode_tool::ToolRegistry>,
        ctx: opencode_tool::ToolContext,
        provider: Arc<dyn Provider>,
        provider_id: &str,
        model_id: &str,
        stream_attachments: &HashMap<String, Vec<serde_json::Value>>,
    ) -> anyhow::Result<()> {
        let last_assistant = session
            .messages
            .iter()
            .rev()
            .find(|m| matches!(m.role, MessageRole::Assistant));

        let tool_calls: Vec<(String, String, serde_json::Value)> = match last_assistant {
            Some(msg) => msg
                .parts
                .iter()
                .filter_map(|p| match &p.part_type {
                    PartType::ToolCall { id, name, input } => {
                        Some((id.clone(), name.clone(), input.clone()))
                    }
                    _ => None,
                })
                .collect(),
            None => return Ok(()),
        };

        if tool_calls.is_empty() {
            return Ok(());
        }

        let subsessions = Arc::new(Mutex::new(Self::load_persisted_subsessions(session)?));
        // subsession_id（task_id）単位の writer ロックを保持するレジストリ。
        // `subsessions` の Mutex とは独立に、current 取得〜LLM 実行〜history.push
        // を跨いで同一 ID の呼び出しだけを直列化する（todo.rs の writer_lock と同型）。
        let subsession_locks: Arc<Mutex<HashMap<String, Arc<Mutex<()>>>>> =
            Arc::new(Mutex::new(HashMap::new()));
        let default_model = format!("{}:{}", provider_id, model_id);
        let ctx = Self::with_persistent_subsession_callbacks(
            ctx,
            subsessions.clone(),
            subsession_locks,
            provider,
            tool_registry.clone(),
            default_model,
        );

        let mut agent_status_updates: Vec<(String, &'static str)> = Vec::new();
        let tool_results_msg = {
            let mut msg = SessionMessage::assistant(ctx.session_id.clone());
            for (call_id, tool_name, input) in tool_calls {
                // `task` ツールが subagent 名を持つ場合、その名前で Agent part を
                // 対応付ける。input は execute に移動する前に名前を抜き出しておく。
                let task_agent_name = if tool_name == "task" {
                    Self::task_tool_subagent_name(&input)
                } else {
                    None
                };
                let mut tool_ctx = ctx.clone();
                tool_ctx.call_id = Some(call_id.clone());
                let result = match tool_registry.execute(&tool_name, input, tool_ctx).await {
                    Ok(result) => (result.output, false),
                    Err(e) => (format!("Error: {}", e), true),
                };

                if let Some(name) = task_agent_name {
                    agent_status_updates.push((name, if result.1 { "error" } else { "completed" }));
                }

                let attachments = stream_attachments.get(&call_id).and_then(|values| {
                    tool_attachments_to_file_parts(values, &ctx.session_id, &msg.id)
                });
                msg.parts.push(crate::MessagePart {
                    id: format!("prt_{}", uuid::Uuid::new_v4()),
                    part_type: PartType::ToolResult {
                        tool_call_id: call_id,
                        content: result.0,
                        is_error: result.1,
                        attachments,
                    },
                    created_at: chrono::Utc::now(),
                    message_id: None,
                });
            }
            msg
        };

        session.messages.push(tool_results_msg);
        for (name, status) in agent_status_updates {
            session.set_agent_part_status(&name, status);
        }
        let persisted = subsessions.lock().await.clone();
        Self::save_persisted_subsessions(session, &persisted);
        Ok(())
    }

    fn mcp_tools_from_session(session: &Session) -> Vec<ToolDefinition> {
        session
            .metadata
            .get("mcp_tools")
            .and_then(|v| v.as_array())
            .map(|items| {
                items
                    .iter()
                    .filter_map(|item| {
                        let name = item.get("name").and_then(|v| v.as_str())?.to_string();
                        let description = item
                            .get("description")
                            .and_then(|v| v.as_str())
                            .map(|s| s.to_string());
                        let parameters = item
                            .get("parameters")
                            .cloned()
                            .unwrap_or_else(|| serde_json::json!({"type":"object"}));
                        Some(ToolDefinition {
                            name,
                            description,
                            parameters,
                        })
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Load persisted subsessions from session metadata.
    ///
    /// A present-but-unparseable value is a corruption error, not "no
    /// subsessions": silently substituting an empty map used to let the caller
    /// erase the key on the next save. Propagate the failure instead. The error
    /// text deliberately contains neither the stored value nor any path.
    fn load_persisted_subsessions(
        session: &Session,
    ) -> anyhow::Result<HashMap<String, PersistedSubsession>> {
        let Some(value) = session.metadata.get("subsessions") else {
            return Ok(HashMap::new());
        };
        serde_json::from_value(value.clone())
            .map_err(|_| anyhow::anyhow!("persisted subsessions metadata is invalid"))
    }

    fn save_persisted_subsessions(
        session: &mut Session,
        subsessions: &HashMap<String, PersistedSubsession>,
    ) {
        if subsessions.is_empty() {
            // An empty in-memory map is not by itself proof that the persisted
            // key should be deleted. Only remove a key whose stored value is a
            // valid, empty map; never erase an unparseable value that could not
            // be loaded (explicit clear vs. silent loss).
            let known_empty = session
                .metadata
                .get("subsessions")
                .map(|value| {
                    serde_json::from_value::<HashMap<String, PersistedSubsession>>(value.clone())
                        .map(|persisted| persisted.is_empty())
                        .unwrap_or(false)
                })
                .unwrap_or(true);
            if known_empty {
                session.metadata.remove("subsessions");
            }
            return;
        }
        if let Ok(value) = serde_json::to_value(subsessions) {
            session.metadata.insert("subsessions".to_string(), value);
        }
    }

    fn with_persistent_subsession_callbacks(
        ctx: opencode_tool::ToolContext,
        subsessions: Arc<Mutex<HashMap<String, PersistedSubsession>>>,
        subsession_locks: Arc<Mutex<HashMap<String, Arc<Mutex<()>>>>>,
        provider: Arc<dyn Provider>,
        tool_registry: Arc<opencode_tool::ToolRegistry>,
        default_model: String,
    ) -> opencode_tool::ToolContext {
        let ctx = ctx.with_get_last_model({
            let default_model = default_model.clone();
            move |_session_id| {
                let default_model = default_model.clone();
                async move { Ok(Some(default_model)) }
            }
        });

        let ctx = ctx.with_create_subsession({
            let subsessions = subsessions.clone();
            move |agent, _title, model, disabled_tools| {
                let subsessions = subsessions.clone();
                async move {
                    let session_id = format!("task_{}_{}", agent, uuid::Uuid::new_v4().simple());
                    let mut state = subsessions.lock().await;
                    state.insert(
                        session_id.clone(),
                        PersistedSubsession {
                            agent,
                            model,
                            disabled_tools,
                            history: Vec::new(),
                        },
                    );
                    Ok(session_id)
                }
            }
        });

        ctx.with_prompt_subsession(move |session_id, prompt| {
            let subsessions = subsessions.clone();
            let subsession_locks = subsession_locks.clone();
            let provider = provider.clone();
            let tool_registry = tool_registry.clone();
            let default_model = default_model.clone();

            async move {
                // レジストリの Mutex は Arc のクローンを得た時点で解放し、
                // 待機中は保持しない。同一 session_id の呼び出し同士だけが
                // current 取得〜実行〜history.push の全区間で直列化される。
                let lock = {
                    let mut registry = subsession_locks.lock().await;
                    registry
                        .entry(session_id.clone())
                        .or_insert_with(|| Arc::new(Mutex::new(())))
                        .clone()
                };
                let _guard = lock.lock().await;

                let current = {
                    let state = subsessions.lock().await;
                    state.get(&session_id).cloned()
                }
                .ok_or_else(|| {
                    opencode_tool::ToolError::ExecutionError(format!(
                        "Unknown subagent session: {}. Start without task_id first.",
                        session_id
                    ))
                })?;

                let output = Self::execute_persisted_subsession_prompt(
                    &current,
                    &prompt,
                    provider,
                    tool_registry,
                    &default_model,
                )
                .await
                .map_err(|e| opencode_tool::ToolError::ExecutionError(e.to_string()))?;

                let mut state = subsessions.lock().await;
                if let Some(existing) = state.get_mut(&session_id) {
                    existing.history.push(PersistedSubsessionTurn {
                        prompt,
                        output: output.clone(),
                    });
                }
                Ok(output)
            }
        })
    }

    async fn execute_persisted_subsession_prompt(
        subsession: &PersistedSubsession,
        prompt: &str,
        provider: Arc<dyn Provider>,
        tool_registry: Arc<opencode_tool::ToolRegistry>,
        default_model: &str,
    ) -> anyhow::Result<String> {
        let mut model =
            Self::parse_model_string(subsession.model.as_deref().unwrap_or(default_model));
        if model.provider_id == "default" && model.model_id == "default" {
            model = Self::parse_model_string(default_model);
        }

        let composed_prompt = Self::compose_subsession_prompt(&subsession.history, prompt);
        let mut executor =
            SubtaskExecutor::new(&subsession.agent, &composed_prompt).with_model(model);
        executor.agent_params = AgentParams {
            max_tokens: Some(2048),
            temperature: Some(0.2),
            top_p: None,
        };

        executor
            .execute_inline(provider, &tool_registry, &subsession.disabled_tools)
            .await
    }

    fn parse_model_string(raw: &str) -> ModelRef {
        if let Some((provider_id, model_id)) = raw.split_once(':').or_else(|| raw.split_once('/')) {
            return ModelRef {
                provider_id: provider_id.to_string(),
                model_id: model_id.to_string(),
            };
        }
        if raw.is_empty() {
            return ModelRef {
                provider_id: "default".to_string(),
                model_id: "default".to_string(),
            };
        }
        ModelRef {
            provider_id: "default".to_string(),
            model_id: raw.to_string(),
        }
    }

    fn compose_subsession_prompt(history: &[PersistedSubsessionTurn], prompt: &str) -> String {
        if history.is_empty() {
            return prompt.to_string();
        }

        let history_text = history
            .iter()
            .rev()
            .take(8)
            .rev()
            .map(|turn| format!("User:\n{}\n\nAssistant:\n{}", turn.prompt, turn.output))
            .collect::<Vec<_>>()
            .join("\n\n---\n\n");

        format!(
            "Continue this subtask session.\n\nPrevious conversation:\n{}\n\nNew request:\n{}",
            history_text, prompt
        )
    }

    fn build_chat_messages(
        session_messages: &[SessionMessage],
        system_prompt: Option<&str>,
    ) -> anyhow::Result<Vec<Message>> {
        let mut messages = Vec::new();

        if let Some(system) = system_prompt {
            messages.push(Message::system(system));
        }

        for msg in session_messages {
            let content = Self::parts_to_content(&msg.parts);
            let role = match msg.role {
                MessageRole::User => Role::User,
                MessageRole::Assistant => Role::Assistant,
                MessageRole::System => Role::System,
                MessageRole::Tool => Role::Tool,
            };

            messages.push(Message {
                role,
                content,
                cache_control: None,
                provider_options: None,
            });
        }

        Ok(messages)
    }

    /// Wrap untrusted tool-result content in a `<system-reminder>` block before
    /// it is sent to the model (M-12). This is the single choke point shared by
    /// every tool-result path (shell_exec, execute_tool_calls, aborted calls and
    /// results restored from storage), so applying it here keeps all tool
    /// results consistent without touching the persisted message content.
    ///
    /// Content that already carries a `<system-reminder>` block is left as-is to
    /// avoid double wrapping — e.g. the Read tool appends its own AGENTS.md
    /// reminder, and MCP/AGENTS.md text parts are wrapped on their own.
    fn wrap_untrusted_tool_result(content: &str) -> String {
        if content.contains("<system-reminder>") {
            content.to_string()
        } else {
            SystemPrompt::system_reminder(content)
        }
    }

    fn parts_to_content(parts: &[crate::MessagePart]) -> Content {
        let has_parts = parts
            .iter()
            .any(|p| !matches!(p.part_type, PartType::Text { .. }));

        if !has_parts {
            let text = parts
                .iter()
                .filter_map(|p| match &p.part_type {
                    PartType::Text { text, .. } => Some(text.clone()),
                    _ => None,
                })
                .collect::<Vec<_>>()
                .join("\n");
            return Content::Text(text);
        }

        let content_parts: Vec<ContentPart> = parts
            .iter()
            .filter_map(|p| match &p.part_type {
                PartType::Text { text, .. } => Some(ContentPart {
                    content_type: "text".to_string(),
                    text: Some(text.clone()),
                    image_url: None,
                    tool_use: None,
                    tool_result: None,
                    cache_control: None,
                    filename: None,
                    media_type: None,
                    provider_options: None,
                }),
                PartType::ToolCall { id, name, input } => Some(ContentPart {
                    content_type: "tool_use".to_string(),
                    text: None,
                    image_url: None,
                    tool_use: Some(opencode_provider::ToolUse {
                        id: id.clone(),
                        name: name.clone(),
                        input: input.clone(),
                    }),
                    tool_result: None,
                    cache_control: None,
                    filename: None,
                    media_type: None,
                    provider_options: None,
                }),
                PartType::ToolResult {
                    tool_call_id,
                    content,
                    is_error,
                    ..
                } => Some(ContentPart {
                    content_type: "tool_result".to_string(),
                    text: None,
                    image_url: None,
                    tool_use: None,
                    tool_result: Some(opencode_provider::ToolResult {
                        tool_use_id: tool_call_id.clone(),
                        content: Self::wrap_untrusted_tool_result(content),
                        is_error: Some(*is_error),
                    }),
                    cache_control: None,
                    filename: None,
                    media_type: None,
                    provider_options: None,
                }),
                _ => None,
            })
            .collect();

        Content::Parts(content_parts)
    }

    fn collect_pending_subtasks(message: &SessionMessage) -> Vec<PendingSubtask> {
        let metadata_by_id: HashMap<String, (String, String, String)> = message
            .metadata
            .get("pending_subtasks")
            .and_then(|v| v.as_array())
            .map(|items| {
                items
                    .iter()
                    .filter_map(|item| {
                        let id = item.get("id").and_then(|v| v.as_str())?.to_string();
                        let agent = item
                            .get("agent")
                            .and_then(|v| v.as_str())
                            .unwrap_or("general")
                            .to_string();
                        let prompt = item
                            .get("prompt")
                            .and_then(|v| v.as_str())
                            .unwrap_or("")
                            .to_string();
                        let description = item
                            .get("description")
                            .and_then(|v| v.as_str())
                            .unwrap_or("")
                            .to_string();
                        Some((id, (agent, prompt, description)))
                    })
                    .collect()
            })
            .unwrap_or_default();

        message
            .parts
            .iter()
            .enumerate()
            .filter_map(|(part_index, part)| match &part.part_type {
                PartType::Subtask {
                    id,
                    description,
                    status,
                } if status == "pending" => {
                    let (agent, prompt, meta_description) = metadata_by_id
                        .get(id)
                        .cloned()
                        .unwrap_or_else(|| (id.clone(), description.clone(), description.clone()));
                    let description = if meta_description.is_empty() {
                        description.clone()
                    } else {
                        meta_description
                    };
                    let prompt = if prompt.trim().is_empty() {
                        description.clone()
                    } else {
                        prompt
                    };
                    Some(PendingSubtask {
                        part_index,
                        subtask_id: id.clone(),
                        agent,
                        prompt,
                        description,
                    })
                }
                _ => None,
            })
            .collect()
    }

    async fn process_pending_subtasks(
        session: &mut Session,
        provider: Arc<dyn Provider>,
        model_id: &str,
        provider_id: &str,
    ) -> anyhow::Result<bool> {
        let last_user_idx = session
            .messages
            .iter()
            .rposition(|m| matches!(m.role, MessageRole::User));
        let Some(last_user_idx) = last_user_idx else {
            return Ok(false);
        };

        let pending = Self::collect_pending_subtasks(&session.messages[last_user_idx]);
        if pending.is_empty() {
            return Ok(false);
        }

        let mut results: Vec<(usize, String, bool, String, String)> = Vec::new();
        let tool_registry = Arc::new(opencode_tool::create_default_registry().await);
        let mut persisted = Self::load_persisted_subsessions(session)?;
        let default_model = format!("{}:{}", provider_id, model_id);
        let user_text = session.messages[last_user_idx].get_text();

        for subtask in &pending {
            let combined_prompt = if user_text.trim().is_empty() {
                subtask.prompt.clone()
            } else {
                format!("{}\n\nSubtask: {}", user_text, subtask.prompt)
            };
            let subsession_id = format!("task_subtask_{}", subtask.subtask_id);
            persisted
                .entry(subsession_id.clone())
                .or_insert_with(|| PersistedSubsession {
                    agent: subtask.agent.clone(),
                    model: Some(default_model.clone()),
                    disabled_tools: Vec::new(),
                    history: Vec::new(),
                });
            let state_snapshot =
                persisted
                    .get(&subsession_id)
                    .cloned()
                    .unwrap_or(PersistedSubsession {
                        agent: subtask.agent.clone(),
                        model: Some(default_model.clone()),
                        disabled_tools: Vec::new(),
                        history: Vec::new(),
                    });

            match Self::execute_persisted_subsession_prompt(
                &state_snapshot,
                &combined_prompt,
                provider.clone(),
                tool_registry.clone(),
                &default_model,
            )
            .await
            {
                Ok(output) => {
                    if let Some(existing) = persisted.get_mut(&subsession_id) {
                        existing.history.push(PersistedSubsessionTurn {
                            prompt: combined_prompt,
                            output: output.clone(),
                        });
                    }
                    results.push((
                        subtask.part_index,
                        subtask.subtask_id.clone(),
                        false,
                        subtask.description.clone(),
                        output,
                    ));
                }
                Err(error) => {
                    results.push((
                        subtask.part_index,
                        subtask.subtask_id.clone(),
                        true,
                        subtask.description.clone(),
                        error.to_string(),
                    ));
                }
            }
        }

        for (part_index, subtask_id, is_error, description, output) in results {
            if let Some(part) = session.messages[last_user_idx].parts.get_mut(part_index) {
                if let PartType::Subtask { status, .. } = &mut part.part_type {
                    *status = if is_error {
                        "error".to_string()
                    } else {
                        "completed".to_string()
                    };
                }
            }

            let assistant = session.add_assistant_message();
            assistant
                .metadata
                .insert("subtask_id".to_string(), serde_json::json!(subtask_id));
            assistant.metadata.insert(
                "subtask_status".to_string(),
                serde_json::json!(if is_error { "error" } else { "completed" }),
            );
            assistant.add_text(format!(
                "Subtask `{}` {}:\n{}",
                description,
                if is_error { "failed" } else { "completed" },
                output
            ));
        }

        Self::save_persisted_subsessions(session, &persisted);

        Ok(true)
    }

    fn filter_compacted_messages(messages: &[SessionMessage]) -> Vec<SessionMessage> {
        let start = messages
            .iter()
            .rposition(|m| {
                m.parts
                    .iter()
                    .any(|p| matches!(p.part_type, PartType::Compaction { .. }))
            })
            .unwrap_or(0);
        messages[start..].to_vec()
    }

    fn token_usage_from_messages(messages: &[SessionMessage]) -> TokenUsage {
        let mut usage = TokenUsage {
            input: 0,
            output: 0,
            cache_read: 0,
            cache_write: 0,
            total: 0,
        };

        for msg in messages {
            usage.input += msg
                .metadata
                .get("tokens_input")
                .and_then(|v| v.as_u64())
                .unwrap_or(0);
            usage.output += msg
                .metadata
                .get("tokens_output")
                .and_then(|v| v.as_u64())
                .unwrap_or(0);
            usage.cache_read += msg
                .metadata
                .get("tokens_cache_read")
                .and_then(|v| v.as_u64())
                .unwrap_or(0);
            usage.cache_write += msg
                .metadata
                .get("tokens_cache_write")
                .and_then(|v| v.as_u64())
                .unwrap_or(0);
        }
        usage.total = usage.input + usage.output + usage.cache_read + usage.cache_write;
        usage
    }

    fn should_compact(
        config: &CompactionConfig,
        messages: &[SessionMessage],
        provider: &dyn Provider,
        model_id: &str,
        max_output_tokens: Option<u64>,
    ) -> bool {
        // `auto = false` must skip every compaction trigger, including the
        // character-count fallback below (the engine only gates the overflow
        // check, not the fallback).
        if !config.auto {
            return false;
        }
        let usage = Self::token_usage_from_messages(messages);
        let model = provider.get_model(model_id);
        let limits = ModelLimits {
            context: model
                .map(|info| info.context_window)
                .unwrap_or_else(|| get_model_context_limit(model_id)),
            max_input: None,
            max_output: max_output_tokens
                .or_else(|| model.map(|info| info.max_output_tokens))
                .unwrap_or(OUTPUT_TOKEN_MAX),
        };
        let engine = CompactionEngine::new(config.clone());
        if engine.is_overflow(&usage, &limits) {
            return true;
        }

        let total_chars: usize = messages
            .iter()
            .flat_map(|m| m.parts.iter())
            .filter_map(|p| match &p.part_type {
                PartType::Text { text, .. } => Some(text.len()),
                _ => None,
            })
            .sum();

        const MAX_CONTEXT_CHARS: usize = 200_000;
        total_chars > MAX_CONTEXT_CHARS
    }

    async fn ensure_title(session: &mut Session, provider: Arc<dyn Provider>, model_id: &str) {
        if !session.is_default_title() {
            return;
        }

        let first_user_text = session
            .messages
            .iter()
            .find(|m| matches!(m.role, MessageRole::User))
            .map(|m| m.get_text())
            .unwrap_or_default();

        if first_user_text.trim().is_empty() {
            return;
        }

        let title = generate_session_title_llm(&first_user_text, provider, model_id).await;
        if !title.trim().is_empty() {
            session.set_title(title);
        }
    }

    fn to_message_with_parts(
        messages: &[SessionMessage],
        provider_id: &str,
        model_id: &str,
    ) -> Vec<MessageWithParts> {
        let mut out = Vec::with_capacity(messages.len());
        let mut last_user_id = String::new();

        for msg in messages {
            let created = msg.created_at.timestamp_millis();
            let mut parts: Vec<V2Part> = msg
                .parts
                .iter()
                .filter_map(|part| match &part.part_type {
                    PartType::Text {
                        text,
                        synthetic,
                        ignored,
                    } => Some(V2Part::Text {
                        id: part.id.clone(),
                        session_id: msg.session_id.clone(),
                        message_id: msg.id.clone(),
                        text: text.clone(),
                        synthetic: *synthetic,
                        ignored: *ignored,
                        time: None,
                        metadata: None,
                    }),
                    PartType::File {
                        url,
                        filename,
                        mime,
                    } => Some(V2Part::File(crate::message_v2::FilePart {
                        id: part.id.clone(),
                        session_id: msg.session_id.clone(),
                        message_id: msg.id.clone(),
                        mime: mime.clone(),
                        url: url.clone(),
                        filename: Some(filename.clone()),
                        source: None,
                    })),
                    PartType::Compaction { summary } => {
                        Some(V2Part::Compaction(V2CompactionPart {
                            id: part.id.clone(),
                            session_id: msg.session_id.clone(),
                            message_id: msg.id.clone(),
                            summary: Some(summary.clone()),
                            auto: true,
                        }))
                    }
                    _ => None,
                })
                .collect();

            if let Some(snapshot) = msg
                .metadata
                .get("step_start_snapshot")
                .or_else(|| msg.metadata.get("snapshot"))
                .and_then(|v| v.as_str())
            {
                parts.push(V2Part::StepStart(StepStartPart {
                    id: format!("prt_{}", uuid::Uuid::new_v4()),
                    session_id: msg.session_id.clone(),
                    message_id: msg.id.clone(),
                    snapshot: Some(snapshot.to_string()),
                }));
            }
            if let Some(snapshot) = msg
                .metadata
                .get("step_finish_snapshot")
                .and_then(|v| v.as_str())
            {
                let input = msg
                    .metadata
                    .get("tokens_input")
                    .and_then(|v| v.as_i64())
                    .unwrap_or(0)
                    .clamp(0, i32::MAX as i64) as i32;
                let output = msg
                    .metadata
                    .get("tokens_output")
                    .and_then(|v| v.as_i64())
                    .unwrap_or(0)
                    .clamp(0, i32::MAX as i64) as i32;
                parts.push(V2Part::StepFinish(StepFinishPart {
                    id: format!("prt_{}", uuid::Uuid::new_v4()),
                    session_id: msg.session_id.clone(),
                    message_id: msg.id.clone(),
                    reason: msg
                        .metadata
                        .get("finish_reason")
                        .and_then(|v| v.as_str())
                        .unwrap_or("stop")
                        .to_string(),
                    snapshot: Some(snapshot.to_string()),
                    cost: msg
                        .metadata
                        .get("cost")
                        .and_then(|v| v.as_f64())
                        .unwrap_or(0.0),
                    tokens: StepTokens {
                        total: Some(input.saturating_add(output)),
                        input,
                        output,
                        reasoning: 0,
                        cache: CacheTokens { read: 0, write: 0 },
                    },
                }));
            }

            let info = match msg.role {
                MessageRole::User => {
                    last_user_id = msg.id.clone();
                    MessageInfo::User {
                        id: msg.id.clone(),
                        session_id: msg.session_id.clone(),
                        time: UserTime { created },
                        agent: msg
                            .metadata
                            .get("agent")
                            .and_then(|v| v.as_str())
                            .unwrap_or("general")
                            .to_string(),
                        model: V2ModelRef {
                            provider_id: msg
                                .metadata
                                .get("model_provider")
                                .and_then(|v| v.as_str())
                                .unwrap_or(provider_id)
                                .to_string(),
                            model_id: msg
                                .metadata
                                .get("model_id")
                                .and_then(|v| v.as_str())
                                .unwrap_or(model_id)
                                .to_string(),
                        },
                        format: None,
                        summary: None,
                        system: None,
                        tools: None,
                        variant: msg
                            .metadata
                            .get("variant")
                            .and_then(|v| v.as_str())
                            .map(|s| s.to_string()),
                    }
                }
                _ => {
                    let input = msg
                        .metadata
                        .get("tokens_input")
                        .and_then(|v| v.as_i64())
                        .unwrap_or(0)
                        .clamp(0, i32::MAX as i64) as i32;
                    let output = msg
                        .metadata
                        .get("tokens_output")
                        .and_then(|v| v.as_i64())
                        .unwrap_or(0)
                        .clamp(0, i32::MAX as i64) as i32;
                    MessageInfo::Assistant {
                        id: msg.id.clone(),
                        session_id: msg.session_id.clone(),
                        time: AssistantTime {
                            created,
                            completed: Some(created),
                        },
                        parent_id: if last_user_id.is_empty() {
                            msg.id.clone()
                        } else {
                            last_user_id.clone()
                        },
                        model_id: msg
                            .metadata
                            .get("model_id")
                            .and_then(|v| v.as_str())
                            .unwrap_or(model_id)
                            .to_string(),
                        provider_id: msg
                            .metadata
                            .get("model_provider")
                            .and_then(|v| v.as_str())
                            .unwrap_or(provider_id)
                            .to_string(),
                        mode: msg
                            .metadata
                            .get("mode")
                            .and_then(|v| v.as_str())
                            .unwrap_or("default")
                            .to_string(),
                        agent: msg
                            .metadata
                            .get("agent")
                            .and_then(|v| v.as_str())
                            .unwrap_or("general")
                            .to_string(),
                        path: MessagePath {
                            cwd: ".".to_string(),
                            root: ".".to_string(),
                        },
                        summary: None,
                        cost: msg
                            .metadata
                            .get("cost")
                            .and_then(|v| v.as_f64())
                            .unwrap_or(0.0),
                        tokens: AssistantTokens {
                            total: Some(input.saturating_add(output)),
                            input,
                            output,
                            reasoning: 0,
                            cache: CacheTokens { read: 0, write: 0 },
                        },
                        error: None,
                        structured: None,
                        variant: msg
                            .metadata
                            .get("variant")
                            .and_then(|v| v.as_str())
                            .map(|s| s.to_string()),
                        finish: msg
                            .metadata
                            .get("finish_reason")
                            .and_then(|v| v.as_str())
                            .map(|s| s.to_string()),
                    }
                }
            };

            out.push(MessageWithParts { info, parts });
        }

        out
    }

    async fn summarize_session(
        session: &mut Session,
        session_id: &str,
        provider_id: &str,
        model_id: &str,
        provider: &dyn Provider,
    ) -> anyhow::Result<()> {
        let directory = session.directory.clone();
        let worktree = std::path::Path::new(&directory);
        let last_user = session
            .messages
            .iter()
            .rev()
            .find(|m| matches!(m.role, MessageRole::User))
            .map(|m| m.id.clone())
            .unwrap_or_default();
        let messages = Self::to_message_with_parts(&session.messages, provider_id, model_id);
        summarize_into_session(
            &SummarizeInput {
                session_id: session_id.to_string(),
                message_id: last_user,
            },
            session,
            &messages,
            worktree,
            Some(provider),
            Some(model_id),
        )
        .await?;

        Ok(())
    }

    fn prune_after_loop(session: &mut Session, config: &CompactionConfig) {
        // `prune = false` must skip the whole pruning path, not just the
        // engine's return value (the engine already gates it as well).
        if !config.prune {
            return;
        }
        let mut tool_name_by_call: HashMap<String, String> = HashMap::new();
        for msg in &session.messages {
            for part in &msg.parts {
                if let PartType::ToolCall { id, name, .. } = &part.part_type {
                    tool_name_by_call.insert(id.clone(), name.clone());
                }
            }
        }

        let mut prune_messages: Vec<MessageForPrune> = session
            .messages
            .iter()
            .map(|m| {
                let parts: Vec<PruneToolPart> = m
                    .parts
                    .iter()
                    .filter_map(|p| match &p.part_type {
                        PartType::ToolResult {
                            tool_call_id,
                            content,
                            is_error,
                            ..
                        } => Some(PruneToolPart {
                            id: p.id.clone(),
                            tool: tool_name_by_call
                                .get(tool_call_id)
                                .cloned()
                                .unwrap_or_default(),
                            output: content.clone(),
                            status: if *is_error {
                                ToolPartStatus::Error
                            } else {
                                ToolPartStatus::Completed
                            },
                            compacted: None,
                        }),
                        _ => None,
                    })
                    .collect();
                MessageForPrune {
                    role: match m.role {
                        MessageRole::User => "user".to_string(),
                        _ => "assistant".to_string(),
                    },
                    parts,
                    summary: false,
                }
            })
            .collect();

        let engine = CompactionEngine::new(config.clone());
        let pruned_ids = engine.prune(&mut prune_messages);
        if pruned_ids.is_empty() {
            return;
        }
        let pruned: HashSet<String> = pruned_ids.into_iter().collect();
        for msg in &mut session.messages {
            for part in &mut msg.parts {
                if !pruned.contains(&part.id) {
                    continue;
                }
                if let PartType::ToolResult { content, .. } = &mut part.part_type {
                    let compacted = content.chars().take(200).collect::<String>();
                    *content = format!("[tool result compacted]\n{}", compacted);
                }
            }
        }

        // Record the compacting timestamp so the session DB row reflects that pruning occurred.
        session.time.compacting = Some(chrono::Utc::now().timestamp_millis());
        session.touch();
    }

    fn trigger_compaction(session: &mut Session, messages: &[SessionMessage]) -> Option<String> {
        let total_messages = messages.len();
        if total_messages < 10 {
            return None;
        }

        let keep_count = total_messages / 2;
        let summary_parts: Vec<String> = messages
            .iter()
            .take(keep_count)
            .flat_map(|m| m.parts.iter())
            .filter_map(|p| match &p.part_type {
                PartType::Text { text, .. } => Some(text.clone()),
                _ => None,
            })
            .collect();

        let summary = format!(
            "Compacted {} messages. Summary: {}...",
            total_messages - keep_count,
            summary_parts
                .join(" ")
                .chars()
                .take(500)
                .collect::<String>()
        );

        // Persist the compaction summary as a Compaction part on a new assistant message.
        // This mirrors the TS behavior where compaction creates an assistant message with
        // summary=true and a compaction part, so that filter_compacted_messages can find it.
        let mut compaction_msg = SessionMessage::assistant(session.id.clone());
        compaction_msg.parts.push(crate::MessagePart {
            id: format!("prt_{}", uuid::Uuid::new_v4()),
            part_type: PartType::Compaction {
                summary: summary.clone(),
            },
            created_at: chrono::Utc::now(),
            message_id: None,
        });
        session.messages.push(compaction_msg);

        // Set the compacting timestamp on the session.
        session.time.compacting = Some(chrono::Utc::now().timestamp_millis());
        session.touch();

        Some(summary)
    }

    /// Terminalize a successful compaction for sessions explicitly placed in
    /// `SessionStatus::Compacting` (for example by the `start_compaction` handler).
    ///
    /// Auto-compaction paths never change `status`; they only stamp
    /// `time.compacting`, so they are intentionally left untouched here.
    fn finish_compaction_if_explicit(session: &mut Session) {
        if session.status == SessionStatus::Compacting {
            session.finish_compacting();
        }
    }
}

impl Default for SessionPrompt {
    fn default() -> Self {
        Self::new(Arc::new(RwLock::new(SessionStateManager::new())))
    }
}

#[derive(Debug, Clone, thiserror::Error)]
pub enum PromptError {
    #[error("Session is busy: {0}")]
    Busy(String),
    #[error("No user message found")]
    NoUserMessage,
    #[error("Provider error: {0}")]
    Provider(String),
    #[error("Cancelled")]
    Cancelled,
}

/// Regex that matches `@reference` patterns. We use a capturing group for the
/// preceding character instead of a lookbehind (unsupported by the `regex` crate).
/// Group 1 = preceding char (or empty at start of string), Group 2 = the reference name.
const FILE_REFERENCE_REGEX: &str = r"(?:^|([^\w`]))@(\.?[^\s`,.]*(?:\.[^\s`,.]+)*)";

pub async fn resolve_prompt_parts(
    template: &str,
    worktree: &std::path::Path,
    known_agents: &[String],
) -> Vec<PartInput> {
    let mut parts = vec![PartInput::Text {
        text: template.to_string(),
    }];

    let re = regex::Regex::new(FILE_REFERENCE_REGEX).unwrap();
    let mut seen = std::collections::HashSet::new();

    for cap in re.captures_iter(template) {
        // Group 1 is the preceding char — if it matched a word char or backtick
        // the overall pattern wouldn't match (they're excluded by [^\w`]).
        // Group 2 is the actual reference name.
        if let Some(name) = cap.get(2) {
            let name = name.as_str();
            if name.is_empty() || seen.contains(name) {
                continue;
            }
            seen.insert(name.to_string());

            let filepath = if name.starts_with("~/") {
                if let Some(home) = dirs::home_dir() {
                    home.join(&name[2..])
                } else {
                    continue;
                }
            } else {
                worktree.join(name)
            };

            if let Ok(metadata) = tokio::fs::metadata(&filepath).await {
                let url = format!("file://{}", filepath.display());

                if metadata.is_dir() {
                    parts.push(PartInput::File {
                        url,
                        filename: Some(name.to_string()),
                        mime: Some("application/x-directory".to_string()),
                    });
                } else {
                    parts.push(PartInput::File {
                        url,
                        filename: Some(name.to_string()),
                        mime: Some("text/plain".to_string()),
                    });
                }
            } else if known_agents.iter().any(|a| a == name) {
                // Not a file — check if it's a known agent name
                parts.push(PartInput::Agent {
                    name: name.to_string(),
                });
            }
        }
    }

    parts
}

pub fn extract_file_references(template: &str) -> Vec<String> {
    let re = regex::Regex::new(FILE_REFERENCE_REGEX).unwrap();
    let mut seen = std::collections::HashSet::new();
    let mut result = Vec::new();

    for cap in re.captures_iter(template) {
        if let Some(name) = cap.get(2) {
            let name = name.as_str().to_string();
            if !name.is_empty() && !seen.contains(&name) {
                seen.insert(name.clone());
                result.push(name);
            }
        }
    }

    result
}

pub fn tool_definitions_from_schemas(schemas: Vec<ToolSchema>) -> Vec<ToolDefinition> {
    schemas
        .into_iter()
        .map(|s| ToolDefinition {
            name: s.name,
            description: Some(s.description),
            parameters: s.parameters,
        })
        .collect()
}

#[derive(Debug, Clone)]
pub struct ToolSchema {
    pub name: String,
    pub description: String,
    pub parameters: serde_json::Value,
}

pub struct SubtaskExecutor {
    pub agent_name: String,
    pub prompt: String,
    pub description: Option<String>,
    pub model: Option<ModelRef>,
    pub agent_params: AgentParams,
}

impl SubtaskExecutor {
    pub fn new(agent_name: &str, prompt: &str) -> Self {
        Self {
            agent_name: agent_name.to_string(),
            prompt: prompt.to_string(),
            description: None,
            model: None,
            agent_params: AgentParams::default(),
        }
    }

    pub fn with_description(mut self, description: &str) -> Self {
        self.description = Some(description.to_string());
        self
    }

    pub fn with_model(mut self, model: ModelRef) -> Self {
        self.model = Some(model);
        self
    }

    pub async fn execute(
        &self,
        provider: Arc<dyn Provider>,
        tool_registry: &opencode_tool::ToolRegistry,
        ctx: &opencode_tool::ToolContext,
    ) -> anyhow::Result<String> {
        let model = self.model.as_ref().cloned().unwrap_or(ModelRef {
            provider_id: "default".to_string(),
            model_id: "default".to_string(),
        });
        let model_ref = format!("{}:{}", model.provider_id, model.model_id);
        let title = self
            .description
            .clone()
            .unwrap_or_else(|| "Subtask".to_string());

        let subsession_id = ctx
            .do_create_subsession(
                self.agent_name.clone(),
                Some(title.clone()),
                Some(model_ref),
                vec!["todowrite".to_string(), "todoread".to_string()],
            )
            .await
            .unwrap_or_else(|_| format!("task_{}_{}", self.agent_name, uuid::Uuid::new_v4()));

        if let Ok(output) = ctx
            .do_prompt_subsession(subsession_id.clone(), self.prompt.clone())
            .await
        {
            return Ok(format!(
                "task_id: {} (for resuming to continue this task if needed)\n\n<task_result>\n{}\n</task_result>",
                subsession_id, output
            ));
        }

        let output = self.execute_inline(provider, tool_registry, &[]).await?;
        Ok(format!(
            "task_id: {} (for resuming to continue this task if needed)\n\n<task_result>\n{}\n</task_result>",
            subsession_id, output
        ))
    }

    pub async fn execute_inline(
        &self,
        provider: Arc<dyn Provider>,
        tool_registry: &opencode_tool::ToolRegistry,
        disabled_tools: &[String],
    ) -> anyhow::Result<String> {
        let model = self.model.as_ref().cloned().unwrap_or(ModelRef {
            provider_id: "default".to_string(),
            model_id: "default".to_string(),
        });
        let disabled: HashSet<&str> = disabled_tools.iter().map(|s| s.as_str()).collect();
        let tools = tool_registry.list_schemas().await;
        let tool_defs: Vec<ToolDefinition> = tools
            .into_iter()
            .filter(|s| !disabled.contains(s.name.as_str()))
            .map(|s| ToolDefinition {
                name: s.name,
                description: Some(s.description),
                parameters: s.parameters,
            })
            .collect();

        let messages = vec![Message::user(&self.prompt)];

        let request = ChatRequest {
            model: model.model_id,
            messages,
            max_tokens: Some(resolve_chat_max_tokens(self.agent_params.max_tokens)),
            temperature: self.agent_params.temperature,
            system: None,
            tools: Some(tool_defs),
            stream: Some(false),
            top_p: self.agent_params.top_p,
            variant: None,
            provider_options: None,
        };

        let response = provider.chat(request).await?;

        let output = response
            .choices
            .first()
            .and_then(|c| match &c.message.content {
                Content::Text(text) => Some(text.clone()),
                Content::Parts(parts) => parts.first().and_then(|p| p.text.clone()),
            })
            .unwrap_or_default();

        Ok(output)
    }
}

fn hook_payload_object(
    payload: &serde_json::Value,
) -> Option<&serde_json::Map<String, serde_json::Value>> {
    payload
        .get("output")
        .and_then(|value| value.as_object())
        .or_else(|| payload.as_object())
        .or_else(|| payload.get("data").and_then(|value| value.as_object()))
}

fn apply_chat_messages_hook_outputs(
    messages: &mut Vec<SessionMessage>,
    hook_outputs: Vec<opencode_plugin::HookOutput>,
) {
    for output in hook_outputs {
        let Some(payload) = output.payload.as_ref() else {
            continue;
        };
        let Some(object) = hook_payload_object(payload) else {
            continue;
        };
        let Some(next_messages) = object.get("messages").and_then(|value| value.as_array()) else {
            continue;
        };
        let parsed = serde_json::from_value::<Vec<SessionMessage>>(serde_json::Value::Array(
            next_messages.clone(),
        ));
        if let Ok(next) = parsed {
            *messages = next;
        }
    }
}

fn apply_chat_message_hook_outputs(
    message: &mut SessionMessage,
    hook_outputs: Vec<opencode_plugin::HookOutput>,
) {
    for output in hook_outputs {
        let Some(payload) = output.payload.as_ref() else {
            continue;
        };
        let Some(object) = hook_payload_object(payload) else {
            continue;
        };
        if let Some(next_message) = object.get("message") {
            if let Ok(parsed) = serde_json::from_value::<SessionMessage>(next_message.clone()) {
                *message = parsed;
            }
        }
        if let Some(next_parts) = object.get("parts").and_then(|value| value.as_array()) {
            let parsed = serde_json::from_value::<Vec<crate::MessagePart>>(
                serde_json::Value::Array(next_parts.clone()),
            );
            if let Ok(parts) = parsed {
                message.parts = parts;
            }
        }
    }
}

pub fn should_compact(messages: &[SessionMessage], max_tokens: u64) -> bool {
    let total_chars: usize = messages
        .iter()
        .map(|m| {
            m.parts
                .iter()
                .filter_map(|p| match &p.part_type {
                    PartType::Text { text, .. } => Some(text.len()),
                    _ => None,
                })
                .sum::<usize>()
        })
        .sum();

    let estimated_tokens = total_chars / 4;
    estimated_tokens > max_tokens as usize
}

/// Return the longest prefix of `text` that fits within `max_bytes` bytes and
/// ends on a UTF-8 character boundary.
///
/// A plain `&text[..max_bytes]` slice panics when a multibyte character
/// straddles the byte limit. This helper mirrors `str::floor_char_boundary`
/// using `char_indices` (the same approach as `system::trim_for_prompt`), so it
/// stays safe for Japanese and any other multibyte input while producing
/// byte-identical results for ASCII.
fn truncate_bytes(text: &str, max_bytes: usize) -> &str {
    if text.len() <= max_bytes {
        return text;
    }

    let mut end = 0;
    for (idx, ch) in text.char_indices() {
        let next = idx + ch.len_utf8();
        if next > max_bytes {
            break;
        }
        end = next;
    }
    &text[..end]
}

fn build_compaction_summary(session: &Session, messages: &[SessionMessage]) -> Option<String> {
    let text_content: String = messages
        .iter()
        .rev()
        .take(10)
        .flat_map(|m| {
            m.parts.iter().filter_map(|p| match &p.part_type {
                PartType::Text { text, .. } => Some(text.clone()),
                _ => None,
            })
        })
        .collect::<Vec<_>>()
        .join("\n");

    let summary = if text_content.trim().is_empty() {
        format!(
            "[Context Compaction Triggered]\nSession {} summarized with no recent text messages.",
            session.id
        )
    } else {
        format!(
            "[Context Compaction Triggered]\nRecent messages summarized:\n{}",
            truncate_bytes(&text_content, 500)
        )
    };

    Some(summary)
}

fn apply_compaction_summary(session: &mut Session, summary: String) -> String {
    let mut compaction_msg = SessionMessage::assistant(session.id.clone());
    compaction_msg.parts.push(crate::MessagePart {
        id: format!("prt_{}", uuid::Uuid::new_v4()),
        part_type: PartType::Compaction {
            summary: summary.clone(),
        },
        created_at: chrono::Utc::now(),
        message_id: None,
    });
    session.messages.push(compaction_msg);

    // Set the compacting timestamp on the session.
    session.time.compacting = Some(chrono::Utc::now().timestamp_millis());
    session.touch();

    summary
}

pub fn trigger_compaction(session: &mut Session, messages: &[SessionMessage]) -> Option<String> {
    if !should_compact(messages, 100000) {
        return None;
    }

    let summary = build_compaction_summary(session, messages)?;
    Some(apply_compaction_summary(session, summary))
}

/// Force compaction for an explicit summarize/compaction request.
/// This uses the existing deterministic compaction summary path without the
/// automatic overflow threshold gate.
pub fn force_compaction(session: &mut Session, messages: &[SessionMessage]) -> Option<String> {
    let summary = build_compaction_summary(session, messages)?;
    Some(apply_compaction_summary(session, summary))
}

// Additional prompt functions for advanced features

const STRUCTURED_OUTPUT_DESCRIPTION: &str = r#"Use this tool to return your final response in the requested structured format.

IMPORTANT:
- You MUST call this tool exactly once at the end of your response
- The input must be valid JSON matching the required schema
- Complete all necessary research and tool calls BEFORE calling this tool
- This tool provides your final answer - no further actions are taken after calling it"#;

const STRUCTURED_OUTPUT_SYSTEM_PROMPT: &str = r#"IMPORTANT: The user has requested structured output. You MUST use the StructuredOutput tool to provide your final response. Do NOT respond with plain text - you MUST call the StructuredOutput tool with your answer formatted according to the schema."#;

pub struct StructuredOutputConfig {
    pub schema: serde_json::Value,
}

pub fn create_structured_output_tool(schema: serde_json::Value) -> ToolDefinition {
    let mut tool_schema = schema;
    if let Some(obj) = tool_schema.as_object_mut() {
        obj.remove("$schema");
    }

    ToolDefinition {
        name: "StructuredOutput".to_string(),
        description: Some(STRUCTURED_OUTPUT_DESCRIPTION.to_string()),
        parameters: tool_schema,
    }
}

pub fn structured_output_system_prompt() -> String {
    STRUCTURED_OUTPUT_SYSTEM_PROMPT.to_string()
}

pub fn extract_structured_output(parts: &[crate::MessagePart]) -> Option<serde_json::Value> {
    for part in parts {
        if let PartType::ToolCall { name, input, .. } = &part.part_type {
            if name == "StructuredOutput" {
                return Some(input.clone());
            }
        }
    }
    None
}

const PROMPT_PLAN: &str = r#"You are in PLAN mode. The user wants you to create a plan before executing.

## Your task:
1. Understand the user's request thoroughly
2. Explore the codebase to understand the current state
3. Create a detailed plan in the plan file
4. Use the plan_exit tool when done planning

## Important:
- Do NOT make any edits or run commands (except read operations)
- Only create/modify the plan file
- Ask clarifying questions if needed
- Use explore subagent to understand the codebase"#;

const BUILD_SWITCH: &str = r#"The user has approved your plan and wants you to execute it.

## Your task:
1. Execute the plan step by step
2. Make the necessary changes to the codebase
3. Test your changes
4. Verify the implementation matches the plan

## Important:
- You may now use all tools including edit, write, bash
- Follow the plan closely but adapt as needed
- Report progress to the user"#;

pub fn insert_reminders(
    messages: &[SessionMessage],
    agent_name: &str,
    was_plan: bool,
) -> Vec<SessionMessage> {
    let last_user_idx = messages
        .iter()
        .rposition(|m| matches!(m.role, MessageRole::User));

    if let Some(idx) = last_user_idx {
        let mut messages = messages.to_vec();

        if agent_name == "plan" {
            let reminder_text = PROMPT_PLAN.to_string();
            messages[idx].parts.push(crate::MessagePart {
                id: format!("prt_{}", uuid::Uuid::new_v4()),
                part_type: PartType::Text {
                    text: reminder_text,
                    synthetic: None,
                    ignored: None,
                },
                created_at: chrono::Utc::now(),
                message_id: None,
            });
        }

        if was_plan && agent_name == "build" {
            let reminder_text = BUILD_SWITCH.to_string();
            messages[idx].parts.push(crate::MessagePart {
                id: format!("prt_{}", uuid::Uuid::new_v4()),
                part_type: PartType::Text {
                    text: reminder_text,
                    synthetic: None,
                    ignored: None,
                },
                created_at: chrono::Utc::now(),
                message_id: None,
            });
        }

        messages
    } else {
        messages.to_vec()
    }
}

pub fn was_plan_agent(messages: &[SessionMessage]) -> bool {
    messages.iter().any(|m| {
        if let Some(agent) = m.metadata.get("agent") {
            agent.as_str() == Some("plan")
        } else {
            false
        }
    })
}

pub struct ResolvedTool {
    pub name: String,
    pub description: String,
    pub parameters: serde_json::Value,
}

pub fn merge_tool_definitions(
    base: Vec<ToolDefinition>,
    extra: Vec<ToolDefinition>,
) -> Vec<ToolDefinition> {
    let mut merged: HashMap<String, ToolDefinition> = HashMap::new();
    for tool in base.into_iter().chain(extra) {
        merged.insert(tool.name.clone(), tool);
    }

    let mut tools: Vec<ToolDefinition> = merged.into_values().collect();
    tools.sort_by(|a, b| a.name.cmp(&b.name));
    tools
}

pub async fn resolve_tools_with_mcp(
    tool_registry: &opencode_tool::ToolRegistry,
    mcp_tools: Vec<ToolDefinition>,
) -> Vec<ToolDefinition> {
    let base = tool_registry
        .list_schemas()
        .await
        .into_iter()
        .map(|s| ToolDefinition {
            name: s.name,
            description: Some(s.description),
            parameters: s.parameters,
        })
        .collect();

    merge_tool_definitions(base, mcp_tools)
}

pub async fn resolve_tools_with_mcp_registry(
    tool_registry: &opencode_tool::ToolRegistry,
    mcp_registry: Option<&opencode_mcp::McpToolRegistry>,
) -> Vec<ToolDefinition> {
    let dynamic_mcp_tools = if let Some(registry) = mcp_registry {
        registry
            .list()
            .await
            .into_iter()
            .map(|tool| ToolDefinition {
                name: tool.full_name,
                description: tool.description,
                parameters: tool.input_schema,
            })
            .collect()
    } else {
        Vec::new()
    };

    resolve_tools_with_mcp(tool_registry, dynamic_mcp_tools).await
}

pub async fn resolve_tools(tool_registry: &opencode_tool::ToolRegistry) -> Vec<ToolDefinition> {
    resolve_tools_with_mcp_registry(tool_registry, None).await
}

pub fn max_steps_for_agent(agent_steps: Option<u32>) -> u32 {
    agent_steps.unwrap_or(MAX_STEPS)
}

pub fn generate_session_title(first_user_message: &str) -> String {
    let first_line = first_user_message.lines().next().unwrap_or("").trim();

    if first_line.len() > 100 {
        format!("{}...", truncate_bytes(first_line, 97))
    } else if first_line.is_empty() {
        "New Session".to_string()
    } else {
        first_line.to_string()
    }
}

/// Generate a session title using an LLM (matching TS `ensureTitle`).
/// Falls back to `generate_session_title` on any failure.
pub async fn generate_session_title_llm(
    first_user_message: &str,
    provider: Arc<dyn Provider>,
    model_id: &str,
) -> String {
    let fallback = generate_session_title(first_user_message);

    let request = ChatRequest {
        model: model_id.to_string(),
        messages: vec![Message {
            role: Role::User,
            content: Content::Text(format!(
                "Generate a short title (under 80 chars) for this conversation. \
                     Reply with ONLY the title, no quotes or explanation.\n\n{}",
                first_user_message
            )),
            cache_control: None,
            provider_options: None,
        }],
        tools: None,
        system: Some(
            "You generate concise conversation titles. Reply with only the title.".to_string(),
        ),
        max_tokens: Some(100),
        temperature: Some(0.0),
        top_p: None,
        stream: None,
        provider_options: None,
        variant: None,
    };

    match provider.chat(request).await {
        Ok(response) => {
            // Extract text from the first choice
            let text = response
                .choices
                .first()
                .map(|c| match &c.message.content {
                    Content::Text(t) => t.clone(),
                    Content::Parts(parts) => parts
                        .iter()
                        .filter_map(|p| p.text.clone())
                        .collect::<Vec<_>>()
                        .join(""),
                })
                .unwrap_or_default();

            // Clean up: remove thinking tags, take first non-empty line
            let cleaned = text
                .replace(['"', '\''], "")
                .lines()
                .map(|l| l.trim())
                .find(|l| !l.is_empty() && !l.starts_with("<think>"))
                .unwrap_or("")
                .to_string();

            if cleaned.is_empty() {
                fallback
            } else if cleaned.len() > 100 {
                format!("{}...", truncate_bytes(&cleaned, 97))
            } else {
                cleaned
            }
        }
        Err(_) => {
            // エラー本文には上流の URL や認証情報が含まれ得るためログへ出さない（R4）。
            tracing::warn!(
                event = "title_generation_failed",
                "Failed to generate title via LLM, using fallback"
            );
            fallback
        }
    }
}

/// Input for the `shell()` function.
#[derive(Debug, Clone)]
pub struct ShellInput {
    pub session_id: String,
    pub command_str: String,
    pub agent: Option<String>,
    pub model: Option<ModelRef>,
    pub abort: Option<CancellationToken>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct ShellInvocation {
    program: String,
    args: Vec<String>,
}

fn resolve_shell_invocation(shell_env: Option<&str>, command: &str) -> ShellInvocation {
    let shell = shell_env
        .filter(|s| !s.trim().is_empty())
        .unwrap_or("/bin/bash")
        .to_string();
    let shell_name = Path::new(&shell)
        .file_stem()
        .and_then(|name| name.to_str())
        .unwrap_or("")
        .to_lowercase();
    let escaped = serde_json::to_string(command).unwrap_or_else(|_| "\"\"".to_string());

    let args = match shell_name.as_str() {
        "nu" | "fish" => vec!["-c".to_string(), command.to_string()],
        "zsh" => vec![
            "-c".to_string(),
            "-l".to_string(),
            format!(
                r#"
[[ -f ~/.zshenv ]] && source ~/.zshenv >/dev/null 2>&1 || true
[[ -f "${{ZDOTDIR:-$HOME}}/.zshrc" ]] && source "${{ZDOTDIR:-$HOME}}/.zshrc" >/dev/null 2>&1 || true
eval {}
"#,
                escaped
            ),
        ],
        "bash" => vec![
            "-c".to_string(),
            "-l".to_string(),
            format!(
                r#"
shopt -s expand_aliases
[[ -f ~/.bashrc ]] && source ~/.bashrc >/dev/null 2>&1 || true
eval {}
"#,
                escaped
            ),
        ],
        "cmd" => vec!["/c".to_string(), command.to_string()],
        "powershell" | "pwsh" => vec![
            "-NoProfile".to_string(),
            "-Command".to_string(),
            command.to_string(),
        ],
        _ => vec!["-c".to_string(), command.to_string()],
    };

    ShellInvocation {
        program: shell,
        args,
    }
}

/// 子プロセスの stdout/stderr を保持する上限（1 MiB）。
const MAX_CAPTURE_BYTES: usize = 1024 * 1024;

/// 出力を `max_bytes` まで保持し、それ以降は読み捨てる。
///
/// `read_to_end` で無制限にバッファすると大量出力でメモリを食い潰す。
/// 上限に達した後も読み続けるのは、パイプが満杯になった子プロセスが
/// 終了待ちでハングするのを防ぐため。戻り値の bool は切り捨て発生を示す。
async fn read_capped<R: AsyncRead + Unpin>(mut reader: R, max_bytes: usize) -> (Vec<u8>, bool) {
    let mut buf = Vec::new();
    let mut chunk = [0u8; 8192];
    let mut truncated = false;
    loop {
        if buf.len() >= max_bytes {
            match reader.read(&mut chunk).await {
                Ok(0) | Err(_) => break,
                Ok(_) => truncated = true,
            }
            continue;
        }
        let want = chunk.len().min(max_bytes - buf.len());
        match reader.read(&mut chunk[..want]).await {
            Ok(0) | Err(_) => break,
            Ok(n) => buf.extend_from_slice(&chunk[..n]),
        }
    }
    (buf, truncated)
}

/// Execute a shell command in the session context (matching TS `SessionPrompt.shell`).
///
/// Creates a user message + assistant message with a tool call part recording
/// the shell execution and its output. The command is provided by the user
/// through the session UI and is intentionally executed as-is.
pub async fn shell_exec(input: &ShellInput, session: &mut Session) -> anyhow::Result<String> {
    // Create synthetic user message
    let _user_msg = session.add_user_message("The following tool was executed by the user");

    // Create assistant message with tool call
    let assistant_msg = session.add_assistant_message();
    let call_id = format!("call_{}", uuid::Uuid::new_v4());
    assistant_msg.add_tool_call(
        &call_id,
        "bash",
        serde_json::json!({ "command": input.command_str }),
    );

    let invocation =
        resolve_shell_invocation(std::env::var("SHELL").ok().as_deref(), &input.command_str);
    let abort = input.abort.clone().unwrap_or_default();

    let mut command = tokio::process::Command::new(&invocation.program);
    command
        .args(&invocation.args)
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped());

    let mut child = command.spawn()?;
    let mut stdout = String::new();
    let mut stderr = String::new();

    let stdout_task = child.stdout.take().map(|pipe| {
        tokio::spawn(async move {
            let (buf, truncated) = read_capped(pipe, MAX_CAPTURE_BYTES).await;
            (String::from_utf8_lossy(&buf).to_string(), truncated)
        })
    });
    let stderr_task = child.stderr.take().map(|pipe| {
        tokio::spawn(async move {
            let (buf, truncated) = read_capped(pipe, MAX_CAPTURE_BYTES).await;
            (String::from_utf8_lossy(&buf).to_string(), truncated)
        })
    });

    let mut aborted = false;
    tokio::select! {
        _ = child.wait() => {}
        _ = abort.cancelled() => {
            aborted = true;
            let _ = child.kill().await;
            let _ = child.wait().await;
        }
    }

    let mut truncated = false;
    if let Some(task) = stdout_task {
        if let Ok((out, was_truncated)) = task.await {
            stdout = out;
            truncated |= was_truncated;
        }
    }
    if let Some(task) = stderr_task {
        if let Ok((out, was_truncated)) = task.await {
            stderr = out;
            truncated |= was_truncated;
        }
    }

    let mut result = if stderr.is_empty() {
        stdout
    } else if stdout.is_empty() {
        stderr
    } else {
        format!("{}\n{}", stdout, stderr)
    };
    if truncated {
        result.push_str("\n\n<metadata>\nOutput truncated at capture limit\n</metadata>");
    }
    if aborted {
        result.push_str("\n\n<metadata>\nUser aborted the command\n</metadata>");
    }

    // Record the tool result
    assistant_msg.add_tool_result(&call_id, &result, aborted);

    Ok(result)
}

/// Input for the `command()` function.
#[derive(Debug, Clone)]
pub struct CommandInput {
    pub session_id: String,
    pub command: String,
    pub arguments: String,
    pub agent: Option<String>,
    pub model: Option<String>,
    pub message_id: Option<String>,
    pub variant: Option<String>,
}

/// Resolve a command template with arguments (matching TS `SessionPrompt.command`).
///
/// Replaces `$1`, `$2`, etc. placeholders with positional arguments,
/// and `$ARGUMENTS` with the full argument string.
pub fn resolve_command_template(template: &str, arguments: &str) -> String {
    let args: Vec<&str> = arguments.split_whitespace().collect();

    // Find the highest placeholder index
    let mut max_index = 0u32;
    let placeholder_re = regex::Regex::new(r"\$(\d+)").unwrap();
    for cap in placeholder_re.captures_iter(template) {
        if let Ok(idx) = cap[1].parse::<u32>() {
            if idx > max_index {
                max_index = idx;
            }
        }
    }

    let has_arguments_placeholder = template.contains("$ARGUMENTS");

    // Replace $N placeholders
    let mut result = placeholder_re
        .replace_all(template, |caps: &regex::Captures| {
            let idx: usize = caps[1].parse().unwrap_or(0);
            if idx == 0 || idx > args.len() {
                return String::new();
            }
            let arg_idx = idx - 1;
            // Last placeholder swallows remaining args
            if idx as u32 == max_index {
                args[arg_idx..].join(" ")
            } else {
                args.get(arg_idx).unwrap_or(&"").to_string()
            }
        })
        .to_string();

    // Replace $ARGUMENTS
    result = result.replace("$ARGUMENTS", arguments);

    // If no placeholders and user provided arguments, append them
    if max_index == 0 && !has_arguments_placeholder && !arguments.trim().is_empty() {
        result = format!("{}\n\n{}", result, arguments);
    }

    result.trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use async_trait::async_trait;
    use futures::stream;
    use opencode_provider::{
        ChatRequest, ChatResponse, Choice, ModelInfo, ProviderError, StreamEvent, StreamResult,
        StreamUsage,
    };
    use std::sync::Mutex as StdMutex;

    // tracing-subscriber を依存に追加せず、WARN イベントだけを捕捉する最小限の Subscriber。
    // (event, message, all_values): .0/.1 は従来どおり後方互換、
    // .2 に全フィールド値を退避して構造化 error の漏洩も検出する。
    type CapturedWarn = (String, String, Vec<String>);

    #[derive(Clone, Default)]
    struct WarnCapture {
        events: Arc<std::sync::Mutex<Vec<CapturedWarn>>>,
    }

    struct WarnVisitor {
        event: Option<String>,
        message: Option<String>,
        all_values: Vec<String>,
    }

    impl tracing::field::Visit for WarnVisitor {
        fn record_str(&mut self, field: &tracing::field::Field, value: &str) {
            let owned = value.to_owned();
            match field.name() {
                "event" => self.event = Some(owned.clone()),
                "message" => self.message = Some(owned.clone()),
                _ => {}
            }
            self.all_values.push(owned);
        }

        fn record_debug(&mut self, field: &tracing::field::Field, value: &dyn std::fmt::Debug) {
            let rendered = format!("{value:?}");
            if field.name() == "message" {
                self.message = Some(rendered.clone());
            }
            self.all_values.push(rendered);
        }
    }

    impl tracing::Subscriber for WarnCapture {
        fn enabled(&self, metadata: &tracing::Metadata<'_>) -> bool {
            *metadata.level() <= tracing::Level::WARN
        }

        fn new_span(&self, _attrs: &tracing::span::Attributes<'_>) -> tracing::span::Id {
            tracing::span::Id::from_u64(1)
        }

        fn record(&self, _span: &tracing::span::Id, _values: &tracing::span::Record<'_>) {}

        fn record_follows_from(&self, _span: &tracing::span::Id, _follows: &tracing::span::Id) {}

        fn event(&self, event: &tracing::Event<'_>) {
            if *event.metadata().level() > tracing::Level::WARN {
                return;
            }
            let mut visitor = WarnVisitor {
                event: None,
                message: None,
                all_values: Vec::new(),
            };
            event.record(&mut visitor);
            self.events.lock().expect("mutex poisoned").push((
                visitor.event.unwrap_or_default(),
                visitor.message.unwrap_or_default(),
                visitor.all_values,
            ));
        }

        fn enter(&self, _span: &tracing::span::Id) {}

        fn exit(&self, _span: &tracing::span::Id) {}
    }

    // message だけでなく退避した全フィールド値も検査する。
    // これにより record_debug で "error" として届く構造化エラーの漏洩も検出できる。
    fn assert_no_leak_in_warn(event: &(String, String, Vec<String>)) {
        assert!(
            !event.0.contains("leak-marker"),
            "event に leak-marker が混入"
        );
        assert!(
            !event.1.contains("leak-marker"),
            "message に leak-marker が混入"
        );
        for value in &event.2 {
            assert!(
                !value.contains("leak-marker"),
                "構造化フィールドに leak-marker が混入: {value}"
            );
        }
    }

    #[test]
    fn persisted_tool_arguments_decode_warns_once_and_defaults_to_empty_object() {
        let capture = WarnCapture::default();
        let mut warned = false;
        let parsed: Vec<serde_json::Value> =
            tracing::subscriber::with_default(capture.clone(), || {
                vec![
                    parse_persisted_tool_arguments("leak-marker-args-1", &mut warned),
                    parse_persisted_tool_arguments("leak-marker-args-2", &mut warned),
                ]
            });
        assert_eq!(parsed, vec![serde_json::json!({}), serde_json::json!({})]);

        let events = capture.events.lock().expect("mutex poisoned");
        assert_eq!(events.len(), 1, "repeated failures must warn only once");
        assert_eq!(
            events[0].0,
            "session_persisted_tool_arguments_decode_failed"
        );
        assert!(events[0]
            .1
            .contains("persisted tool arguments decode failed"));
        assert_no_leak_in_warn(&events[0]);
    }

    // 回帰テスト: 旧実装は record_debug の "error" フィールドを破棄していたため、
    // 構造化エラーが再混入しても非露出チェックが通る偽陽性だった。
    // error = %e と同等のイベントを発行し、all_values への保持と
    // 非露出アサーションの失敗を直接検証する。
    #[test]
    #[should_panic(expected = "leak-marker")]
    fn warn_visitor_retains_structured_error_and_non_exposure_check_fails() {
        let leaked_error = "secret-error-leak-marker-structure-89";
        let capture = WarnCapture::default();
        tracing::subscriber::with_default(capture.clone(), || {
            tracing::warn!(
                event = "session_persisted_tool_arguments_decode_failed",
                message = "persisted tool arguments decode failed",
                error = %leaked_error
            );
        });

        let events = capture.events.lock().expect("mutex poisoned");
        assert_eq!(events.len(), 1);
        assert!(
            events[0]
                .2
                .iter()
                .any(|value| value.contains("leak-marker")),
            "構造化 error は all_values に保持されるべき"
        );
        // 構造化 error が保持されているため、この非露出チェックは失敗する。
        assert_no_leak_in_warn(&events[0]);
    }

    #[test]
    fn persisted_tool_arguments_valid_value_does_not_warn() {
        let capture = WarnCapture::default();
        let mut warned = false;
        let parsed = tracing::subscriber::with_default(capture.clone(), || {
            parse_persisted_tool_arguments("{\"leak-marker-args-3\":1}", &mut warned)
        });
        assert_eq!(parsed, serde_json::json!({"leak-marker-args-3": 1}));
        assert!(capture.events.lock().expect("mutex poisoned").is_empty());
    }

    // -----------------------------------------------------------------------
    // R2: ChatRequest の max_tokens 既定値不整合の回帰テスト
    // -----------------------------------------------------------------------

    /// `SessionPrompt` の既定値が `LlmProcessor` と同じ共有定数へ解決され、
    /// 明示指定値が不変であることを固定する。
    #[test]
    fn chat_default_max_tokens_matches_llm_processor_and_honors_override() {
        // 未指定なら LlmProcessor と同一の共有定数（== provider 定数）になる。
        assert_eq!(resolve_chat_max_tokens(None), OUTPUT_TOKEN_MAX);
        assert_eq!(
            resolve_chat_max_tokens(None),
            opencode_provider::OUTPUT_TOKEN_MAX
        );
        // 明示指定は不変。
        assert_eq!(resolve_chat_max_tokens(Some(1234)), 1234);
    }

    /// Concurrent `start` calls must register exactly one cancellation token:
    /// the busy check and the insertion share a single lock acquisition.
    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn concurrent_start_installs_exactly_one_cancellation_token() {
        const CALLERS: usize = 32;

        let prompt = Arc::new(SessionPrompt::default());
        let barrier = Arc::new(tokio::sync::Barrier::new(CALLERS + 1));
        let mut handles = Vec::with_capacity(CALLERS);
        for _ in 0..CALLERS {
            let prompt = Arc::clone(&prompt);
            let barrier = Arc::clone(&barrier);
            handles.push(tokio::spawn(async move {
                barrier.wait().await;
                prompt.start("same-session").await
            }));
        }

        barrier.wait().await;
        let mut winners = Vec::new();
        for handle in handles {
            if let Some(token) = handle.await.expect("start task should not panic") {
                winners.push(token);
            }
        }

        assert_eq!(
            winners.len(),
            1,
            "only one concurrent start may own the cancellation token"
        );
        assert!(prompt.is_running("same-session").await);

        prompt.cancel("same-session").await;
        assert!(
            winners[0].is_cancelled(),
            "the stored token must be the one handed out by the winning start"
        );
    }

    struct StaticModelProvider {
        model: Option<ModelInfo>,
    }

    impl StaticModelProvider {
        fn with_model(model_id: &str, context_window: u64, max_output_tokens: u64) -> Self {
            Self {
                model: Some(ModelInfo {
                    id: model_id.to_string(),
                    name: "Static Model".to_string(),
                    provider: "mock".to_string(),
                    context_window,
                    max_output_tokens,
                    supports_vision: false,
                    supports_tools: false,
                    cost_per_million_input: 0.0,
                    cost_per_million_output: 0.0,
                }),
            }
        }
    }

    #[async_trait]
    impl Provider for StaticModelProvider {
        fn id(&self) -> &str {
            "mock"
        }

        fn name(&self) -> &str {
            "Mock"
        }

        fn models(&self) -> Vec<ModelInfo> {
            self.model.clone().into_iter().collect()
        }

        fn get_model(&self, id: &str) -> Option<&ModelInfo> {
            self.model.as_ref().filter(|model| model.id == id)
        }

        async fn chat(&self, _request: ChatRequest) -> Result<ChatResponse, ProviderError> {
            Err(ProviderError::InvalidRequest(
                "chat() not used in this test".to_string(),
            ))
        }

        async fn chat_stream(&self, _request: ChatRequest) -> Result<StreamResult, ProviderError> {
            Ok(Box::pin(stream::empty()))
        }
    }

    struct ScriptedStreamProvider {
        model: ModelInfo,
        events: Vec<StreamEvent>,
    }

    #[async_trait]
    impl Provider for ScriptedStreamProvider {
        fn id(&self) -> &str {
            "mock"
        }

        fn name(&self) -> &str {
            "Mock"
        }

        fn models(&self) -> Vec<ModelInfo> {
            vec![self.model.clone()]
        }

        fn get_model(&self, id: &str) -> Option<&ModelInfo> {
            if self.model.id == id {
                Some(&self.model)
            } else {
                None
            }
        }

        async fn chat(&self, _request: ChatRequest) -> Result<ChatResponse, ProviderError> {
            Err(ProviderError::InvalidRequest(
                "chat() not used in this test".to_string(),
            ))
        }

        async fn chat_stream(&self, _request: ChatRequest) -> Result<StreamResult, ProviderError> {
            Ok(Box::pin(stream::iter(
                self.events
                    .clone()
                    .into_iter()
                    .map(Result::<StreamEvent, ProviderError>::Ok),
            )))
        }
    }

    struct SequencedStreamProvider {
        model: ModelInfo,
        scripts: StdMutex<std::collections::VecDeque<Vec<StreamEvent>>>,
    }

    #[async_trait]
    impl Provider for SequencedStreamProvider {
        fn id(&self) -> &str {
            "mock"
        }

        fn name(&self) -> &str {
            "Mock"
        }

        fn models(&self) -> Vec<ModelInfo> {
            vec![self.model.clone()]
        }

        fn get_model(&self, id: &str) -> Option<&ModelInfo> {
            if self.model.id == id {
                Some(&self.model)
            } else {
                None
            }
        }

        async fn chat(&self, _request: ChatRequest) -> Result<ChatResponse, ProviderError> {
            Err(ProviderError::InvalidRequest(
                "chat() not used in this test".to_string(),
            ))
        }

        async fn chat_stream(&self, _request: ChatRequest) -> Result<StreamResult, ProviderError> {
            let events = self
                .scripts
                .lock()
                .expect("script lock should not poison")
                .pop_front()
                .unwrap_or_default();
            Ok(Box::pin(stream::iter(
                events
                    .into_iter()
                    .map(Result::<StreamEvent, ProviderError>::Ok),
            )))
        }
    }

    #[tokio::test]
    async fn question_callback_is_used_by_question_tool_calls() {
        let prompt = SessionPrompt::default();
        let mut session = Session::new("proj", ".");
        session.add_user_message("Ask me a question");

        let model = ModelInfo {
            id: "test-model".to_string(),
            name: "Test Model".to_string(),
            provider: "mock".to_string(),
            context_window: 8192,
            max_output_tokens: 1024,
            supports_vision: false,
            supports_tools: true,
            cost_per_million_input: 0.0,
            cost_per_million_output: 0.0,
        };

        let question_input = serde_json::json!({
            "questions": [{
                "question": "Continue?",
                "header": "Confirm",
                "options": [{"label": "Yes"}, {"label": "No"}],
                "multiple": false
            }]
        });

        let tool_call_script = vec![
            StreamEvent::Start,
            StreamEvent::ToolCallStart {
                id: "call_question".to_string(),
                name: "question".to_string(),
            },
            StreamEvent::ToolCallEnd {
                id: "call_question".to_string(),
                name: "question".to_string(),
                input: question_input,
            },
            StreamEvent::FinishStep {
                finish_reason: Some("tool-calls".to_string()),
                usage: StreamUsage::default(),
                provider_metadata: None,
            },
            StreamEvent::Done,
        ];

        let finish_script = vec![
            StreamEvent::Start,
            StreamEvent::TextDelta("done".to_string()),
            StreamEvent::FinishStep {
                finish_reason: Some("stop".to_string()),
                usage: StreamUsage::default(),
                provider_metadata: None,
            },
            StreamEvent::Done,
        ];

        let provider = Arc::new(SequencedStreamProvider {
            model,
            scripts: StdMutex::new(vec![tool_call_script, finish_script].into()),
        });

        let seen: Arc<StdMutex<Vec<Vec<String>>>> = Arc::new(StdMutex::new(Vec::new()));
        let seen_sink = seen.clone();
        let question_callback: QuestionCallback = Some(Arc::new(move |questions| {
            let seen = seen_sink.clone();
            Box::pin(async move {
                seen.lock()
                    .expect("question lock should not poison")
                    .push(questions.iter().map(|q| q.question.clone()).collect());
                Ok(vec![vec!["Yes".to_string()]])
            })
        }));

        prompt
            .prompt_with_update_hook(
                PromptInput {
                    session_id: session.id.clone(),
                    message_id: None,
                    model: Some(ModelRef {
                        provider_id: "mock".to_string(),
                        model_id: "test-model".to_string(),
                    }),
                    agent: None,
                    no_reply: false,
                    system: None,
                    variant: None,
                    parts: vec![PartInput::Text {
                        text: "Ask me a question".to_string(),
                    }],
                    tools: Some([("question".to_string(), true)].into_iter().collect()),
                },
                &mut session,
                provider,
                None,
                vec![ToolDefinition {
                    name: "question".to_string(),
                    description: Some("Ask the user a question".to_string()),
                    parameters: serde_json::json!({"type": "object"}),
                }],
                AgentParams::default(),
                None,
                None,
                question_callback,
            )
            .await
            .expect("prompt_with_update_hook should succeed");

        let asked = seen
            .lock()
            .expect("question lock should not poison")
            .clone();
        assert_eq!(asked, vec![vec!["Continue?".to_string()]]);

        let tool_result = session
            .messages
            .iter()
            .flat_map(|message| message.parts.iter())
            .find_map(|part| match &part.part_type {
                PartType::ToolResult {
                    content, is_error, ..
                } => Some((content.clone(), *is_error)),
                _ => None,
            })
            .expect("question tool result should be recorded");
        assert!(
            !tool_result.1,
            "question tool should not fail: {}",
            tool_result.0
        );
        assert!(tool_result.0.contains("Yes"));
    }

    #[test]
    fn filter_compacted_messages_keeps_tail_after_last_compaction() {
        let session_id = "ses_test".to_string();
        let before = SessionMessage::user(session_id.clone(), "before");
        let mut compact = SessionMessage::assistant(session_id.clone());
        compact.parts.push(crate::MessagePart {
            id: "prt_compact".to_string(),
            part_type: PartType::Compaction {
                summary: "summary".to_string(),
            },
            created_at: chrono::Utc::now(),
            message_id: None,
        });
        let after = SessionMessage::user(session_id, "after");

        let filtered = SessionPrompt::filter_compacted_messages(&[before, compact, after]);
        assert_eq!(filtered.len(), 2);
        assert!(filtered[0]
            .parts
            .iter()
            .any(|p| matches!(p.part_type, PartType::Compaction { .. })));
    }

    #[test]
    fn to_message_with_parts_preserves_text_synthetic_and_ignored() {
        let mut msg = SessionMessage::assistant("ses_test");
        msg.parts.push(crate::MessagePart {
            id: "prt_flags".to_string(),
            part_type: PartType::Text {
                text: "flagged".to_string(),
                synthetic: Some(true),
                ignored: Some(false),
            },
            created_at: chrono::Utc::now(),
            message_id: None,
        });
        msg.parts.push(crate::MessagePart {
            id: "prt_plain".to_string(),
            part_type: PartType::Text {
                text: "plain".to_string(),
                synthetic: None,
                ignored: None,
            },
            created_at: chrono::Utc::now(),
            message_id: None,
        });

        let out = SessionPrompt::to_message_with_parts(&[msg], "provider", "model");
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].parts.len(), 2);
        match &out[0].parts[0] {
            V2Part::Text {
                synthetic, ignored, ..
            } => {
                assert_eq!(*synthetic, Some(true));
                assert_eq!(*ignored, Some(false));
            }
            other => panic!("expected text part, got {other:?}"),
        }
        match &out[0].parts[1] {
            V2Part::Text {
                synthetic, ignored, ..
            } => {
                // None の既存 part では従来どおり出力が変わらない。
                assert!(synthetic.is_none());
                assert!(ignored.is_none());
                let value = serde_json::to_value(&out[0].parts[1]).unwrap();
                assert!(value.get("synthetic").is_none());
                assert!(value.get("ignored").is_none());
            }
            other => panic!("expected text part, got {other:?}"),
        }
    }

    #[test]
    fn to_message_with_parts_preserves_compaction_summary() {
        let mut msg = SessionMessage::assistant("ses_test");
        msg.parts.push(crate::MessagePart {
            id: "prt_compact".to_string(),
            part_type: PartType::Compaction {
                summary: "kept summary".to_string(),
            },
            created_at: chrono::Utc::now(),
            message_id: None,
        });

        let out = SessionPrompt::to_message_with_parts(&[msg], "provider", "model");
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].parts.len(), 1);
        match &out[0].parts[0] {
            V2Part::Compaction(part) => {
                assert_eq!(part.summary.as_deref(), Some("kept summary"));
                assert!(part.auto);
            }
            other => panic!("expected compaction part, got {other:?}"),
        }

        // 旧 V2 JSON は summary / auto が欠落していても既定値で読める。
        let legacy: V2CompactionPart = serde_json::from_value(serde_json::json!({
            "id": "prt_legacy",
            "session_id": "ses_test",
            "message_id": "msg_legacy"
        }))
        .unwrap();
        assert!(legacy.summary.is_none());
        assert!(legacy.auto, "legacy compaction must default to auto=true");
        let value = serde_json::to_value(&legacy).unwrap();
        assert!(value.get("summary").is_none());
    }

    #[test]
    fn insert_reminders_adds_plan_prompt_for_plan_agent() {
        let messages = vec![SessionMessage::user("ses_test", "plan this")];
        let output = insert_reminders(&messages, "plan", false);
        let last = output.last().unwrap();
        let injected = last
            .parts
            .iter()
            .filter_map(|p| match &p.part_type {
                PartType::Text { text, .. } => Some(text.as_str()),
                _ => None,
            })
            .collect::<Vec<_>>()
            .join("\n");
        assert!(injected.contains("You are in PLAN mode"));
    }

    #[test]
    fn insert_reminders_adds_build_switch_after_plan() {
        let mut user = SessionMessage::user("ses_test", "execute this");
        user.metadata
            .insert("agent".to_string(), serde_json::json!("plan"));
        let output = insert_reminders(&[user], "build", true);
        let last = output.last().unwrap();
        let injected = last
            .parts
            .iter()
            .filter_map(|p| match &p.part_type {
                PartType::Text { text, .. } => Some(text.as_str()),
                _ => None,
            })
            .collect::<Vec<_>>()
            .join("\n");
        assert!(injected.contains("The user has approved your plan"));
    }

    #[tokio::test]
    async fn prompt_with_update_hook_emits_incremental_snapshots() {
        let prompt = SessionPrompt::default();
        let mut session = Session::new("proj", ".");
        let provider = Arc::new(ScriptedStreamProvider {
            model: ModelInfo {
                id: "test-model".to_string(),
                name: "Test Model".to_string(),
                provider: "mock".to_string(),
                context_window: 8192,
                max_output_tokens: 1024,
                supports_vision: false,
                supports_tools: false,
                cost_per_million_input: 0.0,
                cost_per_million_output: 0.0,
            },
            events: vec![
                StreamEvent::Start,
                StreamEvent::TextDelta("Hel".to_string()),
                StreamEvent::TextDelta("lo".to_string()),
                StreamEvent::FinishStep {
                    finish_reason: Some("stop".to_string()),
                    usage: StreamUsage {
                        prompt_tokens: 3,
                        completion_tokens: 2,
                        ..Default::default()
                    },
                    provider_metadata: None,
                },
                StreamEvent::Done,
            ],
        });

        let snapshots = Arc::new(StdMutex::new(Vec::<Session>::new()));
        let snapshot_sink = snapshots.clone();
        let hook: SessionUpdateHook = Arc::new(move |snapshot| {
            snapshot_sink
                .lock()
                .expect("snapshot lock should not poison")
                .push(snapshot.clone());
        });

        let input = PromptInput {
            session_id: session.id.clone(),
            message_id: None,
            model: Some(ModelRef {
                provider_id: "mock".to_string(),
                model_id: "test-model".to_string(),
            }),
            agent: None,
            no_reply: false,
            system: None,
            variant: None,
            parts: vec![PartInput::Text {
                text: "Say hello".to_string(),
            }],
            tools: None,
        };

        prompt
            .prompt_with_update_hook(
                input,
                &mut session,
                provider,
                None,
                Vec::new(),
                AgentParams::default(),
                Some(hook),
                None,
                None,
            )
            .await
            .expect("prompt_with_update_hook should succeed");

        let snapshots_guard = snapshots.lock().expect("snapshot lock should not poison");
        assert!(snapshots_guard.len() >= 3);
        let saw_partial = snapshots_guard.iter().any(|snap| {
            snap.messages
                .iter()
                .rev()
                .find(|m| matches!(m.role, MessageRole::Assistant))
                .map(|m| m.get_text() == "Hel")
                .unwrap_or(false)
        });
        assert!(
            saw_partial,
            "expected at least one streamed partial assistant snapshot"
        );
        drop(snapshots_guard);

        let final_text = session
            .messages
            .iter()
            .rev()
            .find(|m| matches!(m.role, MessageRole::Assistant))
            .map(SessionMessage::get_text)
            .unwrap_or_default();
        assert_eq!(final_text, "Hello");
    }

    #[tokio::test]
    async fn empty_prompt_releases_running_state_and_allows_followup_prompt() {
        let prompt = SessionPrompt::default();
        let mut session = Session::new("proj", ".");
        let provider = Arc::new(ScriptedStreamProvider {
            model: ModelInfo {
                id: "test-model".to_string(),
                name: "Test Model".to_string(),
                provider: "mock".to_string(),
                context_window: 8192,
                max_output_tokens: 1024,
                supports_vision: false,
                supports_tools: false,
                cost_per_million_input: 0.0,
                cost_per_million_output: 0.0,
            },
            events: vec![
                StreamEvent::Start,
                StreamEvent::TextDelta("ok".to_string()),
                StreamEvent::FinishStep {
                    finish_reason: Some("stop".to_string()),
                    usage: StreamUsage::default(),
                    provider_metadata: None,
                },
                StreamEvent::Done,
            ],
        });

        let empty_input = PromptInput {
            session_id: session.id.clone(),
            message_id: None,
            model: Some(ModelRef {
                provider_id: "mock".to_string(),
                model_id: "test-model".to_string(),
            }),
            agent: None,
            no_reply: false,
            system: None,
            variant: None,
            parts: Vec::new(),
            tools: None,
        };
        let mut valid_input = empty_input.clone();
        valid_input.parts = vec![PartInput::Text {
            text: "Say hello".to_string(),
        }];

        let err = prompt
            .prompt_with_update_hook(
                empty_input,
                &mut session,
                provider.clone(),
                None,
                Vec::new(),
                AgentParams::default(),
                None,
                None,
                None,
            )
            .await
            .expect_err("empty prompt must fail validation");
        assert!(
            err.to_string().contains("No content in prompt"),
            "the original validation error must be preserved"
        );
        assert!(
            !prompt.is_running(&session.id).await,
            "failed create_user_message must release the execution token"
        );

        prompt
            .prompt_with_update_hook(
                valid_input,
                &mut session,
                provider,
                None,
                Vec::new(),
                AgentParams::default(),
                None,
                None,
                None,
            )
            .await
            .expect("follow-up prompt must succeed after the token is released");
        assert!(!prompt.is_running(&session.id).await);
    }

    #[tokio::test]
    async fn create_user_message_persists_pending_subtask_payload() {
        let prompt = SessionPrompt::default();
        let mut session = Session::new("proj", ".");
        let input = PromptInput {
            session_id: session.id.clone(),
            message_id: None,
            model: None,
            agent: None,
            no_reply: false,
            system: None,
            variant: None,
            tools: None,
            parts: vec![PartInput::Subtask {
                prompt: "Inspect codegen path".to_string(),
                description: Some("Inspect codegen".to_string()),
                agent: "explore".to_string(),
            }],
        };

        prompt
            .create_user_message(&input, &mut session)
            .await
            .expect("create_user_message should succeed");

        let msg = session.messages.last().expect("user message should exist");
        let pending = msg
            .metadata
            .get("pending_subtasks")
            .and_then(|v| v.as_array())
            .expect("pending_subtasks metadata should exist");
        assert_eq!(pending.len(), 1);
        assert_eq!(
            pending[0].get("agent").and_then(|v| v.as_str()),
            Some("explore")
        );
        assert_eq!(
            pending[0].get("prompt").and_then(|v| v.as_str()),
            Some("Inspect codegen path")
        );
        assert!(msg.parts.iter().any(|p| match &p.part_type {
            PartType::Subtask { status, .. } => status == "pending",
            _ => false,
        }));
    }

    #[tokio::test]
    async fn create_user_message_decodes_text_data_url() {
        let prompt = SessionPrompt::default();
        let mut session = Session::new("proj", ".");
        let input = PromptInput {
            session_id: session.id.clone(),
            message_id: None,
            model: None,
            agent: None,
            no_reply: false,
            system: None,
            variant: None,
            tools: None,
            parts: vec![PartInput::File {
                url: "data:text/plain;base64,SGVsbG8=".to_string(),
                filename: Some("inline.txt".to_string()),
                mime: Some("text/plain".to_string()),
            }],
        };

        prompt
            .create_user_message(&input, &mut session)
            .await
            .expect("create_user_message should succeed");

        let message = session.messages.last().expect("message should exist");
        let text = message
            .parts
            .iter()
            .filter_map(|part| match &part.part_type {
                PartType::Text { text, .. } => Some(text.as_str()),
                _ => None,
            })
            .collect::<Vec<_>>()
            .join("\n");

        assert!(text.contains("Hello"));
    }

    #[tokio::test]
    async fn create_user_message_file_url_with_range_reads_only_requested_lines() {
        let prompt = SessionPrompt::default();
        let mut session = Session::new("proj", ".");
        let temp_dir = tempfile::tempdir().expect("tempdir should create");
        let file_path = temp_dir.path().join("sample.rs");
        let content = (1..=30)
            .map(|n| format!("L{:02}", n))
            .collect::<Vec<_>>()
            .join("\n");
        tokio::fs::write(&file_path, content)
            .await
            .expect("write should succeed");

        let mut url = url::Url::from_file_path(&file_path).expect("file path should convert");
        url.set_query(Some("start=10&end=20"));

        let input = PromptInput {
            session_id: session.id.clone(),
            message_id: None,
            model: None,
            agent: None,
            no_reply: false,
            system: None,
            variant: None,
            tools: None,
            parts: vec![PartInput::File {
                url: url.to_string(),
                filename: Some("sample.rs".to_string()),
                mime: Some("text/plain".to_string()),
            }],
        };

        prompt
            .create_user_message(&input, &mut session)
            .await
            .expect("create_user_message should succeed");

        let message = session.messages.last().expect("message should exist");
        let text = message
            .parts
            .iter()
            .filter_map(|part| match &part.part_type {
                PartType::Text { text, .. } => Some(text.as_str()),
                _ => None,
            })
            .collect::<Vec<_>>()
            .join("\n");

        assert!(text.contains("L10"));
        assert!(text.contains("L20"));
        assert!(!text.contains("L09"));
        assert!(!text.contains("L21"));
    }

    #[tokio::test]
    async fn create_user_message_file_url_injects_nearby_instructions() {
        let prompt = SessionPrompt::default();
        let temp_dir = tempfile::tempdir().expect("tempdir should create");
        let project_root = temp_dir.path().to_path_buf();
        let src_dir = project_root.join("src");
        tokio::fs::create_dir_all(&src_dir)
            .await
            .expect("src directory should create");
        tokio::fs::write(src_dir.join("AGENTS.md"), "Prefer immutable updates")
            .await
            .expect("instructions should write");

        let file_path = src_dir.join("sample.rs");
        tokio::fs::write(&file_path, "fn main() {}")
            .await
            .expect("file should write");

        let mut session = Session::new("proj", project_root.to_string_lossy().to_string());
        let file_url = url::Url::from_file_path(&file_path)
            .expect("file path should convert")
            .to_string();
        let input = PromptInput {
            session_id: session.id.clone(),
            message_id: None,
            model: None,
            agent: None,
            no_reply: false,
            system: None,
            variant: None,
            tools: None,
            parts: vec![PartInput::File {
                url: file_url,
                filename: Some("sample.rs".to_string()),
                mime: Some("text/plain".to_string()),
            }],
        };

        prompt
            .create_user_message(&input, &mut session)
            .await
            .expect("create_user_message should succeed");

        let message = session.messages.last().expect("message should exist");
        let text = message
            .parts
            .iter()
            .filter_map(|part| match &part.part_type {
                PartType::Text { text, .. } => Some(text.as_str()),
                _ => None,
            })
            .collect::<Vec<_>>()
            .join("\n");

        assert!(text.contains("<system-reminder>"));
        assert!(text.contains("Instructions from:"));
        assert!(text.contains("Prefer immutable updates"));
    }

    #[tokio::test]
    async fn create_user_message_file_url_dedupes_instruction_injection_per_message() {
        let prompt = SessionPrompt::default();
        let temp_dir = tempfile::tempdir().expect("tempdir should create");
        let project_root = temp_dir.path().to_path_buf();
        let src_dir = project_root.join("src");
        tokio::fs::create_dir_all(&src_dir)
            .await
            .expect("src directory should create");
        tokio::fs::write(src_dir.join("AGENTS.md"), "Shared file rules")
            .await
            .expect("instructions should write");

        let file_a = src_dir.join("a.rs");
        let file_b = src_dir.join("b.rs");
        tokio::fs::write(&file_a, "fn a() {}")
            .await
            .expect("file a should write");
        tokio::fs::write(&file_b, "fn b() {}")
            .await
            .expect("file b should write");

        let mut session = Session::new("proj", project_root.to_string_lossy().to_string());
        let input = PromptInput {
            session_id: session.id.clone(),
            message_id: None,
            model: None,
            agent: None,
            no_reply: false,
            system: None,
            variant: None,
            tools: None,
            parts: vec![
                PartInput::File {
                    url: url::Url::from_file_path(&file_a)
                        .expect("file a path should convert")
                        .to_string(),
                    filename: Some("a.rs".to_string()),
                    mime: Some("text/plain".to_string()),
                },
                PartInput::File {
                    url: url::Url::from_file_path(&file_b)
                        .expect("file b path should convert")
                        .to_string(),
                    filename: Some("b.rs".to_string()),
                    mime: Some("text/plain".to_string()),
                },
            ],
        };

        prompt
            .create_user_message(&input, &mut session)
            .await
            .expect("create_user_message should succeed");

        let message = session.messages.last().expect("message should exist");
        let text = message
            .parts
            .iter()
            .filter_map(|part| match &part.part_type {
                PartType::Text { text, .. } => Some(text.as_str()),
                _ => None,
            })
            .collect::<Vec<_>>()
            .join("\n");

        assert_eq!(text.matches("Instructions from:").count(), 1);
    }

    #[tokio::test]
    async fn create_user_message_file_url_injects_agents_but_not_claude_for_file_scope() {
        let prompt = SessionPrompt::default();
        let temp_dir = tempfile::tempdir().expect("tempdir should create");
        let project_root = temp_dir.path().to_path_buf();
        let src_dir = project_root.join("src");
        tokio::fs::create_dir_all(&src_dir)
            .await
            .expect("src directory should create");
        tokio::fs::write(project_root.join("AGENTS.md"), "Root agents rule")
            .await
            .expect("root AGENTS should write");
        tokio::fs::write(src_dir.join("CLAUDE.md"), "src claude rule")
            .await
            .expect("src CLAUDE should write");

        let file_path = src_dir.join("sample.rs");
        tokio::fs::write(&file_path, "fn main() {}")
            .await
            .expect("file should write");

        let mut session = Session::new("proj", project_root.to_string_lossy().to_string());
        let file_url = url::Url::from_file_path(&file_path)
            .expect("file path should convert")
            .to_string();
        let input = PromptInput {
            session_id: session.id.clone(),
            message_id: None,
            model: None,
            agent: None,
            no_reply: false,
            system: None,
            variant: None,
            tools: None,
            parts: vec![PartInput::File {
                url: file_url,
                filename: Some("sample.rs".to_string()),
                mime: Some("text/plain".to_string()),
            }],
        };

        prompt
            .create_user_message(&input, &mut session)
            .await
            .expect("create_user_message should succeed");

        let message = session.messages.last().expect("message should exist");
        let text = message
            .parts
            .iter()
            .filter_map(|part| match &part.part_type {
                PartType::Text { text, .. } => Some(text.as_str()),
                _ => None,
            })
            .collect::<Vec<_>>()
            .join("\n");

        assert!(text.contains("Root agents rule"));
        assert!(!text.contains("src claude rule"));
    }

    #[test]
    fn shell_exec_uses_zsh_login_invocation() {
        let invocation = resolve_shell_invocation(Some("/bin/zsh"), "echo hello");
        assert_eq!(invocation.program, "/bin/zsh");
        assert_eq!(invocation.args[0], "-c");
        assert_eq!(invocation.args[1], "-l");
        assert!(invocation.args[2].contains(".zshenv"));
        assert!(invocation.args[2].contains("eval"));
    }

    #[test]
    fn shell_exec_uses_bash_login_invocation() {
        let invocation = resolve_shell_invocation(Some("/bin/bash"), "echo hello");
        assert_eq!(invocation.program, "/bin/bash");
        assert_eq!(invocation.args[0], "-c");
        assert_eq!(invocation.args[1], "-l");
        assert!(invocation.args[2].contains("shopt -s expand_aliases"));
        assert!(invocation.args[2].contains(".bashrc"));
    }

    #[tokio::test]
    async fn read_capped_truncates_output_over_limit() {
        // 外部プロセスを起動せず、上限の 2 倍のデータをメモリ上で読ませる。
        let data = vec![b'x'; MAX_CAPTURE_BYTES * 2];
        let (buf, truncated) = read_capped(std::io::Cursor::new(data), MAX_CAPTURE_BYTES).await;
        assert_eq!(buf.len(), MAX_CAPTURE_BYTES);
        assert!(truncated);
    }

    #[tokio::test]
    async fn read_capped_keeps_small_output_without_truncation() {
        let data = vec![b'a'; 1024];
        let (buf, truncated) =
            read_capped(std::io::Cursor::new(data.clone()), MAX_CAPTURE_BYTES).await;
        assert_eq!(buf, data);
        assert!(!truncated);
    }

    #[tokio::test]
    async fn read_capped_marks_exact_limit_as_not_truncated() {
        let data = vec![b'b'; MAX_CAPTURE_BYTES];
        let (buf, truncated) = read_capped(std::io::Cursor::new(data), MAX_CAPTURE_BYTES).await;
        assert_eq!(buf.len(), MAX_CAPTURE_BYTES);
        assert!(!truncated);
    }

    #[test]
    fn persisted_subsessions_roundtrip_via_session_metadata() {
        let mut session = Session::new("proj", ".");
        let mut map = HashMap::new();
        map.insert(
            "task_explore_1".to_string(),
            PersistedSubsession {
                agent: "explore".to_string(),
                model: Some("anthropic:claude".to_string()),
                disabled_tools: vec!["task".to_string()],
                history: vec![PersistedSubsessionTurn {
                    prompt: "Inspect src".to_string(),
                    output: "Done".to_string(),
                }],
            },
        );

        SessionPrompt::save_persisted_subsessions(&mut session, &map);
        let loaded = SessionPrompt::load_persisted_subsessions(&session)
            .expect("round-tripped subsessions must parse");
        assert_eq!(loaded.len(), 1);
        assert_eq!(loaded["task_explore_1"].agent, "explore");
        assert_eq!(loaded["task_explore_1"].history.len(), 1);
    }

    /// 回帰ガード (SUBSESSION-PARALLEL-CONTEXT): prompt_subsession が
    /// current 取得より前に session_id 単位のガードを取り、history.push
    /// まで保持して同一 ID の並行呼び出しを直列化していること。
    #[test]
    fn persisted_prompt_subsession_serializes_full_critical_section() {
        let source = include_str!("prompt.rs");
        let start = source
            .find("ctx.with_prompt_subsession(move |session_id, prompt|")
            .expect("callback must exist");
        let body = &source[start..];
        let body = &body[..body.find("\n        })\n").expect("callback closing")];
        let guard = body
            .find("let _guard = lock.lock().await")
            .expect("per-session guard must exist");
        let read = body
            .find("state.get(&session_id).cloned()")
            .expect("current read must exist");
        let write = body
            .find("existing.history.push")
            .expect("history write must exist");
        assert!(
            guard < read && read < write,
            "guard must cover current read through history push: {body}"
        );
    }

    /// 壊れた subsessions メタデータは空 Map ではなくエラーとして扱われ、
    /// エラー文に保存値やパスが露出しないこと。
    #[test]
    fn persisted_subsessions_load_propagates_parse_failure() {
        let mut session = Session::new("proj", ".");
        let corrupted = serde_json::json!({ "task_broken": { "agent": 42 } });
        session
            .metadata
            .insert("subsessions".to_string(), corrupted.clone());

        let err = SessionPrompt::load_persisted_subsessions(&session)
            .expect_err("corrupted metadata must not be silently treated as empty");
        assert!(
            !err.to_string().contains("task_broken"),
            "stored values must not leak into errors"
        );
        assert_eq!(
            session.metadata.get("subsessions"),
            Some(&corrupted),
            "a failed load must leave the persisted key untouched"
        );
    }

    /// 空 Map を渡しても、パース不能な既存キーは削除されないこと。
    #[test]
    fn persisted_subsessions_save_empty_keeps_unparseable_metadata() {
        let mut session = Session::new("proj", ".");
        let corrupted = serde_json::json!({ "task_broken": { "agent": 42 } });
        session
            .metadata
            .insert("subsessions".to_string(), corrupted.clone());

        SessionPrompt::save_persisted_subsessions(&mut session, &HashMap::new());

        assert_eq!(
            session.metadata.get("subsessions"),
            Some(&corrupted),
            "an empty map alone must never justify deleting persisted subsessions"
        );
    }

    /// 正当な空 Map（明示的な clear）は従来どおりキーを削除すること。
    #[test]
    fn persisted_subsessions_save_empty_clears_known_empty_metadata() {
        let mut session = Session::new("proj", ".");
        session
            .metadata
            .insert("subsessions".to_string(), serde_json::json!({}));

        SessionPrompt::save_persisted_subsessions(&mut session, &HashMap::new());

        assert!(
            !session.metadata.contains_key("subsessions"),
            "an explicitly empty map may still clear the key"
        );
    }

    #[test]
    fn parse_model_string_supports_provider_prefix() {
        let model = SessionPrompt::parse_model_string("openai:gpt-4o");
        assert_eq!(model.provider_id, "openai");
        assert_eq!(model.model_id, "gpt-4o");
    }

    #[test]
    fn compose_subsession_prompt_includes_recent_history() {
        let history = vec![PersistedSubsessionTurn {
            prompt: "Find files".to_string(),
            output: "Found 10 files".to_string(),
        }];
        let composed = SessionPrompt::compose_subsession_prompt(&history, "Continue");
        assert!(composed.contains("Previous conversation"));
        assert!(composed.contains("Find files"));
        assert!(composed.contains("Continue"));
    }

    #[tokio::test]
    async fn resolve_tools_with_mcp_registry_merges_dynamic_tools() {
        let tool_registry = opencode_tool::create_default_registry().await;
        let mcp_registry = opencode_mcp::McpToolRegistry::new();
        mcp_registry
            .register(opencode_mcp::McpTool::new(
                "github",
                "search",
                Some("Search GitHub".to_string()),
                serde_json::json!({
                    "type": "object",
                    "properties": {
                        "query": {"type": "string"}
                    }
                }),
            ))
            .await;

        let tools = resolve_tools_with_mcp_registry(&tool_registry, Some(&mcp_registry)).await;
        assert!(tools.iter().any(|t| t.name == "github_search"));
    }

    #[test]
    fn mcp_tools_from_session_reads_runtime_metadata() {
        let mut session = Session::new("proj", ".");
        session.metadata.insert(
            "mcp_tools".to_string(),
            serde_json::json!([{
                "name": "repo_search",
                "description": "Search repository",
                "parameters": {"type":"object","properties":{"q":{"type":"string"}}}
            }]),
        );

        let tools = SessionPrompt::mcp_tools_from_session(&session);
        assert_eq!(tools.len(), 1);
        assert_eq!(tools[0].name, "repo_search");
    }

    #[test]
    fn prune_after_loop_compacts_large_old_tool_results() {
        let mut session = Session::new("proj", ".");
        let session_id = session.id.clone();

        session
            .messages
            .push(SessionMessage::user(session_id.clone(), "old user message"));

        let mut old_assistant = SessionMessage::assistant(session_id.clone());
        old_assistant.add_tool_call("call_a", "bash", serde_json::json!({"command": "echo a"}));
        old_assistant.add_tool_result("call_a", "A".repeat(140_000), false);
        old_assistant.add_tool_call("call_b", "bash", serde_json::json!({"command": "echo b"}));
        old_assistant.add_tool_result("call_b", "B".repeat(140_000), false);
        session.messages.push(old_assistant);

        session
            .messages
            .push(SessionMessage::user(session_id.clone(), "new user one"));
        session
            .messages
            .push(SessionMessage::assistant(session_id.clone()));
        session
            .messages
            .push(SessionMessage::user(session_id.clone(), "new user two"));
        session.messages.push(SessionMessage::assistant(session_id));

        SessionPrompt::prune_after_loop(&mut session, &CompactionConfig::default());

        let compacted_count = session
            .messages
            .iter()
            .flat_map(|m| m.parts.iter())
            .filter_map(|p| match &p.part_type {
                PartType::ToolResult { content, .. } => Some(content),
                _ => None,
            })
            .filter(|c| c.starts_with("[tool result compacted]"))
            .count();

        assert!(
            compacted_count >= 1,
            "expected at least one tool result to be compacted"
        );
    }

    #[test]
    fn should_compact_prefers_provider_model_limits() {
        let provider = StaticModelProvider::with_model("tiny-model", 1000, 100);
        let mut msg = SessionMessage::user("ses_test", "hello");
        msg.metadata
            .insert("tokens_input".to_string(), serde_json::json!(950_u64));

        let compact = SessionPrompt::should_compact(
            &CompactionConfig::default(),
            &[msg],
            &provider,
            "tiny-model",
            None,
        );
        assert!(compact);
    }

    #[test]
    fn should_compact_auto_disabled_skips_all_triggers() {
        // Overflow path: same message as the provider-limit test above.
        let overflow_provider = StaticModelProvider::with_model("tiny-model", 1000, 100);
        let mut overflow_msg = SessionMessage::user("ses_test", "hello");
        overflow_msg
            .metadata
            .insert("tokens_input".to_string(), serde_json::json!(950_u64));
        assert!(SessionPrompt::should_compact(
            &CompactionConfig::default(),
            &[overflow_msg.clone()],
            &overflow_provider,
            "tiny-model",
            None,
        ));
        assert!(!SessionPrompt::should_compact(
            &CompactionConfig {
                auto: false,
                ..Default::default()
            },
            &[overflow_msg],
            &overflow_provider,
            "tiny-model",
            None,
        ));

        // Character-count fallback: the engine's `auto` gate does not cover
        // it, so `should_compact` must short-circuit on `auto = false`.
        let large_provider = StaticModelProvider::with_model("large-model", 1_000_000, 100);
        let large_msg = SessionMessage::user("ses_test", "x".repeat(200_001));
        assert!(SessionPrompt::should_compact(
            &CompactionConfig::default(),
            std::slice::from_ref(&large_msg),
            &large_provider,
            "large-model",
            None,
        ));
        assert!(!SessionPrompt::should_compact(
            &CompactionConfig {
                auto: false,
                ..Default::default()
            },
            &[large_msg],
            &large_provider,
            "large-model",
            None,
        ));
    }

    #[test]
    fn prune_after_loop_prune_disabled_keeps_tool_results() {
        let mut session = Session::new("proj", ".");
        let session_id = session.id.clone();
        session
            .messages
            .push(SessionMessage::user(session_id.clone(), "old user message"));

        let mut old_assistant = SessionMessage::assistant(session_id.clone());
        old_assistant.add_tool_call("call_a", "bash", serde_json::json!({"command": "echo a"}));
        old_assistant.add_tool_result("call_a", "A".repeat(140_000), false);
        session.messages.push(old_assistant);
        session
            .messages
            .push(SessionMessage::user(session_id.clone(), "new user one"));
        session.messages.push(SessionMessage::assistant(session_id));

        SessionPrompt::prune_after_loop(
            &mut session,
            &CompactionConfig {
                prune: false,
                ..Default::default()
            },
        );

        let compacted_count = session
            .messages
            .iter()
            .flat_map(|m| m.parts.iter())
            .filter_map(|p| match &p.part_type {
                PartType::ToolResult { content, .. } => Some(content),
                _ => None,
            })
            .filter(|c| c.starts_with("[tool result compacted]"))
            .count();
        assert_eq!(compacted_count, 0, "prune = false must not compact parts");
    }

    // ── COMPACT-STATUS-STUCK regression tests ──

    /// A session explicitly put into `Compacting` (as `start_compaction` does)
    /// must be restored to `Active` with `time.compacting` cleared once the
    /// in-loop compaction succeeds.
    #[test]
    fn successful_compaction_finalizes_explicit_compacting_session() {
        let mut session = Session::new("proj", ".");
        let messages: Vec<SessionMessage> = (0..12)
            .map(|_| SessionMessage::user(session.id.clone(), "context"))
            .collect();

        session.start_compacting();
        assert_eq!(session.status, SessionStatus::Compacting);
        assert!(session.time.compacting.is_some());

        assert!(
            SessionPrompt::trigger_compaction(&mut session, &messages).is_some(),
            "trigger_compaction should succeed with at least 10 messages"
        );

        // The exact terminalization applied by the prompt-loop success branch.
        SessionPrompt::finish_compaction_if_explicit(&mut session);

        assert_eq!(session.status, SessionStatus::Active);
        assert!(session.time.compacting.is_none());
    }

    /// Auto-compaction only stamps `time.compacting`; status and the stamp must
    /// remain exactly as the existing behavior after the success branch runs.
    #[test]
    fn successful_compaction_keeps_auto_compacting_session_unchanged() {
        let mut session = Session::new("proj", ".");
        let messages: Vec<SessionMessage> = (0..12)
            .map(|_| SessionMessage::user(session.id.clone(), "context"))
            .collect();

        assert_eq!(session.status, SessionStatus::Active);
        assert!(session.time.compacting.is_none());

        assert!(
            SessionPrompt::trigger_compaction(&mut session, &messages).is_some(),
            "trigger_compaction should succeed with at least 10 messages"
        );

        // trigger_compaction (auto path) sets the stamp but never changes status.
        let stamped = session.time.compacting;
        assert_eq!(session.status, SessionStatus::Active);
        assert!(stamped.is_some());

        SessionPrompt::finish_compaction_if_explicit(&mut session);

        assert_eq!(session.status, SessionStatus::Active);
        assert_eq!(session.time.compacting, stamped);
    }

    // ── PartInput serde round-trip tests ──

    #[test]
    fn part_input_text_round_trip() {
        let part = PartInput::Text {
            text: "hello".to_string(),
        };
        let json = serde_json::to_value(&part).unwrap();
        assert_eq!(json["type"], "text");
        assert_eq!(json["text"], "hello");

        let back: PartInput = serde_json::from_value(json).unwrap();
        assert!(matches!(back, PartInput::Text { text } if text == "hello"));
    }

    #[test]
    fn part_input_file_round_trip() {
        let part = PartInput::File {
            url: "file:///tmp/test.rs".to_string(),
            filename: Some("test.rs".to_string()),
            mime: Some("text/plain".to_string()),
        };
        let json = serde_json::to_value(&part).unwrap();
        assert_eq!(json["type"], "file");
        assert_eq!(json["url"], "file:///tmp/test.rs");
        assert_eq!(json["filename"], "test.rs");

        let back: PartInput = serde_json::from_value(json).unwrap();
        assert!(matches!(back, PartInput::File { url, .. } if url == "file:///tmp/test.rs"));
    }

    #[test]
    fn part_input_agent_round_trip() {
        let part = PartInput::Agent {
            name: "explore".to_string(),
        };
        let json = serde_json::to_value(&part).unwrap();
        assert_eq!(json["type"], "agent");
        assert_eq!(json["name"], "explore");

        let back: PartInput = serde_json::from_value(json).unwrap();
        assert!(matches!(back, PartInput::Agent { name } if name == "explore"));
    }

    #[test]
    fn part_input_subtask_round_trip() {
        let part = PartInput::Subtask {
            prompt: "do stuff".to_string(),
            description: Some("stuff".to_string()),
            agent: "build".to_string(),
        };
        let json = serde_json::to_value(&part).unwrap();
        assert_eq!(json["type"], "subtask");
        assert_eq!(json["agent"], "build");

        let back: PartInput = serde_json::from_value(json).unwrap();
        assert!(matches!(back, PartInput::Subtask { agent, .. } if agent == "build"));
    }

    #[test]
    fn part_input_try_from_value() {
        let val = serde_json::json!({"type": "text", "text": "hi"});
        let part = PartInput::try_from(val).unwrap();
        assert!(matches!(part, PartInput::Text { text } if text == "hi"));
    }

    #[test]
    fn part_input_try_from_invalid_value() {
        let val = serde_json::json!({"type": "unknown", "data": 42});
        assert!(PartInput::try_from(val).is_err());
    }

    #[test]
    fn part_input_parse_array_mixed() {
        let arr = serde_json::json!([
            {"type": "text", "text": "hello"},
            {"type": "agent", "name": "explore"},
            {"type": "bogus"},
            {"type": "file", "url": "file:///x", "filename": "x", "mime": "text/plain"}
        ]);
        let parts = PartInput::parse_array(&arr);
        assert_eq!(parts.len(), 3); // bogus entry skipped
        assert!(matches!(&parts[0], PartInput::Text { text } if text == "hello"));
        assert!(matches!(&parts[1], PartInput::Agent { name } if name == "explore"));
        assert!(matches!(&parts[2], PartInput::File { url, .. } if url == "file:///x"));
    }

    #[test]
    fn part_input_parse_array_non_array() {
        let val = serde_json::json!("not an array");
        assert!(PartInput::parse_array(&val).is_empty());
    }

    #[test]
    fn part_input_file_skips_none_fields_in_json() {
        let part = PartInput::File {
            url: "file:///tmp/x".to_string(),
            filename: None,
            mime: None,
        };
        let json = serde_json::to_value(&part).unwrap();
        assert!(json.get("filename").is_none());
        assert!(json.get("mime").is_none());
    }

    // ── resolve_prompt_parts tests ──

    #[tokio::test]
    async fn resolve_prompt_parts_plain_text() {
        let parts =
            resolve_prompt_parts("just plain text", std::path::Path::new("/tmp"), &[]).await;
        assert_eq!(parts.len(), 1);
        assert!(matches!(&parts[0], PartInput::Text { text } if text == "just plain text"));
    }

    #[tokio::test]
    async fn resolve_prompt_parts_agent_fallback() {
        // @explore doesn't exist as a file, but is a known agent
        let agents = vec!["explore".to_string(), "build".to_string()];
        let parts = resolve_prompt_parts(
            "check @explore for details",
            std::path::Path::new("/tmp"),
            &agents,
        )
        .await;
        assert_eq!(parts.len(), 2);
        assert!(matches!(&parts[0], PartInput::Text { .. }));
        assert!(matches!(&parts[1], PartInput::Agent { name } if name == "explore"));
    }

    #[tokio::test]
    async fn resolve_prompt_parts_deduplicates() {
        let parts = resolve_prompt_parts(
            "see @explore and @explore again",
            std::path::Path::new("/tmp"),
            &["explore".to_string()],
        )
        .await;
        // text + one agent (deduplicated)
        assert_eq!(parts.len(), 2);
    }

    #[tokio::test]
    async fn resolve_prompt_parts_real_file() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("test.rs");
        tokio::fs::write(&file, "fn main() {}").await.unwrap();

        let parts = resolve_prompt_parts("look at @test.rs", dir.path(), &[]).await;
        assert_eq!(parts.len(), 2);
        assert!(
            matches!(&parts[1], PartInput::File { mime, .. } if mime.as_deref() == Some("text/plain"))
        );
    }

    #[tokio::test]
    async fn resolve_prompt_parts_directory() {
        let dir = tempfile::tempdir().unwrap();
        let sub = dir.path().join("src");
        tokio::fs::create_dir(&sub).await.unwrap();

        let parts = resolve_prompt_parts("look at @src", dir.path(), &[]).await;
        assert_eq!(parts.len(), 2);
        assert!(
            matches!(&parts[1], PartInput::File { mime, .. } if mime.as_deref() == Some("application/x-directory"))
        );
    }

    #[test]
    fn abort_pending_tool_calls_marks_unresolved_calls_as_error() {
        let mut session = Session::new("proj", ".");
        let sid = session.id.clone();

        // Add a user message
        session
            .messages
            .push(SessionMessage::user(sid.clone(), "do something"));

        // Add an assistant message with two tool calls but only one result
        let mut assistant = SessionMessage::assistant(sid.clone());
        assistant.add_tool_call("call_1", "bash", serde_json::json!({"command": "echo a"}));
        assistant.add_tool_call("call_2", "read_file", serde_json::json!({"path": "foo.rs"}));
        assistant.add_tool_result("call_1", "output a", false);
        // call_2 has no result — simulates abort mid-execution
        session.messages.push(assistant);

        SessionPrompt::abort_pending_tool_calls(&mut session);

        // call_2 should now have an error result
        let last_assistant = session
            .messages
            .iter()
            .rev()
            .find(|m| matches!(m.role, MessageRole::Assistant))
            .unwrap();

        let error_results: Vec<_> = last_assistant
            .parts
            .iter()
            .filter(|p| matches!(
                &p.part_type,
                PartType::ToolResult { tool_call_id, is_error, content, .. }
                    if tool_call_id == "call_2" && *is_error && content == "Tool execution aborted"
            ))
            .collect();

        assert_eq!(error_results.len(), 1, "call_2 should have an error result");
    }

    #[test]
    fn abort_pending_tool_calls_noop_when_all_resolved() {
        let mut session = Session::new("proj", ".");
        let sid = session.id.clone();

        session
            .messages
            .push(SessionMessage::user(sid.clone(), "do something"));

        let mut assistant = SessionMessage::assistant(sid.clone());
        assistant.add_tool_call("call_1", "bash", serde_json::json!({"command": "echo a"}));
        assistant.add_tool_result("call_1", "output a", false);
        session.messages.push(assistant);

        let part_count_before = session.messages.last().map(|m| m.parts.len()).unwrap_or(0);

        SessionPrompt::abort_pending_tool_calls(&mut session);

        let part_count_after = session.messages.last().map(|m| m.parts.len()).unwrap_or(0);

        assert_eq!(
            part_count_before, part_count_after,
            "No new parts should be added"
        );
    }

    #[test]
    fn abort_pending_tool_calls_handles_multiple_pending() {
        let mut session = Session::new("proj", ".");
        let sid = session.id.clone();

        session
            .messages
            .push(SessionMessage::user(sid.clone(), "do something"));

        let mut assistant = SessionMessage::assistant(sid.clone());
        assistant.add_tool_call("call_1", "bash", serde_json::json!({}));
        assistant.add_tool_call("call_2", "read_file", serde_json::json!({}));
        assistant.add_tool_call("call_3", "write_file", serde_json::json!({}));
        // No results at all — all three are pending
        session.messages.push(assistant);

        SessionPrompt::abort_pending_tool_calls(&mut session);

        let last_assistant = session
            .messages
            .iter()
            .rev()
            .find(|m| matches!(m.role, MessageRole::Assistant))
            .unwrap();

        let abort_results: Vec<_> = last_assistant
            .parts
            .iter()
            .filter(|p| {
                matches!(
                    &p.part_type,
                    PartType::ToolResult { is_error, content, .. }
                        if *is_error && content == "Tool execution aborted"
                )
            })
            .collect();

        assert_eq!(
            abort_results.len(),
            3,
            "All three pending calls should be aborted"
        );
    }

    #[test]
    fn tool_results_are_wrapped_in_system_reminder_for_prompt() {
        let mut msg = SessionMessage::assistant("ses_test");
        msg.add_tool_result("call_1", "raw tool output", false);

        let Content::Parts(parts) = SessionPrompt::parts_to_content(&msg.parts) else {
            panic!("expected multi-part content");
        };
        let tool_content = parts
            .iter()
            .find_map(|p| p.tool_result.as_ref())
            .expect("expected a tool result part")
            .content
            .clone();

        assert!(tool_content.starts_with("<system-reminder>"));
        assert!(tool_content.ends_with("</system-reminder>"));
        assert!(tool_content.contains("raw tool output"));
    }

    #[test]
    fn already_wrapped_tool_results_are_not_double_wrapped() {
        let inner = SystemPrompt::system_reminder("AGENTS.md instructions");
        let payload = format!("<path>file.rs</path>\n<content>x</content>\n\n{}", inner);

        let mut msg = SessionMessage::assistant("ses_test");
        msg.add_tool_result("call_1", &payload, false);

        let Content::Parts(parts) = SessionPrompt::parts_to_content(&msg.parts) else {
            panic!("expected multi-part content");
        };
        let tool_content = parts
            .iter()
            .find_map(|p| p.tool_result.as_ref())
            .expect("expected a tool result part")
            .content
            .clone();

        assert_eq!(tool_content, payload);
        assert_eq!(tool_content.matches("<system-reminder>").count(), 1);
    }

    #[test]
    fn test_truncate_bytes_ascii_is_byte_identical() {
        let text = "abcdefghij".repeat(60);
        assert_eq!(truncate_bytes(&text, 97), &text[..97]);
        assert_eq!(truncate_bytes(&text, 500), &text[..500]);
        assert_eq!(truncate_bytes("short", 97), "short");
    }

    #[test]
    fn test_truncate_bytes_multibyte_boundary() {
        // 'あ' is 3 bytes: byte 97 lands inside the 33rd character, so a raw
        // `&text[..97]` slice would panic. The result must stop at 96 bytes.
        let text = "あ".repeat(40);
        let truncated = truncate_bytes(&text, 97);
        assert_eq!(truncated, "あ".repeat(32));
        assert!(truncated.len() <= 97);
        assert!(!truncated.contains('\u{fffd}'));

        // 500-byte budget: 166 * 3 = 498 bytes; byte 500 splits a character.
        let long = "あ".repeat(200);
        assert_eq!(truncate_bytes(&long, 500), "あ".repeat(166));
        assert!(!truncate_bytes(&long, 500).contains('\u{fffd}'));
    }

    #[test]
    fn test_generate_session_title_ascii_truncation_unchanged() {
        let title = generate_session_title(&"a".repeat(150));
        assert_eq!(title, format!("{}...", "a".repeat(97)));
    }

    #[test]
    fn test_generate_session_title_multibyte_boundary() {
        // 40 * 3 = 120 bytes > 100, and byte 97 splits a 3-byte character.
        // The old `&first_line[..97]` slice panicked on this input.
        let title = generate_session_title(&"あ".repeat(40));
        assert_eq!(title, format!("{}...", "あ".repeat(32)));
        assert!(!title.contains('\u{fffd}'));
    }

    // chat() が Err を返す Provider。エラー本文にダミーの leak-marker を含め、
    // 実際のトークン値は使わずに warn への漏洩を検証する。
    struct FailingProvider {
        model: ModelInfo,
    }

    #[async_trait]
    impl Provider for FailingProvider {
        fn id(&self) -> &str {
            "failing-mock"
        }

        fn name(&self) -> &str {
            "Failing Mock"
        }

        fn models(&self) -> Vec<ModelInfo> {
            vec![self.model.clone()]
        }

        fn get_model(&self, id: &str) -> Option<&ModelInfo> {
            if id == self.model.id {
                Some(&self.model)
            } else {
                None
            }
        }

        async fn chat(&self, _request: ChatRequest) -> Result<ChatResponse, ProviderError> {
            Err(ProviderError::ApiError(
                "dummy-error-value-leak-marker-77".to_string(),
            ))
        }

        async fn chat_stream(&self, _request: ChatRequest) -> Result<StreamResult, ProviderError> {
            Ok(Box::pin(stream::empty()))
        }
    }

    fn failing_provider() -> FailingProvider {
        FailingProvider {
            model: ModelInfo {
                id: "mock-model".to_string(),
                name: "Mock".to_string(),
                provider: "mock".to_string(),
                context_window: 8192,
                max_output_tokens: 1024,
                supports_vision: false,
                supports_tools: false,
                cost_per_million_input: 0.0,
                cost_per_million_output: 0.0,
            },
        }
    }

    #[tokio::test]
    async fn test_generate_session_title_llm_multibyte_boundary() {
        struct LongTitleProvider {
            model: ModelInfo,
        }

        #[async_trait]
        impl Provider for LongTitleProvider {
            fn id(&self) -> &str {
                "mock"
            }

            fn name(&self) -> &str {
                "Mock"
            }

            fn models(&self) -> Vec<ModelInfo> {
                vec![self.model.clone()]
            }

            fn get_model(&self, id: &str) -> Option<&ModelInfo> {
                if id == self.model.id {
                    Some(&self.model)
                } else {
                    None
                }
            }

            async fn chat(&self, _request: ChatRequest) -> Result<ChatResponse, ProviderError> {
                Ok(ChatResponse {
                    id: "chat_mock".to_string(),
                    model: self.model.id.clone(),
                    choices: vec![Choice {
                        index: 0,
                        message: Message::assistant("あ".repeat(40)),
                        finish_reason: Some("stop".to_string()),
                    }],
                    usage: None,
                })
            }

            async fn chat_stream(
                &self,
                _request: ChatRequest,
            ) -> Result<StreamResult, ProviderError> {
                Ok(Box::pin(stream::empty()))
            }
        }

        let provider = LongTitleProvider {
            model: ModelInfo {
                id: "mock-model".to_string(),
                name: "Mock".to_string(),
                provider: "mock".to_string(),
                context_window: 8192,
                max_output_tokens: 1024,
                supports_vision: false,
                supports_tools: false,
                cost_per_million_input: 0.0,
                cost_per_million_output: 0.0,
            },
        };

        let title =
            generate_session_title_llm("test input", Arc::new(provider), "mock-model").await;
        assert_eq!(title, format!("{}...", "あ".repeat(32)));
        assert!(!title.contains('\u{fffd}'));
    }

    // 回帰テスト: generate_session_title_llm の Err 分岐が固定 warn を 1 回だけ出し、
    // エラー本文（leak-marker）を event / message / 全フィールドへ漏らさないことを固定する。
    // これにより error 本文を再びログへ出す実装へ回帰すると red になる。
    #[tokio::test]
    async fn test_generate_session_title_llm_failure_warns_once_without_leaking() {
        let capture = WarnCapture::default();
        let _guard = tracing::subscriber::set_default(capture.clone());

        let first_user_message = "dummy-prompt-text-leak-marker-31";
        let title = generate_session_title_llm(
            first_user_message,
            Arc::new(failing_provider()),
            "mock-model",
        )
        .await;

        // chat() が Err を返したら generate_session_title の fallback に一致する。
        assert_eq!(
            title,
            generate_session_title(first_user_message),
            "failed chat must use the deterministic fallback title"
        );

        let events = capture.events.lock().expect("mutex poisoned");
        assert_eq!(events.len(), 1, "must warn exactly once per failed call");
        assert_eq!(events[0].0, "title_generation_failed");
        assert!(
            events[0]
                .1
                .contains("Failed to generate title via LLM, using fallback"),
            "warn message must stay fixed and not embed the error body"
        );
        assert_no_leak_in_warn(&events[0]);
    }

    #[test]
    fn test_trigger_compaction_multibyte_boundary() {
        // should_compact() needs > 100_000 estimated tokens (> 400_000 bytes).
        // 200_000 'あ' = 600_000 bytes, and truncating to 500 bytes lands
        // inside a 3-byte character in the original implementation.
        let mut session = Session::new("proj", ".");
        let messages = vec![SessionMessage::user("ses_test", "あ".repeat(200_000))];

        let summary = trigger_compaction(&mut session, &messages)
            .expect("compaction should trigger for a large multibyte message");
        assert!(summary.starts_with("[Context Compaction Triggered]"));
        assert!(summary.ends_with(&"あ".repeat(166)));
        assert!(!summary.contains('\u{fffd}'));
    }

    #[tokio::test]
    async fn add_file_part_dispatches_uppercase_schemes() {
        let prompt = SessionPrompt::default();

        // DATA: must be decoded as a data URL, not attached as a raw file URL.
        let mut msg = SessionMessage::user("s", "");
        prompt
            .add_file_part(
                &mut msg,
                "DATA:text/plain,uppercase-data",
                Some("note.txt"),
                Some("text/plain"),
                "/",
            )
            .await;
        assert!(msg.parts.iter().any(|part| matches!(
            &part.part_type,
            PartType::Text { text, .. } if text.as_str() == "uppercase-data"
        )));

        // MCP:// is parsed by url::Url, which already normalises the scheme.
        let mut msg = SessionMessage::user("s", "");
        prompt
            .add_file_part(
                &mut msg,
                "MCP://client/resource",
                Some("resource.txt"),
                Some("text/plain"),
                "/",
            )
            .await;
        assert!(msg.parts.iter().any(|part| matches!(
            &part.part_type,
            PartType::Text { text, .. } if text.contains("Reading MCP resource")
        )));

        // FILE:// must go through add_file_url_part and read the file.
        let tmp = tempfile::TempDir::new().unwrap();
        let file = tmp.path().join("content.txt");
        std::fs::write(&file, "uppercase-file").unwrap();
        let url = format!("FILE://{}", file.display());
        let root = tmp.path().to_string_lossy().to_string();
        let mut msg = SessionMessage::user("s", "");
        prompt
            .add_file_part(
                &mut msg,
                &url,
                Some("content.txt"),
                Some("text/plain"),
                &root,
            )
            .await;
        assert!(msg.parts.iter().any(|part| matches!(
            &part.part_type,
            PartType::Text { text, .. } if text.as_str() == "uppercase-file"
        )));
    }

    /// 本番 chat_stream 経路で provider の ToolResult 添付が Part に残ること。
    #[tokio::test]
    async fn tool_result_attachments_from_chat_stream_are_kept_in_part() {
        let prompt = SessionPrompt::default();
        let mut session = Session::new("proj", ".");
        session.add_user_message("Use a tool that returns an attachment");

        let model = ModelInfo {
            id: "test-model".to_string(),
            name: "Test Model".to_string(),
            provider: "mock".to_string(),
            context_window: 8192,
            max_output_tokens: 1024,
            supports_vision: false,
            supports_tools: true,
            cost_per_million_input: 0.0,
            cost_per_million_output: 0.0,
        };

        let question_input = serde_json::json!({
            "questions": [{
                "question": "Continue?",
                "header": "Confirm",
                "options": [{"label": "Yes"}, {"label": "No"}],
                "multiple": false
            }]
        });
        let attachment_url = "https://example.invalid/report.pdf";
        let tool_call_script = vec![
            StreamEvent::Start,
            StreamEvent::ToolCallStart {
                id: "call_attach".to_string(),
                name: "question".to_string(),
            },
            StreamEvent::ToolCallEnd {
                id: "call_attach".to_string(),
                name: "question".to_string(),
                input: question_input,
            },
            StreamEvent::ToolResult {
                tool_call_id: "call_attach".to_string(),
                tool_name: "question".to_string(),
                input: None,
                output: opencode_provider::ToolResultOutput {
                    output: "question result".to_string(),
                    title: String::new(),
                    metadata: HashMap::new(),
                    attachments: Some(vec![serde_json::json!({
                        "mime": "application/pdf",
                        "url": attachment_url,
                        "filename": "report.pdf",
                    })]),
                },
            },
            StreamEvent::FinishStep {
                finish_reason: Some("tool-calls".to_string()),
                usage: StreamUsage::default(),
                provider_metadata: None,
            },
            StreamEvent::Done,
        ];
        let finish_script = vec![
            StreamEvent::Start,
            StreamEvent::TextDelta("done".to_string()),
            StreamEvent::FinishStep {
                finish_reason: Some("stop".to_string()),
                usage: StreamUsage::default(),
                provider_metadata: None,
            },
            StreamEvent::Done,
        ];
        let provider = Arc::new(SequencedStreamProvider {
            model,
            scripts: StdMutex::new(vec![tool_call_script, finish_script].into()),
        });
        let question_callback: QuestionCallback = Some(Arc::new(move |_questions| {
            Box::pin(async { Ok(vec![vec!["Yes".to_string()]]) })
        }));

        prompt
            .prompt_with_update_hook(
                PromptInput {
                    session_id: session.id.clone(),
                    message_id: None,
                    model: Some(ModelRef {
                        provider_id: "mock".to_string(),
                        model_id: "test-model".to_string(),
                    }),
                    agent: None,
                    no_reply: false,
                    system: None,
                    variant: None,
                    parts: vec![PartInput::Text {
                        text: "Use a tool that returns an attachment".to_string(),
                    }],
                    tools: Some([("question".to_string(), true)].into_iter().collect()),
                },
                &mut session,
                provider,
                None,
                vec![ToolDefinition {
                    name: "question".to_string(),
                    description: Some("Ask the user a question".to_string()),
                    parameters: serde_json::json!({"type": "object"}),
                }],
                AgentParams::default(),
                None,
                None,
                question_callback,
            )
            .await
            .expect("prompt_with_update_hook should succeed");

        let files = session
            .messages
            .iter()
            .flat_map(|message| message.parts.iter())
            .find_map(|part| match &part.part_type {
                PartType::ToolResult {
                    tool_call_id,
                    attachments,
                    ..
                } if tool_call_id == "call_attach" => attachments.clone(),
                _ => None,
            })
            .expect("tool result attachments should be kept");

        assert_eq!(files.len(), 1);
        assert_eq!(files[0].mime, "application/pdf");
        assert_eq!(files[0].url, attachment_url);
        assert_eq!(files[0].filename.as_deref(), Some("report.pdf"));
        assert_eq!(files[0].session_id, session.id);

        // 添付が無い ToolResult では wire に attachments が現れない（後方互換）。
        let serialized =
            serde_json::to_value(&session.messages).expect("messages should serialize");
        let messages = serialized.as_array().expect("messages should be an array");
        let has_null_attachments = messages.iter().any(|message| {
            message
                .get("parts")
                .and_then(|parts| parts.as_array())
                .map(|parts| {
                    parts
                        .iter()
                        .any(|part| matches!(part.get("attachments"), Some(v) if v.is_null()))
                })
                .unwrap_or(false)
        });
        assert!(!has_null_attachments);
    }

    // task ツールの成否で Agent part の status が更新されることを検証するスタブ。
    struct StubTaskTool {
        fail: bool,
    }

    #[async_trait]
    impl opencode_tool::Tool for StubTaskTool {
        fn id(&self) -> &str {
            "task"
        }

        fn description(&self) -> &str {
            "stub task tool"
        }

        fn parameters(&self) -> serde_json::Value {
            serde_json::json!({"type": "object"})
        }

        async fn execute(
            &self,
            _args: serde_json::Value,
            _ctx: opencode_tool::ToolContext,
        ) -> Result<opencode_tool::ToolResult, opencode_tool::ToolError> {
            if self.fail {
                Err(opencode_tool::ToolError::ExecutionError(
                    "stub failure".to_string(),
                ))
            } else {
                Ok(opencode_tool::ToolResult::simple("stub", "stub output"))
            }
        }
    }

    fn session_with_agent_and_task_call(
        agent_names: &[&str],
        task_args: serde_json::Value,
    ) -> Session {
        let mut session = Session::new("proj", ".");
        {
            let msg = session.add_user_message("go");
            for name in agent_names {
                msg.add_agent(*name);
            }
        }
        {
            let msg = session.add_assistant_message();
            msg.add_tool_call("call_task", "task", task_args);
        }
        session
    }

    async fn run_task_tool(session: &mut Session, fail: bool) {
        let registry = Arc::new(opencode_tool::ToolRegistry::new());
        registry.register(StubTaskTool { fail }).await;
        let provider: Arc<dyn Provider> = Arc::new(StaticModelProvider::with_model(
            "mock:mock-model",
            4096,
            512,
        ));
        let ctx = opencode_tool::ToolContext::new(
            session.id.clone(),
            session
                .messages
                .last()
                .map(|m| m.id.clone())
                .unwrap_or_default(),
            session.directory.clone(),
        );
        SessionPrompt::execute_tool_calls(session, registry, ctx, provider, "mock", "mock-model")
            .await
            .expect("execute_tool_calls should succeed");
    }

    fn agent_statuses(session: &Session) -> Vec<(&str, &str)> {
        session
            .messages
            .iter()
            .flat_map(|m| m.parts.iter())
            .filter_map(|p| match &p.part_type {
                PartType::Agent { name, status } => Some((name.as_str(), status.as_str())),
                _ => None,
            })
            .collect()
    }

    #[tokio::test]
    async fn task_tool_success_marks_agent_part_completed() {
        let mut session = session_with_agent_and_task_call(
            &["build"],
            serde_json::json!({
                "subagent_type": "build",
                "description": "stub",
                "prompt": "stub"
            }),
        );

        run_task_tool(&mut session, false).await;

        assert_eq!(agent_statuses(&session), vec![("build", "completed")]);
    }

    #[tokio::test]
    async fn task_tool_failure_marks_agent_part_error() {
        let mut session = session_with_agent_and_task_call(
            &["build"],
            serde_json::json!({
                "subagent_type": "build",
                "description": "stub",
                "prompt": "stub"
            }),
        );

        run_task_tool(&mut session, true).await;

        assert_eq!(agent_statuses(&session), vec![("build", "error")]);
    }

    #[tokio::test]
    async fn task_tool_no_matching_agent_part_is_noop() {
        let mut session = session_with_agent_and_task_call(
            &["build"],
            serde_json::json!({
                "subagent_type": "explore",
                "description": "stub",
                "prompt": "stub"
            }),
        );

        run_task_tool(&mut session, false).await;

        // 対応する Agent part が無ければ何も更新しない。
        assert_eq!(agent_statuses(&session), vec![("build", "pending")]);
    }

    #[tokio::test]
    async fn task_tool_updates_all_duplicate_agent_parts_deterministically() {
        let mut session = session_with_agent_and_task_call(
            &["build", "explore", "build"],
            serde_json::json!({
                "subagent_type": "build",
                "description": "stub",
                "prompt": "stub"
            }),
        );

        run_task_tool(&mut session, false).await;

        // 同名は全て更新する（最新のみではない）。決定論的に全件 completed。
        assert_eq!(
            agent_statuses(&session),
            vec![
                ("build", "completed"),
                ("explore", "pending"),
                ("build", "completed"),
            ]
        );
    }

    #[tokio::test]
    async fn task_tool_accepts_subagent_alias_field() {
        let mut session = session_with_agent_and_task_call(
            &["build"],
            serde_json::json!({
                "subagent": "build",
                "description": "stub",
                "prompt": "stub"
            }),
        );

        run_task_tool(&mut session, false).await;

        // プロンプト指示文の "subagent: <name>" にも対応する。
        assert_eq!(agent_statuses(&session), vec![("build", "completed")]);
    }

    // ---- IOORDER-03: file_time_read / file_time_assert の本番配線回帰テスト ----

    fn file_time_test_context(file_times: FileTimeMap) -> opencode_tool::ToolContext {
        with_file_time_tracking(
            opencode_tool::ToolContext::new(
                "sess-file-time".to_string(),
                "msg-file-time".to_string(),
                std::env::temp_dir().to_string_lossy().to_string(),
            ),
            file_times,
        )
    }

    fn file_time_stamp(path: &Path) -> FileStamp {
        let metadata = std::fs::metadata(path).expect("metadata");
        (metadata.modified().expect("mtime"), metadata.len())
    }

    async fn recorded_file_time_stamp(file_times: &FileTimeMap, path: &str) -> FileStamp {
        file_times
            .lock()
            .await
            .get(&("sess-file-time".to_string(), normalized_file_time_key(path)))
            .copied()
            .expect("read callback must record stamp")
    }

    #[tokio::test]
    async fn file_time_assert_is_noop_without_prior_read() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("never-read.txt");
        std::fs::write(&path, b"content").expect("write");
        let path_str = path.to_string_lossy().to_string();

        let file_times: FileTimeMap = Arc::new(Mutex::new(HashMap::new()));
        let ctx = file_time_test_context(file_times);

        // read していないキーは従来の no-op と同じく Ok。
        ctx.do_file_time_assert(path_str)
            .await
            .expect("untracked file must not be rejected");
    }

    #[tokio::test]
    async fn file_time_assert_ok_when_unchanged_and_err_after_external_change() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("tracked.txt");
        std::fs::write(&path, b"original").expect("write");
        let path_str = path.to_string_lossy().to_string();

        let file_times: FileTimeMap = Arc::new(Mutex::new(HashMap::new()));
        let ctx = file_time_test_context(file_times.clone());

        // read で (mtime, size) を記録し、変更がなければ assert は Ok。
        ctx.do_file_time_read(path_str.clone())
            .await
            .expect("read callback");
        let recorded = recorded_file_time_stamp(&file_times, &path_str).await;
        assert_eq!(recorded, file_time_stamp(&path));
        ctx.do_file_time_assert(path_str.clone())
            .await
            .expect("unchanged file must be accepted");

        // 外部変更で stamp が変われば stale として検出される。
        for _ in 0..50 {
            std::fs::write(&path, b"changed externally").expect("write");
            if file_time_stamp(&path) != recorded {
                break;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        assert_ne!(
            file_time_stamp(&path),
            recorded,
            "external write must change stamp"
        );

        let err = ctx
            .do_file_time_assert(path_str.clone())
            .await
            .expect_err("stale file must be rejected");
        assert!(
            matches!(&err, opencode_tool::ToolError::ExecutionError(msg) if msg.as_str() == "File changed since read"),
            "unexpected error: {err:?}"
        );
        // エラー文言は固定文言のみで、パス値を含まない。
        assert!(!err.to_string().contains(path_str.as_str()));
    }

    #[tokio::test]
    async fn file_time_assert_detects_size_change_even_when_mtime_matches() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("size-tracked.txt");
        std::fs::write(&path, b"AB").expect("write");
        let path_str = path.to_string_lossy().to_string();

        let file_times: FileTimeMap = Arc::new(Mutex::new(HashMap::new()));
        let ctx = file_time_test_context(file_times.clone());

        ctx.do_file_time_read(path_str.clone())
            .await
            .expect("read callback");
        let (_, original_len) = recorded_file_time_stamp(&file_times, &path_str).await;
        assert_eq!(original_len, 2);

        // 外部からサイズを変更する。記録側 mtime を現在値へ揃えることで
        // 「mtime 一致・size 不一致」の状態を作り、mtime を保つ外部変更を再現する。
        std::fs::write(&path, b"ABCDE").expect("write");
        let actual = file_time_stamp(&path);
        assert_eq!(actual.1, 5);
        assert_ne!(actual.1, original_len);
        file_times.lock().await.insert(
            (
                "sess-file-time".to_string(),
                normalized_file_time_key(&path_str),
            ),
            (actual.0, original_len),
        );

        let err = ctx
            .do_file_time_assert(path_str)
            .await
            .expect_err("size change must be detected even if mtime matches");
        assert!(
            matches!(&err, opencode_tool::ToolError::ExecutionError(msg) if msg.as_str() == "File changed since read"),
            "unexpected error: {err:?}"
        );
    }

    #[tokio::test]
    async fn file_time_key_normalization_matches_dot_and_plain_paths() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("normalized.txt");
        std::fs::write(&path, b"content").expect("write");
        let plain = path.to_string_lossy().to_string();
        let dotted = format!("{}/./normalized.txt", dir.path().display());
        let canonical = std::fs::canonicalize(&path)
            .expect("canonicalize")
            .to_string_lossy()
            .into_owned();

        // `./` を含む表記で read し、通常表記で assert しても同じキーになる。
        let file_times: FileTimeMap = Arc::new(Mutex::new(HashMap::new()));
        let ctx = file_time_test_context(file_times.clone());
        ctx.do_file_time_read(dotted.clone())
            .await
            .expect("read callback");
        assert!(file_times
            .lock()
            .await
            .contains_key(&("sess-file-time".to_string(), canonical)));
        ctx.do_file_time_assert(plain.clone())
            .await
            .expect("normalized key must match");

        // 逆順（通常表記で read → `./` 表記で assert）も確認する。
        let file_times_rev: FileTimeMap = Arc::new(Mutex::new(HashMap::new()));
        let ctx_rev = file_time_test_context(file_times_rev);
        ctx_rev
            .do_file_time_read(plain)
            .await
            .expect("read callback");
        ctx_rev
            .do_file_time_assert(dotted)
            .await
            .expect("normalized key must match");
    }

    #[tokio::test]
    async fn read_file_bounded_rejects_files_above_limit() {
        let dir = std::env::temp_dir().join(format!(
            "opencode-session-bounded-read-{}",
            uuid::Uuid::new_v4()
        ));
        std::fs::create_dir_all(&dir).expect("create temp dir");
        let ok_path = dir.join("ok.txt");
        let over_path = dir.join("over.txt");
        std::fs::write(&ok_path, b"abcd").expect("write ok");
        std::fs::write(&over_path, b"abcde").expect("write over");

        let ok = SessionPrompt::read_file_bounded(&ok_path, 4)
            .await
            .expect("exact limit should succeed");
        assert_eq!(ok, b"abcd");

        let err = SessionPrompt::read_file_bounded(&over_path, 4)
            .await
            .expect_err("oversized attachment should be rejected");
        assert_eq!(err.kind(), std::io::ErrorKind::InvalidData);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn record_step_snapshots_writes_metadata() {
        let mut session = Session::new("project", ".");
        session.add_user_message("hello");
        session.add_assistant_message();
        let index = session.messages.len() - 1;

        SessionPrompt::record_step_snapshots(&mut session, index, "start", "finish");

        assert_eq!(
            session.messages[index].metadata.get("step_start_snapshot"),
            Some(&serde_json::json!("start"))
        );
        assert_eq!(
            session.messages[index].metadata.get("step_finish_snapshot"),
            Some(&serde_json::json!("finish"))
        );

        // An out-of-range index is a no-op, not a panic.
        SessionPrompt::record_step_snapshots(&mut session, index + 1, "a", "b");
    }

    #[test]
    fn snapshots_default_off_and_toggle_controls_step_snapshot_capture() {
        let prompt = SessionPrompt::new(Arc::new(RwLock::new(SessionStateManager::new())));
        assert!(!prompt.snapshots_enabled);

        let prompt = prompt.with_snapshots_enabled(true);
        assert!(prompt.snapshots_enabled);

        let prompt = prompt.with_snapshots_enabled(false);
        assert!(!prompt.snapshots_enabled);
    }

    #[tokio::test]
    async fn step_snapshots_capture_file_changes() {
        use crate::snapshot::Snapshot;

        let dir = tempfile::tempdir().expect("tempdir should create");
        std::fs::write(dir.path().join("note.txt"), "original").expect("write original");
        let start = Snapshot::track(dir.path()).expect("track start");
        std::fs::write(dir.path().join("note.txt"), "changed").expect("write changed");
        let finish = Snapshot::track(dir.path()).expect("track finish");
        assert_ne!(start, finish);

        let mut session = Session::new("project", dir.path().to_string_lossy().to_string());
        session.add_user_message("hello");
        session.add_assistant_message();
        let index = session.messages.len() - 1;
        SessionPrompt::record_step_snapshots(&mut session, index, &start, &finish);
        assert_eq!(
            session.messages[index].metadata.get("step_start_snapshot"),
            Some(&serde_json::json!(&start))
        );
    }
}

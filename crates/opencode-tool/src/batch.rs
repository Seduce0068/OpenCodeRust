use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use std::future::Future;
use std::pin::Pin;

use crate::{Metadata, Tool, ToolContext, ToolError, ToolResult};

const MAX_BATCH_SIZE: usize = 25;
const DISALLOWED_TOOLS: &[&str] = &["batch"];

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BatchParams {
    /// The published schema uses `toolCalls`; keep `tool_calls` as an alias for
    /// callers that use the Rust field name directly.
    #[serde(rename = "toolCalls", alias = "tool_calls")]
    pub tool_calls: Vec<ToolCall>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolCall {
    pub tool: String,
    pub parameters: serde_json::Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BatchResult {
    pub tool: String,
    pub success: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub output: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub metadata: Option<serde_json::Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub attachment: Option<serde_json::Value>,
}

pub struct BatchTool;

type BatchFuture = Pin<Box<dyn Future<Output = BatchResult> + Send>>;

/// 状態更新（`do_update_part`）失敗の扱い方針。
///
/// 採用方針: `BatchResult` に `state_update_error` 等のフィールドを追加せず、
/// `tracing::warn!` にだけ記録する。`BatchResult` はツール出力 JSON へそのまま
/// シリアライズされるため、フィールド追加は本番ツール契約 / wire を変えてしまう。
/// 成功時の形状を完全に不変に保つため、失敗はログ側で観測可能にするのみとする。
/// また `plan.rs` の `?` 伝播とは異なり、バッチ全体は失敗させない（従来の
/// 「状態更新失敗はツール結果に影響しない」挙動を維持する）。
///
/// warn には固定文言と `ToolError` のバリアント種別だけを載せる。
/// `ToolError` の Display / Debug はメッセージ（パス・値・認証情報を含みうる）を
/// 内包するため、決してそのままログへ流さない。
fn update_part_error_kind(error: &ToolError) -> &'static str {
    match error {
        ToolError::ValidationError(_) => "validation_error",
        ToolError::ExecutionError(_) => "execution_error",
        ToolError::ExecutionWithSource { .. } => "execution_with_source",
        ToolError::PermissionDenied(_) => "permission_denied",
        ToolError::QuestionRejected(_) => "question_rejected",
        ToolError::FileNotFound(_) => "file_not_found",
        ToolError::Timeout(_) => "timeout",
        ToolError::BinaryFile(_) => "binary_file",
        ToolError::InvalidArguments(_) => "invalid_arguments",
        ToolError::Cancelled => "cancelled",
    }
}

/// `status` は "running" / "completed" / "error" の固定リテラルであり、
/// 外部入力ではない。ログにはそれとバリアント種別のみが現れる。
fn warn_state_update_failed(status: &'static str, error: &ToolError) {
    tracing::warn!(
        event = "batch_state_update_failed",
        status = status,
        error_kind = update_part_error_kind(error),
        "batch tool state update callback failed"
    );
}

#[async_trait]
impl Tool for BatchTool {
    fn id(&self) -> &str {
        "batch"
    }

    fn description(&self) -> &str {
        "Execute multiple tool calls in parallel. Maximum 25 tools per batch. Use this for optimal performance when you need to run multiple independent operations."
    }

    fn parameters(&self) -> serde_json::Value {
        serde_json::json!({
            "type": "object",
            "properties": {
                "toolCalls": {
                    "type": "array",
                    "minItems": 1,
                    "maxItems": 25,
                    "items": {
                        "type": "object",
                        "properties": {
                            "tool": {
                                "type": "string",
                                "description": "The name of the tool to execute"
                            },
                            "parameters": {
                                "type": "object",
                                "description": "Parameters for the tool"
                            }
                        },
                        "required": ["tool", "parameters"]
                    },
                    "description": "Array of tool calls to execute in parallel"
                }
            },
            "required": ["toolCalls"]
        })
    }

    async fn execute(
        &self,
        args: serde_json::Value,
        ctx: ToolContext,
    ) -> Result<ToolResult, ToolError> {
        let params: BatchParams = serde_json::from_value(args)
            .map_err(|e| ToolError::InvalidArguments(format!("Invalid parameters: {}", e)))?;

        let total_calls = params.tool_calls.len();
        let tool_calls: Vec<_> = params.tool_calls.into_iter().take(MAX_BATCH_SIZE).collect();
        let discarded_count = total_calls.saturating_sub(MAX_BATCH_SIZE);

        if tool_calls.is_empty() {
            return Err(ToolError::ValidationError(
                "Provide at least one tool call".to_string(),
            ));
        }

        let registry = match &ctx.registry {
            Some(r) => r.clone(),
            None => {
                return Err(ToolError::ExecutionError(
                    "Tool registry not available. Batch execution requires registry access."
                        .to_string(),
                ));
            }
        };

        let mut futures: Vec<BatchFuture> = Vec::new();

        for call in tool_calls {
            if DISALLOWED_TOOLS.contains(&call.tool.as_str()) {
                let tool_name = call.tool.clone();
                let err_msg = format!(
                    "Tool '{}' is not allowed in batch. Disallowed: {}",
                    tool_name,
                    DISALLOWED_TOOLS.join(", ")
                );
                futures.push(Box::pin(async move {
                    BatchResult {
                        tool: tool_name,
                        success: false,
                        output: None,
                        title: None,
                        error: Some(err_msg),
                        metadata: None,
                        attachment: None,
                    }
                }) as BatchFuture);
                continue;
            }

            let registry = registry.clone();
            let tool_name = call.tool.clone();
            let tool_params = call.parameters.clone();
            let ctx_clone = ctx.clone();
            let session_id = ctx.session_id.clone();
            let message_id = ctx.message_id.clone();
            let call_id = uuid::Uuid::new_v4().to_string();
            let call_start_time = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_millis() as u64;

            futures.push(Box::pin(async move {
                if let Err(update_err) = ctx_clone
                    .do_update_part(serde_json::json!({
                        "id": call_id,
                        "messageID": message_id,
                        "sessionID": session_id,
                        "type": "tool",
                        "tool": tool_name,
                        "callID": call_id,
                        "state": {
                            "status": "running",
                            "input": tool_params,
                            "time": {
                                "start": call_start_time
                            }
                        }
                    }))
                    .await
                {
                    warn_state_update_failed("running", &update_err);
                }

                let result = match registry.get(&tool_name).await {
                    Some(tool) => {
                        match tool.execute(tool_params.clone(), ctx_clone.clone()).await {
                            Ok(res) => {
                                let call_end_time = std::time::SystemTime::now()
                                    .duration_since(std::time::UNIX_EPOCH)
                                    .unwrap_or_default()
                                    .as_millis()
                                    as u64;

                                if let Err(update_err) = ctx_clone
                                    .do_update_part(serde_json::json!({
                                        "id": call_id,
                                        "messageID": message_id,
                                        "sessionID": session_id,
                                        "type": "tool",
                                        "tool": tool_name,
                                        "callID": call_id,
                                        "state": {
                                            "status": "completed",
                                            "input": tool_params,
                                            "output": res.output,
                                            "title": res.title,
                                            "metadata": res.metadata,
                                            "time": {
                                                "start": call_start_time,
                                                "end": call_end_time
                                            }
                                        }
                                    }))
                                    .await
                                {
                                    warn_state_update_failed("completed", &update_err);
                                }

                                let attachment = res.metadata.get("attachment").cloned();
                                let metadata_value = if !res.metadata.is_empty() {
                                    Some(serde_json::to_value(&res.metadata).ok()).flatten()
                                } else {
                                    None
                                };

                                BatchResult {
                                    tool: tool_name,
                                    success: true,
                                    output: Some(res.output),
                                    title: Some(res.title),
                                    error: None,
                                    metadata: metadata_value,
                                    attachment,
                                }
                            }
                            Err(e) => {
                                let call_end_time = std::time::SystemTime::now()
                                    .duration_since(std::time::UNIX_EPOCH)
                                    .unwrap_or_default()
                                    .as_millis()
                                    as u64;

                                if let Err(update_err) = ctx_clone
                                    .do_update_part(serde_json::json!({
                                        "id": call_id,
                                        "messageID": message_id,
                                        "sessionID": session_id,
                                        "type": "tool",
                                        "tool": tool_name,
                                        "callID": call_id,
                                        "state": {
                                            "status": "error",
                                            "input": tool_params,
                                            "error": e.to_string(),
                                            "time": {
                                                "start": call_start_time,
                                                "end": call_end_time
                                            }
                                        }
                                    }))
                                    .await
                                {
                                    warn_state_update_failed("error", &update_err);
                                }

                                BatchResult {
                                    tool: tool_name,
                                    success: false,
                                    output: None,
                                    title: None,
                                    error: Some(e.to_string()),
                                    metadata: None,
                                    attachment: None,
                                }
                            }
                        }
                    }
                    None => {
                        let available = registry.suggest_tools(&tool_name).await;
                        let err_msg = format!(
                            "Tool '{}' not in registry. External tools (MCP, environment) cannot be batched - call them directly. Available tools: {}",
                            tool_name,
                            available.join(", ")
                        );
                        BatchResult {
                            tool: tool_name.clone(),
                            success: false,
                            output: None,
                            title: None,
                            error: Some(err_msg),
                            metadata: None,
                            attachment: None,
                        }
                    }
                };

                result
            }) as BatchFuture);
        }

        let results: Vec<BatchResult> = futures::future::join_all(futures).await;

        let mut final_results = results;

        if discarded_count > 0 {
            final_results.push(BatchResult {
                tool: "batch".to_string(),
                success: false,
                output: None,
                title: None,
                error: Some(format!(
                    "{} additional calls discarded (max {} per batch)",
                    discarded_count, MAX_BATCH_SIZE
                )),
                metadata: None,
                attachment: None,
            });
        }

        let successful = final_results.iter().filter(|r| r.success).count();
        let failed = final_results.len() - successful;

        let output = if failed > 0 {
            format!(
                "Batch execution: {}/{} tools succeeded. {} failed.\n\nResults:\n{}",
                successful,
                final_results.len(),
                failed,
                serde_json::to_string_pretty(&final_results).unwrap_or_default()
            )
        } else {
            format!(
                "All {} tools executed successfully.\n\nKeep using the batch tool for optimal performance!\n\nResults:\n{}",
                successful,
                serde_json::to_string_pretty(&final_results).unwrap_or_default()
            )
        };

        let tools_list: Vec<&str> = final_results.iter().map(|r| r.tool.as_str()).collect();

        let mut metadata = Metadata::new();
        metadata.insert("total".to_string(), serde_json::json!(final_results.len()));
        metadata.insert("successful".to_string(), serde_json::json!(successful));
        metadata.insert("failed".to_string(), serde_json::json!(failed));
        metadata.insert("tools".to_string(), serde_json::json!(tools_list));
        metadata.insert(
            "details".to_string(),
            serde_json::json!(final_results
                .iter()
                .map(|r| serde_json::json!({
                    "tool": r.tool,
                    "success": r.success
                }))
                .collect::<Vec<_>>()),
        );

        Ok(ToolResult {
            output,
            title: format!("Batch execution ({}/{})", successful, final_results.len()),
            metadata,
            truncated: false,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ToolRegistry;
    use std::fmt::Write as _;

    fn context() -> ToolContext {
        ToolContext::new(
            "session".to_owned(),
            "message".to_owned(),
            "/tmp".to_owned(),
        )
    }

    #[test]
    fn identity_and_schema() {
        let tool = BatchTool;
        assert_eq!(tool.id(), "batch");
        assert_eq!(tool.parameters()["required"][0], "toolCalls");
        assert_eq!(tool.parameters()["properties"]["toolCalls"]["maxItems"], 25);
    }

    #[tokio::test]
    async fn execute_rejects_empty_calls() {
        let error = BatchTool
            .execute(serde_json::json!({ "tool_calls": [] }), context())
            .await
            .unwrap_err();
        assert!(matches!(error, ToolError::ValidationError(_)));
    }

    #[tokio::test]
    async fn execute_accepts_schema_camel_case_calls() {
        // The published schema requires "toolCalls"; calling with the schema's
        // key must be accepted (it previously failed as InvalidArguments).
        let error = BatchTool
            .execute(serde_json::json!({ "toolCalls": [] }), context())
            .await
            .unwrap_err();
        assert!(
            matches!(error, ToolError::ValidationError(_)),
            "schema-shaped call should reach validation, got {:?}",
            error
        );
    }

    #[tokio::test]
    async fn execute_requires_registry() {
        let args = serde_json::json!({
            "tool_calls": [{ "tool": "ls", "parameters": {} }]
        });
        let error = BatchTool.execute(args, context()).await.unwrap_err();
        assert!(matches!(error, ToolError::ExecutionError(_)));
    }

    #[tokio::test]
    async fn execute_rejects_missing_calls() {
        let error = BatchTool
            .execute(serde_json::json!({}), context())
            .await
            .unwrap_err();
        assert!(matches!(error, ToolError::InvalidArguments(_)));
    }

    #[test]
    fn batch_result_skips_none_fields() {
        let result = BatchResult {
            tool: "x".to_owned(),
            success: true,
            output: None,
            title: None,
            error: None,
            metadata: None,
            attachment: None,
        };
        let value = serde_json::to_value(&result).unwrap();
        assert_eq!(value["tool"], "x");
        assert_eq!(value["success"], true);
        assert!(value.get("error").is_none());
        assert!(value.get("output").is_none());
    }

    #[test]
    fn error_kind_is_payload_free_for_all_variants() {
        let errors = [
            ToolError::ValidationError("secret".to_owned()),
            ToolError::ExecutionError("secret".to_owned()),
            ToolError::execution_with_source("secret", std::fmt::Error),
            ToolError::PermissionDenied("secret".to_owned()),
            ToolError::QuestionRejected("secret".to_owned()),
            ToolError::FileNotFound("secret".to_owned()),
            ToolError::Timeout("secret".to_owned()),
            ToolError::BinaryFile("secret".to_owned()),
            ToolError::InvalidArguments("secret".to_owned()),
            ToolError::Cancelled,
        ];
        for error in errors {
            let kind = update_part_error_kind(&error);
            assert!(!kind.contains("secret"), "{kind}");
            assert!(
                kind.chars().all(|c| c.is_ascii_lowercase() || c == '_'),
                "{kind}"
            );
        }
    }

    // 警告だけを捕捉する最小サブスクライバ（tracing-subscriber を依存に追加しない）。
    #[derive(Clone, Default)]
    struct WarnBuffer(std::sync::Arc<std::sync::Mutex<Vec<String>>>);

    impl WarnBuffer {
        fn text(&self) -> String {
            self.0
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .join("\n")
        }

        fn len(&self) -> usize {
            self.0
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .len()
        }
    }

    struct WarnVisitor(String);

    impl tracing::field::Visit for WarnVisitor {
        fn record_debug(&mut self, field: &tracing::field::Field, value: &dyn std::fmt::Debug) {
            let _ = writeln!(self.0, "{}={:?}", field.name(), value);
        }

        fn record_str(&mut self, field: &tracing::field::Field, value: &str) {
            let _ = writeln!(self.0, "{}={}", field.name(), value);
        }
    }

    struct WarnSubscriber(WarnBuffer);

    impl tracing::Subscriber for WarnSubscriber {
        fn enabled(&self, metadata: &tracing::Metadata<'_>) -> bool {
            *metadata.level() <= tracing::Level::WARN
        }

        fn new_span(&self, _: &tracing::span::Attributes<'_>) -> tracing::span::Id {
            tracing::span::Id::from_u64(1)
        }

        fn record(&self, _: &tracing::span::Id, _: &tracing::span::Record<'_>) {}

        fn record_follows_from(&self, _: &tracing::span::Id, _: &tracing::span::Id) {}

        fn event(&self, event: &tracing::Event<'_>) {
            let mut visitor = WarnVisitor(String::new());
            event.record(&mut visitor);
            self.0
                 .0
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .push(visitor.0);
        }

        fn enter(&self, _: &tracing::span::Id) {}

        fn exit(&self, _: &tracing::span::Id) {}
    }

    struct OkTool;

    #[async_trait::async_trait]
    impl Tool for OkTool {
        fn id(&self) -> &str {
            "batch-ok"
        }

        fn description(&self) -> &str {
            "dummy tool that succeeds"
        }

        fn parameters(&self) -> serde_json::Value {
            serde_json::json!({ "type": "object" })
        }

        async fn execute(
            &self,
            _args: serde_json::Value,
            _ctx: ToolContext,
        ) -> Result<ToolResult, ToolError> {
            Ok(ToolResult::simple("ok", "done"))
        }
    }

    struct ErrTool;

    #[async_trait::async_trait]
    impl Tool for ErrTool {
        fn id(&self) -> &str {
            "batch-err"
        }

        fn description(&self) -> &str {
            "dummy tool that fails"
        }

        fn parameters(&self) -> serde_json::Value {
            serde_json::json!({ "type": "object" })
        }

        async fn execute(
            &self,
            _args: serde_json::Value,
            _ctx: ToolContext,
        ) -> Result<ToolResult, ToolError> {
            Err(ToolError::ExecutionError("dummy tool failure".to_owned()))
        }
    }

    async fn batch_registry() -> ToolRegistry {
        let registry = ToolRegistry::new();
        registry.register(OkTool).await;
        registry.register(ErrTool).await;
        registry
    }

    /// コールバック失敗時: running / completed / error の全状態更新で固定 warn が出て、
    /// コールバックエラーの本文（パス・トークン状文字列）が一切漏れないこと。
    /// 同時にツール結果が成功時と同じ形状で返る（wire 不変）ことも確認する。
    #[tokio::test(flavor = "current_thread")]
    async fn state_update_failure_emits_fixed_warn_without_payload() {
        const CALLBACK_ERR: &str = "tok_live_SENTINEL_CALLBACK /home/sentinel/secret/path";

        let args = serde_json::json!({
            "tool_calls": [
                { "tool": "batch-ok", "parameters": {} },
                { "tool": "batch-err", "parameters": {} }
            ]
        });

        let registry = batch_registry().await;
        let ctx = context()
            .with_registry(std::sync::Arc::new(registry))
            .with_update_part(|_part| async {
                Err(ToolError::ExecutionError(CALLBACK_ERR.to_owned()))
            });

        let logs = WarnBuffer::default();
        let guard = tracing::subscriber::set_default(WarnSubscriber(logs.clone()));
        let result = BatchTool.execute(args, ctx).await;
        drop(guard);

        let result = result.expect("batch execution itself must still succeed");
        assert_eq!(result.metadata["total"], 2);
        assert_eq!(result.metadata["successful"], 1);
        assert_eq!(result.metadata["failed"], 1);
        assert!(result.output.contains("1/2 tools succeeded"));
        // wire 不変: 新フィールドもコールバックエラー本文も出力に現れない。
        assert!(!result.output.contains("state_update_error"));
        assert!(!result.output.contains(CALLBACK_ERR));

        let text = logs.text();
        // running x2 + completed x1 + error x1 = 4 件。
        assert_eq!(logs.len(), 4, "warn は状態更新ごとに 1 件: {text}");
        assert_eq!(
            text.matches("event=batch_state_update_failed").count(),
            4,
            "{text}"
        );
        assert_eq!(text.matches("status=running").count(), 2, "{text}");
        assert_eq!(text.matches("status=completed").count(), 1, "{text}");
        assert_eq!(text.matches("status=error").count(), 1, "{text}");
        assert_eq!(
            text.matches("error_kind=execution_error").count(),
            4,
            "{text}"
        );
        // 値・パス・秘密情報は出ない（固定文言＋エラー種別のみ）。
        assert!(!text.contains(CALLBACK_ERR), "{text}");
        assert!(!text.contains("SENTINEL"), "{text}");
        assert!(!text.contains("/home/sentinel"), "{text}");
        assert!(!text.contains("dummy tool failure"), "{text}");
    }

    /// 成功時: warn は 1 件も出ず、BatchResult / ToolResult の形状と挙動が不変。
    #[tokio::test(flavor = "current_thread")]
    async fn successful_state_update_emits_no_warn_and_keeps_result_shape() {
        let args = serde_json::json!({
            "tool_calls": [{ "tool": "batch-ok", "parameters": {} }]
        });

        let registry = batch_registry().await;
        let ctx = context()
            .with_registry(std::sync::Arc::new(registry))
            .with_update_part(|_part| async { Ok(()) });

        let logs = WarnBuffer::default();
        let guard = tracing::subscriber::set_default(WarnSubscriber(logs.clone()));
        let result = BatchTool.execute(args, ctx).await;
        drop(guard);

        let result = result.expect("batch execution must succeed");
        assert_eq!(logs.len(), 0, "正常系では warn が出ない: {}", logs.text());
        assert_eq!(result.metadata["total"], 1);
        assert_eq!(result.metadata["successful"], 1);
        assert_eq!(result.metadata["failed"], 0);
        assert_eq!(result.title, "Batch execution (1/1)");
        assert!(result.output.contains("All 1 tools executed successfully."));
        assert!(!result.output.contains("state_update_error"));
    }
}

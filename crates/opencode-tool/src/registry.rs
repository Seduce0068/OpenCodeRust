use std::collections::HashMap;
use std::sync::Arc;
use tokio::sync::RwLock;

use crate::{Tool, ToolContext, ToolError, ToolResult};
use opencode_plugin::{HookContext, HookEvent};

/// Tools that should not appear in suggestion lists when a tool is not found.
const FILTERED_FROM_SUGGESTIONS: &[&str] = &["invalid", "patch", "batch"];

/// ツールエラーを `HookContext` へ載せる前に認証情報を伏せる。
///
/// `opencode-provider::redact_credential_query_params` は `pub(crate)` のため
/// このクレートから参照できない。公開されている
/// `opencode_plugin::redact_sensitive_text` を再利用する薄いローカルヘルパとし、
/// 生の `e.to_string()` をプラグインへ渡さないことを一箇所で保証する。
fn redact_tool_error(error: &ToolError) -> String {
    opencode_plugin::redact_sensitive_text(&error.to_string())
}

/// JSON 値に含まれる文字列を再帰的に伏せ字にする。
///
/// `args` / `output` / `title` / `metadata` は入れ子のオブジェクトや配列に
/// 認証情報を埋め込めるため、トップレベルの文字列だけでは不十分である。
/// 全階層の文字列値へ [`opencode_plugin::redact_sensitive_text`] を適用し、
/// キー名と構造はそのまま保持する（エラー時の [`redact_tool_error`] は既存のまま）。
fn redact_json_strings(value: &serde_json::Value) -> serde_json::Value {
    match value {
        serde_json::Value::String(text) => {
            serde_json::Value::String(opencode_plugin::redact_sensitive_text(text))
        }
        serde_json::Value::Array(items) => {
            serde_json::Value::Array(items.iter().map(redact_json_strings).collect())
        }
        serde_json::Value::Object(entries) => serde_json::Value::Object(
            entries
                .iter()
                .map(|(key, value)| (key.clone(), redact_json_strings(value)))
                .collect(),
        ),
        other => other.clone(),
    }
}

pub struct ToolRegistry {
    tools: RwLock<HashMap<String, Arc<dyn Tool>>>,
}

impl ToolRegistry {
    pub fn new() -> Self {
        Self {
            tools: RwLock::new(HashMap::new()),
        }
    }

    pub async fn register<T: Tool + 'static>(&self, tool: T) {
        let mut tools = self.tools.write().await;
        tools.insert(tool.id().to_string(), Arc::new(tool));
    }

    pub async fn get(&self, id: &str) -> Option<Arc<dyn Tool>> {
        let tools = self.tools.read().await;
        tools.get(id).cloned()
    }

    pub async fn list(&self) -> Vec<Arc<dyn Tool>> {
        let tools = self.tools.read().await;
        tools.values().cloned().collect()
    }

    /// Returns all registered tool IDs.
    pub async fn list_ids(&self) -> Vec<String> {
        let tools = self.tools.read().await;
        tools.keys().cloned().collect()
    }

    /// Given a tool name that was not found, returns a list of available tool names
    /// filtered to exclude tools in `FILTERED_FROM_SUGGESTIONS`.
    pub async fn suggest_tools(&self, _requested: &str) -> Vec<String> {
        let tools = self.tools.read().await;
        let mut names: Vec<String> = tools
            .keys()
            .filter(|name| !FILTERED_FROM_SUGGESTIONS.contains(&name.as_str()))
            .cloned()
            .collect();
        names.sort();
        names
    }

    pub async fn list_schemas(&self) -> Vec<ToolSchema> {
        let tools = self.tools.read().await;
        let mut schemas: Vec<ToolSchema> = tools
            .values()
            .map(|t| ToolSchema {
                name: t.id().to_string(),
                description: t.description().to_string(),
                parameters: t.parameters(),
            })
            .collect();

        // Trigger tool.definition hook for each schema so plugins can transform them
        for schema in &mut schemas {
            let hook_outputs = opencode_plugin::trigger_collect(
                HookContext::new(HookEvent::ToolDefinition)
                    .with_data("tool_id", serde_json::json!(&schema.name))
                    .with_data("description", serde_json::json!(&schema.description))
                    .with_data("parameters", schema.parameters.clone()),
            )
            .await;
            for output in hook_outputs {
                if let Some(payload) = output.payload.as_ref() {
                    apply_tool_definition_payload(schema, payload);
                }
            }
        }

        schemas
    }

    pub async fn execute(
        &self,
        tool_id: &str,
        args: serde_json::Value,
        ctx: ToolContext,
    ) -> Result<ToolResult, ToolError> {
        let tool = match self.get(tool_id).await {
            Some(t) => t,
            None => {
                let suggestions = self.suggest_tools(tool_id).await;
                return Err(ToolError::InvalidArguments(format!(
                    "Tool '{}' not found in registry. Available tools: {}",
                    tool_id,
                    suggestions.join(", ")
                )));
            }
        };

        let mut args = args;
        // Plugin hook: tool.execute.before
        let mut before_hook_ctx = HookContext::new(HookEvent::ToolExecuteBefore)
            .with_session(&ctx.session_id)
            .with_data("tool", serde_json::json!(tool_id))
            .with_data("args", redact_json_strings(&args));
        if let Some(call_id) = &ctx.call_id {
            before_hook_ctx = before_hook_ctx.with_data("call_id", serde_json::json!(call_id));
        }
        let before_outputs = opencode_plugin::trigger_collect(before_hook_ctx).await;
        for output in before_outputs {
            if let Some(payload) = output.payload.as_ref() {
                apply_tool_before_payload(&mut args, payload);
            }
        }

        tool.validate(&args)?;
        let mut result = tool.execute(args.clone(), ctx.clone()).await;

        // Plugin hook: tool.execute.after
        let mut hook_ctx = HookContext::new(HookEvent::ToolExecuteAfter)
            .with_session(&ctx.session_id)
            .with_data("tool", serde_json::json!(tool_id))
            .with_data("args", redact_json_strings(&args));
        if let Some(call_id) = &ctx.call_id {
            hook_ctx = hook_ctx.with_data("call_id", serde_json::json!(call_id));
        }

        hook_ctx = match &result {
            Ok(r) => hook_ctx
                .with_data("title", redact_json_strings(&serde_json::json!(&r.title)))
                .with_data("output", redact_json_strings(&serde_json::json!(&r.output)))
                .with_data(
                    "metadata",
                    redact_json_strings(&serde_json::json!(&r.metadata)),
                )
                .with_data("error", serde_json::json!(false)),
            Err(e) => hook_ctx
                .with_data("output", serde_json::json!(redact_tool_error(e)))
                .with_data("error", serde_json::json!(true)),
        };

        let after_outputs = opencode_plugin::trigger_collect(hook_ctx).await;
        if let Ok(tool_result) = &mut result {
            for output in after_outputs {
                if let Some(payload) = output.payload.as_ref() {
                    apply_tool_after_payload(tool_result, payload);
                }
            }
        }

        result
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

fn apply_tool_definition_payload(schema: &mut ToolSchema, payload: &serde_json::Value) {
    let Some(object) = hook_payload_object(payload) else {
        return;
    };
    if let Some(description) = object.get("description").and_then(|value| value.as_str()) {
        schema.description = description.to_string();
    }
    if let Some(parameters) = object.get("parameters") {
        schema.parameters = parameters.clone();
    }
}

fn apply_tool_before_payload(args: &mut serde_json::Value, payload: &serde_json::Value) {
    let Some(object) = hook_payload_object(payload) else {
        return;
    };
    if let Some(next_args) = object.get("args") {
        *args = next_args.clone();
    }
}

fn apply_tool_after_payload(result: &mut ToolResult, payload: &serde_json::Value) {
    let Some(object) = hook_payload_object(payload) else {
        return;
    };
    if let Some(title) = object.get("title").and_then(|value| value.as_str()) {
        result.title = title.to_string();
    }
    if let Some(output) = object.get("output") {
        if let Some(output_str) = output.as_str() {
            result.output = output_str.to_string();
        } else if !output.is_null() {
            result.output = output.to_string();
        }
    }
    if let Some(metadata) = object.get("metadata").and_then(|value| value.as_object()) {
        result.metadata = metadata
            .iter()
            .map(|(key, value)| (key.clone(), value.clone()))
            .collect();
    }
}

impl Default for ToolRegistry {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct ToolSchema {
    pub name: String,
    pub description: String,
    pub parameters: serde_json::Value,
}

pub async fn create_default_registry() -> ToolRegistry {
    let registry = ToolRegistry::new();

    registry.register(crate::read::ReadTool::new()).await;
    registry.register(crate::write::WriteTool::new()).await;
    registry.register(crate::edit::EditTool::new()).await;
    registry.register(crate::bash::BashTool::new()).await;
    registry.register(crate::glob_tool::GlobTool::new()).await;
    registry.register(crate::grep_tool::GrepTool::new()).await;
    registry.register(crate::ls::LsTool::new()).await;
    registry.register(crate::task::TaskTool::new()).await;
    registry
        .register(crate::question::QuestionTool::new())
        .await;
    registry
        .register(crate::webfetch::WebFetchTool::new())
        .await;
    registry
        .register(crate::websearch::WebSearchTool::new())
        .await;
    registry.register(crate::todo::TodoReadTool).await;
    registry.register(crate::todo::TodoWriteTool).await;
    registry.register(crate::multiedit::MultiEditTool).await;
    registry.register(crate::apply_patch::ApplyPatchTool).await;
    registry.register(crate::skill::SkillTool).await;
    registry.register(crate::lsp_tool::LspTool).await;
    registry.register(crate::batch::BatchTool).await;
    registry.register(crate::codesearch::CodeSearchTool).await;
    registry.register(crate::plan::PlanEnterTool).await;
    registry.register(crate::plan::PlanExitTool).await;
    registry.register(crate::invalid::InvalidTool).await;

    registry
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    fn schema() -> ToolSchema {
        ToolSchema {
            name: "test".to_owned(),
            description: "original".to_owned(),
            parameters: serde_json::json!({ "type": "object" }),
        }
    }

    #[test]
    fn hook_payload_object_accepts_three_shapes() {
        assert!(hook_payload_object(&serde_json::json!({ "output": { "title": "x" } })).is_some());
        assert!(hook_payload_object(&serde_json::json!({ "title": "x" })).is_some());
        assert!(hook_payload_object(&serde_json::json!({ "data": { "title": "x" } })).is_some());
        assert!(hook_payload_object(&serde_json::json!("text")).is_none());
    }

    #[test]
    fn apply_definition_payload_updates_description_and_parameters() {
        let mut s = schema();
        apply_tool_definition_payload(
            &mut s,
            &serde_json::json!({
                "description": "updated",
                "parameters": { "type": "object", "required": ["x"] }
            }),
        );
        assert_eq!(s.description, "updated");
        assert_eq!(s.parameters["required"][0], "x");
    }

    #[test]
    fn apply_definition_payload_ignores_non_object() {
        let mut s = schema();
        apply_tool_definition_payload(&mut s, &serde_json::json!("text"));
        assert_eq!(s.description, "original");
    }

    #[test]
    fn apply_before_payload_replaces_args() {
        let mut args = serde_json::json!({ "old": 1 });
        apply_tool_before_payload(&mut args, &serde_json::json!({ "args": { "new": 2 } }));
        assert_eq!(args["new"], 2);
        assert!(args.get("old").is_none());
    }

    #[test]
    fn apply_after_payload_updates_title_output_metadata() {
        let mut result = ToolResult::simple("old", "old output");
        apply_tool_after_payload(
            &mut result,
            &serde_json::json!({
                "title": "new",
                "output": 42,
                "metadata": { "count": 1 }
            }),
        );
        assert_eq!(result.title, "new");
        assert_eq!(result.output, "42");
        assert_eq!(result.metadata["count"], 1);
    }

    #[tokio::test]
    async fn default_registry_contains_expected_tools() {
        let registry = create_default_registry().await;
        let names: Vec<String> = registry
            .list_schemas()
            .await
            .iter()
            .map(|s| s.name.clone())
            .collect();
        assert!(names.contains(&"read".to_owned()));
        assert!(names.contains(&"write".to_owned()));
        assert!(names.contains(&"batch".to_owned()));
        assert!(names.contains(&"invalid".to_owned()));
    }

    #[tokio::test]
    async fn tool_error_token_is_redacted_before_reaching_hook_data() {
        const TOKEN: &str = "tok_registry_secret_5a4b3c2d";

        struct FailingTool;

        #[async_trait::async_trait]
        impl Tool for FailingTool {
            fn id(&self) -> &str {
                "redaction-test-tool"
            }

            fn description(&self) -> &str {
                "test tool that fails with a credential-bearing error"
            }

            fn parameters(&self) -> serde_json::Value {
                serde_json::json!({ "type": "object" })
            }

            async fn execute(
                &self,
                _args: serde_json::Value,
                _ctx: ToolContext,
            ) -> Result<ToolResult, ToolError> {
                Err(ToolError::ExecutionError(format!(
                    "request to https://svc-user:{TOKEN}@api.example.com failed: api_key={TOKEN}"
                )))
            }
        }

        let registry = ToolRegistry::new();
        registry.register(FailingTool).await;

        let captured: Arc<Mutex<Vec<HashMap<String, serde_json::Value>>>> =
            Arc::new(Mutex::new(Vec::new()));
        let captured_for_hook = Arc::clone(&captured);
        let system = opencode_plugin::global();
        system
            .register(opencode_plugin::Hook::new(
                "registry-redaction-regression",
                HookEvent::ToolExecuteAfter,
                move |ctx| {
                    let captured = Arc::clone(&captured_for_hook);
                    async move {
                        captured
                            .lock()
                            .expect("capture lock")
                            .push(ctx.data.clone());
                        Ok(())
                    }
                },
            ))
            .await;

        let ctx = ToolContext::new(
            "redaction-session".to_string(),
            "redaction-message".to_string(),
            std::env::temp_dir().to_string_lossy().into_owned(),
        );
        let result = registry
            .execute("redaction-test-tool", serde_json::json!({}), ctx)
            .await;
        assert!(result.is_err(), "the test tool must fail");

        system
            .remove(
                &HookEvent::ToolExecuteAfter,
                "registry-redaction-regression",
            )
            .await;

        let entries = captured.lock().expect("capture lock");
        let relevant: Vec<_> = entries
            .iter()
            .filter(|data| {
                data.get("tool").and_then(|value| value.as_str()) == Some("redaction-test-tool")
            })
            .collect();
        assert!(!relevant.is_empty(), "after-hook data must be captured");
        for data in relevant {
            let serialized = serde_json::to_string(data).expect("hook data must serialize");
            assert!(
                !serialized.contains(TOKEN),
                "token leaked into hook data: {serialized}"
            );
            assert!(
                !serialized.contains("svc-user"),
                "URL userinfo leaked into hook data: {serialized}"
            );
            assert!(
                serialized.contains("<redacted>"),
                "no redaction marker in hook data: {serialized}"
            );
        }
    }

    /// 回帰テスト: 成功時のフックデータ（args / title / output / metadata）に
    /// ネストして埋め込まれたトークン値がそのまま Plugin 側へ渡らないこと。
    #[tokio::test]
    async fn success_hook_data_string_values_are_redacted() {
        const TOKEN: &str = "tok_success_secret_9f8e7d6c";
        const BEARER_TOKEN: &str = "sk-live-abcdefghijklmnop";

        struct SuccessTool;

        #[async_trait::async_trait]
        impl Tool for SuccessTool {
            fn id(&self) -> &str {
                "redaction-success-tool"
            }

            fn description(&self) -> &str {
                "test tool that succeeds with credential-bearing output"
            }

            fn parameters(&self) -> serde_json::Value {
                serde_json::json!({ "type": "object" })
            }

            async fn execute(
                &self,
                _args: serde_json::Value,
                _ctx: ToolContext,
            ) -> Result<ToolResult, ToolError> {
                Ok(ToolResult {
                    title: format!("result api_key={TOKEN}"),
                    output: format!("done Bearer {BEARER_TOKEN}"),
                    metadata: HashMap::from([
                        (
                            "detail".to_string(),
                            serde_json::json!(format!("api_key={TOKEN}")),
                        ),
                        (
                            "nested".to_string(),
                            serde_json::json!({ "log": format!("Bearer {BEARER_TOKEN}") }),
                        ),
                    ]),
                    truncated: false,
                })
            }
        }

        let registry = ToolRegistry::new();
        registry.register(SuccessTool).await;

        let before_captured: Arc<Mutex<Vec<HashMap<String, serde_json::Value>>>> =
            Arc::new(Mutex::new(Vec::new()));
        let after_captured: Arc<Mutex<Vec<HashMap<String, serde_json::Value>>>> =
            Arc::new(Mutex::new(Vec::new()));
        let before_for_hook = Arc::clone(&before_captured);
        let after_for_hook = Arc::clone(&after_captured);
        let system = opencode_plugin::global();
        system
            .register(opencode_plugin::Hook::new(
                "registry-success-redaction-before",
                HookEvent::ToolExecuteBefore,
                move |ctx| {
                    let captured = Arc::clone(&before_for_hook);
                    async move {
                        captured
                            .lock()
                            .expect("capture lock")
                            .push(ctx.data.clone());
                        Ok(())
                    }
                },
            ))
            .await;
        system
            .register(opencode_plugin::Hook::new(
                "registry-success-redaction-after",
                HookEvent::ToolExecuteAfter,
                move |ctx| {
                    let captured = Arc::clone(&after_for_hook);
                    async move {
                        captured
                            .lock()
                            .expect("capture lock")
                            .push(ctx.data.clone());
                        Ok(())
                    }
                },
            ))
            .await;

        let ctx = ToolContext::new(
            "success-redaction-session".to_string(),
            "success-redaction-message".to_string(),
            std::env::temp_dir().to_string_lossy().into_owned(),
        );
        let args = serde_json::json!({
            "prompt": format!("api_key={TOKEN}"),
            "nested": { "header": format!("Bearer {BEARER_TOKEN}") },
        });
        let result = registry
            .execute("redaction-success-tool", args, ctx)
            .await
            .expect("the test tool must succeed");
        // 伏せ字はフックデータのみに適用し、ツール結果本体は変更しない。
        assert!(result.output.contains(BEARER_TOKEN));

        system
            .remove(
                &HookEvent::ToolExecuteBefore,
                "registry-success-redaction-before",
            )
            .await;
        system
            .remove(
                &HookEvent::ToolExecuteAfter,
                "registry-success-redaction-after",
            )
            .await;

        for (label, captured) in [("before", &before_captured), ("after", &after_captured)] {
            let entries = captured.lock().expect("capture lock");
            let relevant: Vec<_> = entries
                .iter()
                .filter(|data| {
                    data.get("tool").and_then(|value| value.as_str())
                        == Some("redaction-success-tool")
                })
                .collect();
            assert!(!relevant.is_empty(), "{label}-hook data must be captured");
            for data in relevant {
                let serialized = serde_json::to_string(data).expect("hook data must serialize");
                assert!(
                    !serialized.contains(TOKEN),
                    "{label}: token leaked into hook data: {serialized}"
                );
                assert!(
                    !serialized.contains(BEARER_TOKEN),
                    "{label}: bearer token leaked into hook data: {serialized}"
                );
                assert!(
                    serialized.contains("<redacted>"),
                    "{label}: no redaction marker in hook data: {serialized}"
                );
            }
        }
    }

    #[tokio::test]
    async fn execute_unknown_tool_returns_invalid_arguments_with_context() {
        let registry = create_default_registry().await;
        let ctx = ToolContext::new(
            "session-1".to_string(),
            "message-1".to_string(),
            std::env::temp_dir().to_string_lossy().into_owned(),
        );
        let err = registry
            .execute("no_such_tool", serde_json::json!({}), ctx)
            .await
            .expect_err("unknown tool must fail");

        match err {
            ToolError::InvalidArguments(msg) => {
                assert!(msg.contains("no_such_tool"), "missing tool name: {msg}");
                assert!(
                    msg.contains("not found in registry"),
                    "missing context: {msg}"
                );
                assert!(
                    msg.contains("Available tools:"),
                    "should list available tools: {msg}"
                );
                assert!(msg.contains("read"), "should suggest common tools: {msg}");
            }
            other => panic!("expected InvalidArguments, got {other:?}"),
        }
    }
}

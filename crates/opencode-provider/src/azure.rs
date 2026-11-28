use async_trait::async_trait;
use futures::{stream, StreamExt};
use reqwest::Client;
use serde_json::Value;
use std::collections::{HashMap, VecDeque};

use crate::{
    ChatRequest, ChatResponse, ModelInfo, Provider, ProviderError, StreamEvent, StreamResult,
};

/// 構造化エラーへ渡すレスポンスヘッダから機微情報を除外する。
///
/// 実装は [`crate::provider::sanitize_response_headers`] へ一本化した薄いラッパ。
/// allowlist + 機微ヘッダ除外リスト和集合による 2 段防御はそちらを参照。
fn response_error_headers(response: &reqwest::Response) -> HashMap<String, String> {
    crate::provider::sanitize_response_headers(response.headers())
}

#[derive(Debug, Clone)]
pub struct AzureConfig {
    pub api_key: String,
    pub endpoint: String,
    pub deployment_name: Option<String>,
    pub api_version: Option<String>,
}

#[derive(Debug)]
pub struct AzureProvider {
    client: Client,
    config: AzureConfig,
    models: Vec<ModelInfo>,
}

impl AzureProvider {
    pub fn new(api_key: impl Into<String>, endpoint: impl Into<String>) -> Self {
        Self::with_config(AzureConfig {
            api_key: api_key.into(),
            endpoint: endpoint.into(),
            deployment_name: None,
            api_version: None,
        })
    }

    pub fn with_config(config: AzureConfig) -> Self {
        let models = vec![
            ModelInfo {
                id: "gpt-4o".to_string(),
                name: "GPT-4o (Azure)".to_string(),
                provider: "azure".to_string(),
                context_window: 128000,
                max_output_tokens: 16384,
                supports_vision: true,
                supports_tools: true,
                cost_per_million_input: 2.5,
                cost_per_million_output: 10.0,
            },
            ModelInfo {
                id: "gpt-4o-mini".to_string(),
                name: "GPT-4o Mini (Azure)".to_string(),
                provider: "azure".to_string(),
                context_window: 128000,
                max_output_tokens: 16384,
                supports_vision: true,
                supports_tools: true,
                cost_per_million_input: 0.15,
                cost_per_million_output: 0.6,
            },
            ModelInfo {
                id: "gpt-4-turbo".to_string(),
                name: "GPT-4 Turbo (Azure)".to_string(),
                provider: "azure".to_string(),
                context_window: 128000,
                max_output_tokens: 4096,
                supports_vision: true,
                supports_tools: true,
                cost_per_million_input: 10.0,
                cost_per_million_output: 30.0,
            },
            ModelInfo {
                id: "gpt-35-turbo".to_string(),
                name: "GPT-3.5 Turbo (Azure)".to_string(),
                provider: "azure".to_string(),
                context_window: 16384,
                max_output_tokens: 4096,
                supports_vision: false,
                supports_tools: true,
                cost_per_million_input: 0.5,
                cost_per_million_output: 1.5,
            },
        ];

        Self {
            client: crate::provider::default_http_client().unwrap_or_else(|_| Client::new()),
            config,
            models,
        }
    }

    fn build_url(&self, model: &str, _stream: bool) -> String {
        let deployment = self.config.deployment_name.as_deref().unwrap_or(model);
        let api_version = self
            .config
            .api_version
            .as_deref()
            .unwrap_or("2024-02-15-preview");

        let endpoint = self.config.endpoint.trim_end_matches('/');

        format!(
            "{}/openai/deployments/{}/chat/completions?api-version={}",
            endpoint, deployment, api_version
        )
    }

    fn build_request_body(request: &ChatRequest) -> Result<Value, ProviderError> {
        let mut value = serde_json::to_value(request)
            .map_err(|e| ProviderError::InvalidRequest(e.to_string()))?;
        let effort = openai_reasoning_effort(&request.model, request.variant.as_deref());
        if let Some(effort) = effort {
            if let Value::Object(obj) = &mut value {
                obj.insert(
                    "reasoning_effort".to_string(),
                    Value::String(effort.to_string()),
                );
            }
        }
        Ok(value)
    }
}

#[async_trait]
impl Provider for AzureProvider {
    fn id(&self) -> &str {
        "azure"
    }

    fn name(&self) -> &str {
        "Azure OpenAI"
    }

    fn models(&self) -> Vec<ModelInfo> {
        self.models.clone()
    }

    fn get_model(&self, id: &str) -> Option<&ModelInfo> {
        self.models.iter().find(|m| m.id == id)
    }

    async fn chat(&self, request: ChatRequest) -> Result<ChatResponse, ProviderError> {
        let url = self.build_url(&request.model, false);
        let request_body = Self::build_request_body(&request)?;

        let response = self
            .client
            .post(&url)
            .header("api-key", &self.config.api_key)
            .header("Content-Type", "application/json")
            .json(&request_body)
            .send()
            .await
            .map_err(|e| ProviderError::network_error_with_source(e.to_string(), e))?;

        if !response.status().is_success() {
            let status = response.status();
            let response_headers = response_error_headers(&response);
            let body = response.text().await.unwrap_or_default();
            let body_preview = crate::openai::error_body_preview(&body, 500);
            let message = format!("{}: {}", status, body_preview);
            return Err(ProviderError::api_error_with_headers(
                status.as_u16(),
                message,
                Some(response_headers),
                Some(body_preview),
            ));
        }

        response
            .json()
            .await
            .map_err(|e| ProviderError::api_error_with_source(e.to_string(), e))
    }

    async fn chat_stream(&self, request: ChatRequest) -> Result<StreamResult, ProviderError> {
        let url = self.build_url(&request.model, true);

        let mut stream_request = request;
        stream_request.stream = Some(true);
        let request_body = Self::build_request_body(&stream_request)?;

        let response = self
            .client
            .post(&url)
            .header("api-key", &self.config.api_key)
            .header("Content-Type", "application/json")
            .header("Accept", "text/event-stream")
            .json(&request_body)
            .send()
            .await
            .map_err(|e| ProviderError::network_error_with_source(e.to_string(), e))?;

        if !response.status().is_success() {
            let status = response.status();
            let response_headers = response_error_headers(&response);
            let body = response.text().await.unwrap_or_default();
            let body_preview = crate::openai::error_body_preview(&body, 500);
            let message = format!("{}: {}", status, body_preview);
            return Err(ProviderError::api_error_with_headers(
                status.as_u16(),
                message,
                Some(response_headers),
                Some(body_preview),
            ));
        }

        // bytes_stream のチャンク境界をまたぐ SSE 行を SseLineBuffer で組み立てる。
        // 完全な行が確定してからデコードするため、UTF-8 文字の途中でチャンクが
        // 切れても U+FFFD に置換されずに復元される。
        let stream = stream::try_unfold(
            (
                response.bytes_stream(),
                crate::stream::SseLineBuffer::new(),
                VecDeque::<StreamEvent>::new(),
                false,
            ),
            |(mut chunks, mut buffer, mut pending, mut exhausted)| async move {
                loop {
                    if let Some(event) = pending.pop_front() {
                        return Ok(Some((event, (chunks, buffer, pending, exhausted))));
                    }

                    if exhausted {
                        return Ok(None);
                    }

                    match chunks.next().await {
                        Some(Ok(bytes)) => {
                            push_openai_sse_lines(buffer.push(bytes.as_ref()), &mut pending);
                        }
                        Some(Err(err)) => {
                            return Err(ProviderError::StreamError(err.to_string()));
                        }
                        None => {
                            exhausted = true;
                            // 終端で改行のない末尾行を処理する。
                            push_openai_sse_lines(buffer.flush(), &mut pending);
                        }
                    }
                }
            },
        );

        Ok(Box::pin(stream))
    }
}

/// SseLineBuffer が返した完全な SSE 行のうち `data: ` 行だけを OpenAI 互換パーサへ渡す。
///
/// `data: ` で始まらない行（イベント名や空行）は従来どおり無視する。
fn push_openai_sse_lines(lines: Vec<String>, pending: &mut VecDeque<StreamEvent>) {
    for line in lines {
        if let Some(data) = line.strip_prefix("data: ") {
            if let Some(event) = crate::stream::parse_openai_sse(data) {
                pending.push_back(event);
            }
        }
    }
}

fn openai_reasoning_effort(model_id: &str, variant: Option<&str>) -> Option<&'static str> {
    let variant = variant?.trim().to_ascii_lowercase();
    let model = model_id.to_ascii_lowercase();
    let supports_effort = model.starts_with("o1")
        || model.starts_with("o3")
        || model.starts_with("o4")
        || model.contains("gpt-5")
        || model.contains("codex");
    if !supports_effort {
        return None;
    }

    match variant.as_str() {
        "none" => Some("none"),
        "minimal" => Some("minimal"),
        "low" => Some("low"),
        "medium" => Some("medium"),
        "high" => Some("high"),
        "max" | "xhigh" => Some("high"),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Message;

    // provider_integration.rs と同じく、ループバック接続がプロキシを経由しない
    // よう process-global な NO_PROXY を直列化して書き換える。
    static NO_PROXY_ENV_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

    struct EnsureNoProxyGuard {
        no_proxy: Option<String>,
        lowercase_no_proxy: Option<String>,
        _lock: tokio::sync::MutexGuard<'static, ()>,
    }

    fn restore_env(key: &str, original: Option<&str>) {
        match original {
            Some(value) => std::env::set_var(key, value),
            None => std::env::remove_var(key),
        }
    }

    impl Drop for EnsureNoProxyGuard {
        fn drop(&mut self) {
            restore_env("NO_PROXY", self.no_proxy.as_deref());
            restore_env("no_proxy", self.lowercase_no_proxy.as_deref());
        }
    }

    async fn ensure_no_proxy() -> EnsureNoProxyGuard {
        const LOOPBACK: &str = "127.0.0.1,localhost";
        let lock = NO_PROXY_ENV_LOCK.lock().await;
        let no_proxy = std::env::var("NO_PROXY").ok();
        let lowercase_no_proxy = std::env::var("no_proxy").ok();
        for (key, original) in [
            ("NO_PROXY", no_proxy.as_deref()),
            ("no_proxy", lowercase_no_proxy.as_deref()),
        ] {
            let value = match original {
                Some(original) if !original.trim().is_empty() => format!("{original},{LOOPBACK}"),
                _ => LOOPBACK.to_string(),
            };
            std::env::set_var(key, value);
        }
        EnsureNoProxyGuard {
            no_proxy,
            lowercase_no_proxy,
            _lock: lock,
        }
    }

    #[test]
    fn sse_line_buffer_reassembles_split_multibyte_and_multiple_lines() {
        let mut buffer = crate::stream::SseLineBuffer::new();

        let first = serde_json::json!({
            "choices": [{ "delta": { "content": "こんにちは" } }]
        })
        .to_string();
        let second = serde_json::json!({
            "choices": [{ "delta": { "content": "world" } }]
        })
        .to_string();
        let payload = format!("data: {first}\n\ndata: {second}\n\n");

        // "こ" (E3 81 93) の 1 バイト目直後でチャンクを分割する。
        let split = payload.find("こんにちは").expect("text should be present") + 1;
        let bytes = payload.as_bytes();
        assert!(buffer.push(&bytes[..split]).is_empty());
        let lines = buffer.push(&bytes[split..]);

        let mut pending = VecDeque::new();
        push_openai_sse_lines(lines, &mut pending);
        let events: Vec<StreamEvent> = pending.into_iter().collect();

        assert_eq!(events.len(), 2, "1 チャンクの複数行を全て順序どおり返す");
        assert!(matches!(&events[0], StreamEvent::TextDelta(t) if t == "こんにちは"));
        assert!(matches!(&events[1], StreamEvent::TextDelta(t) if t == "world"));
    }

    #[test]
    fn sse_buffer_flushes_trailing_data_line_without_newline() {
        let mut buffer = crate::stream::SseLineBuffer::new();
        let mut pending = VecDeque::new();

        push_openai_sse_lines(
            buffer.push(b"data: {\"choices\":[{\"delta\":{\"content\":\"hi\"}}]}\n"),
            &mut pending,
        );
        // 改行のない終端行は push では確定しない。
        assert!(buffer.push(b"data: [DONE]").is_empty());
        assert_eq!(pending.len(), 1);

        push_openai_sse_lines(buffer.flush(), &mut pending);

        assert_eq!(pending.len(), 2);
        assert!(matches!(
            pending.pop_front(),
            Some(StreamEvent::TextDelta(ref text)) if text == "hi"
        ));
        assert!(matches!(pending.pop_front(), Some(StreamEvent::Done)));
    }

    // 外部 HTTP を呼ばず、ダミー値だけで検証できる純粋ロジックに限定する。
    // 実 API キー・実 endpoint は一切使用しない。
    fn provider() -> AzureProvider {
        AzureProvider::new(
            "dummy-azure-key-for-tests",
            "https://dummy-endpoint.invalid",
        )
    }

    #[test]
    fn id_and_name_are_stable() {
        let provider = provider();
        assert_eq!(provider.id(), "azure");
        assert_eq!(provider.name(), "Azure OpenAI");
    }

    #[test]
    fn new_stores_endpoint_and_dummy_key_with_default_config() {
        let provider = provider();

        assert_eq!(provider.config.api_key, "dummy-azure-key-for-tests");
        assert_eq!(provider.config.endpoint, "https://dummy-endpoint.invalid");
        assert!(provider.config.deployment_name.is_none());
        assert!(provider.config.api_version.is_none());
    }

    #[test]
    fn models_are_prepopulated_with_expected_ids() {
        let provider = provider();
        let models = provider.models();

        assert_eq!(models.len(), 4);
        let ids: Vec<&str> = models.iter().map(|m| m.id.as_str()).collect();
        assert_eq!(
            ids,
            vec!["gpt-4o", "gpt-4o-mini", "gpt-4-turbo", "gpt-35-turbo"]
        );
        assert!(models
            .iter()
            .all(|m| m.provider == "azure" && !m.name.is_empty()));
    }

    #[test]
    fn get_model_returns_known_model_fields() {
        let provider = provider();
        let model = provider
            .get_model("gpt-4o")
            .expect("gpt-4o should be present");

        assert_eq!(model.id, "gpt-4o");
        assert_eq!(model.name, "GPT-4o (Azure)");
        assert_eq!(model.provider, "azure");
        assert_eq!(model.context_window, 128000);
        assert_eq!(model.max_output_tokens, 16384);
        assert_eq!(model.cost_per_million_input, 2.5);
        assert_eq!(model.cost_per_million_output, 10.0);
    }

    #[test]
    fn get_model_distinguishes_capability_flags() {
        let provider = provider();

        let gpt_4o = provider
            .get_model("gpt-4o")
            .expect("gpt-4o should be present");
        assert!(gpt_4o.supports_vision);
        assert!(gpt_4o.supports_tools);

        let gpt_35 = provider
            .get_model("gpt-35-turbo")
            .expect("gpt-35-turbo should be present");
        assert!(!gpt_35.supports_vision);
        assert!(gpt_35.supports_tools);
        assert_eq!(gpt_35.name, "GPT-3.5 Turbo (Azure)");
    }

    #[test]
    fn get_model_returns_none_for_unknown_id() {
        let provider = provider();
        assert!(provider.get_model("gpt-99").is_none());
        assert!(provider.get_model("").is_none());
    }

    #[test]
    fn models_returns_owned_snapshot() {
        let provider = provider();
        let mut models = provider.models();
        models.clear();

        assert!(models.is_empty());
        assert_eq!(provider.models().len(), 4);
    }

    #[test]
    fn build_url_uses_model_as_deployment_and_default_api_version() {
        let provider = provider();

        assert_eq!(
            provider.build_url("gpt-4o", false),
            "https://dummy-endpoint.invalid/openai/deployments/gpt-4o/chat/completions\
             ?api-version=2024-02-15-preview"
        );
    }

    #[test]
    fn build_url_trims_trailing_slash_from_endpoint() {
        let provider = AzureProvider::new(
            "dummy-azure-key-for-tests",
            "https://dummy-endpoint.invalid/",
        );

        assert_eq!(
            provider.build_url("gpt-4o", true),
            "https://dummy-endpoint.invalid/openai/deployments/gpt-4o/chat/completions\
             ?api-version=2024-02-15-preview"
        );
    }

    #[test]
    fn build_url_honors_explicit_deployment_and_api_version() {
        let provider = AzureProvider::with_config(AzureConfig {
            api_key: "dummy-azure-key-for-tests".to_string(),
            endpoint: "https://dummy-endpoint.invalid".to_string(),
            deployment_name: Some("my-deployment".to_string()),
            api_version: Some("2024-10-01-preview".to_string()),
        });

        assert_eq!(
            provider.build_url("gpt-4o", false),
            "https://dummy-endpoint.invalid/openai/deployments/my-deployment/chat/completions\
             ?api-version=2024-10-01-preview"
        );
    }

    /// 1 接続だけを処理するループバック HTTP モックを起動する。
    /// 外部送信は行わず、書き込みの間隔を空けて別 TCP チャンクとして届ける。
    /// bind 失敗時に graceful skip すると false green になるため明示失敗させる。
    async fn spawn_azure_sse_mock(writes: Vec<Vec<u8>>) -> (String, tokio::task::JoinHandle<()>) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        use tokio::net::TcpListener;

        let listener = TcpListener::bind("127.0.0.1:0")
            .await
            .expect("loopback TCP bind must succeed; skipping would hide a false green");
        let addr = listener
            .local_addr()
            .expect("loopback address must be available");
        let content_length: usize = writes.iter().map(Vec::len).sum();
        let headers = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {content_length}\r\nConnection: close\r\n\r\n"
        );

        let handle = tokio::spawn(async move {
            let (mut socket, _) = listener
                .accept()
                .await
                .expect("mock server should accept the provider connection");
            let mut request_bytes = Vec::new();
            let mut chunk = [0u8; 4096];
            while !request_bytes.windows(4).any(|w| w == b"\r\n\r\n") {
                let read = socket
                    .read(&mut chunk)
                    .await
                    .expect("mock server should read the provider request");
                assert!(read > 0, "リクエストが読み取れない");
                request_bytes.extend_from_slice(&chunk[..read]);
            }
            let request = String::from_utf8_lossy(&request_bytes);
            assert!(
                request.contains("dummy-azure-key-for-tests"),
                "ダミーの api-key ヘッダがループバック先へ届くこと"
            );
            socket
                .write_all(headers.as_bytes())
                .await
                .expect("mock server should write response headers");
            for (index, payload) in writes.into_iter().enumerate() {
                if index > 0 {
                    tokio::time::sleep(std::time::Duration::from_millis(50)).await;
                }
                socket
                    .write_all(&payload)
                    .await
                    .expect("mock server should write response body chunk");
                socket
                    .flush()
                    .await
                    .expect("mock server should flush the chunk");
            }
        });

        (format!("http://{addr}"), handle)
    }

    /// bytes_stream → try_unfold → Event の実経路をループバック経由で進める。
    async fn collect_azure_stream_events(base_url: &str) -> Vec<StreamEvent> {
        let provider = AzureProvider::new("dummy-azure-key-for-tests", base_url);
        let request = ChatRequest::new("gpt-4o", vec![Message::user("hi")]).with_stream(true);
        let mut stream = provider
            .chat_stream(request)
            .await
            .expect("chat_stream should succeed against the loopback mock");

        let mut events = Vec::new();
        while let Some(event) = stream.next().await {
            events.push(event.expect("stream event should not be an error"));
        }
        events
    }

    #[tokio::test]
    async fn azure_stream_reassembles_data_line_split_across_writes() {
        let _no_proxy = ensure_no_proxy().await;
        let body = "data: {\"choices\":[{\"delta\":{\"content\":\"hello\"}}]}\n\
                    data: [DONE]\n";
        let marker = "\"content\":\"hel";
        let split_at = body
            .find(marker)
            .expect("fixture must contain the split marker")
            + marker.len();
        let (first, second) = body.as_bytes().split_at(split_at);
        assert!(first.ends_with(marker.as_bytes()));
        assert!(second.starts_with(b"lo\"}}"));

        let (base_url, server) = spawn_azure_sse_mock(vec![first.to_vec(), second.to_vec()]).await;
        let events = collect_azure_stream_events(&base_url).await;
        server.await.expect("mock server task should not panic");

        assert!(
            events.iter().any(
                |event| matches!(event, StreamEvent::TextDelta(delta) if delta.as_str() == "hello")
            ),
            "行の途中で分断されたデータ行は結合される必要がある: {events:?}"
        );
        assert!(
            matches!(events.last(), Some(StreamEvent::Done)),
            "終端の [DONE] が Event になる必要がある: {events:?}"
        );
    }

    #[tokio::test]
    async fn azure_stream_preserves_multibyte_text_split_across_writes() {
        let _no_proxy = ensure_no_proxy().await;
        let text = "こんにちは";
        let body = format!(
            "data: {{\"choices\":[{{\"delta\":{{\"content\":\"{text}\"}}}}]}}\n\
             data: [DONE]\n"
        );
        // "こ" (E3 81 93) の 1 バイト目直後で分断する。
        let split_at = body.find(text).expect("fixture must contain text") + 1;
        assert!(!body.is_char_boundary(split_at));
        let (first, second) = body.as_bytes().split_at(split_at);

        let (base_url, server) = spawn_azure_sse_mock(vec![first.to_vec(), second.to_vec()]).await;
        let events = collect_azure_stream_events(&base_url).await;
        server.await.expect("mock server task should not panic");

        assert!(
            events.iter().any(
                |event| matches!(event, StreamEvent::TextDelta(delta) if delta.as_str() == text)
            ),
            "マルチバイト文字が U+FFFD に置換されてはならない: {events:?}"
        );
        assert!(
            matches!(events.last(), Some(StreamEvent::Done)),
            "終端の [DONE] が Event になる必要がある: {events:?}"
        );
    }

    #[tokio::test]
    async fn azure_stream_flushes_trailing_data_line_without_newline() {
        let _no_proxy = ensure_no_proxy().await;
        let body = "data: {\"choices\":[{\"delta\":{\"content\":\"hi\"}}]}\n\
                    data: [DONE]";
        assert!(!body.ends_with('\n'));
        let split_at = body
            .find("data: [DONE]")
            .expect("fixture must contain the trailing line");
        let (first, second) = body.as_bytes().split_at(split_at);

        let (base_url, server) = spawn_azure_sse_mock(vec![first.to_vec(), second.to_vec()]).await;
        let events = collect_azure_stream_events(&base_url).await;
        server.await.expect("mock server task should not panic");

        assert!(
            events.iter().any(
                |event| matches!(event, StreamEvent::TextDelta(delta) if delta.as_str() == "hi")
            ),
            "改行のある行は通常どおり Event になる: {events:?}"
        );
        assert!(
            matches!(events.last(), Some(StreamEvent::Done)),
            "改行のない終端データ行は flush で Done になる必要がある: {events:?}"
        );
    }
}

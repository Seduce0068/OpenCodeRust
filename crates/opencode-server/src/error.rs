use axum::{
    http::{header, HeaderValue, StatusCode},
    response::{IntoResponse, Response},
    Json,
};
use serde_json::json;

/// 機微情報のキー名かどうかを判定する。
///
/// 大文字小文字を無視し、`-` と `_` を同一視して正規化したうえで **suffix 一致** を行う。
/// 完全一致ではなく suffix 一致にすることで、OAuth 系の `client_secret` /
/// `client-secret` / `access_token` / `api-key` / `refresh_token` / `id_token` など、
/// 既知の語に接頭辞が付いた形も検出できる。
fn is_secret_key(key: &str) -> bool {
    const SENSITIVE_KEY_SUFFIXES: &[&str] = &[
        "token",
        "secret",
        "password",
        "authorization",
        "bearer",
        "api_key",
        "apikey",
        "credential",
        "credentials",
        "secret_key",
        "private_key",
        "access_key",
    ];

    let normalized = key
        .trim_matches(|c: char| !c.is_ascii_alphanumeric() && c != '_' && c != '-')
        .replace('-', "_");
    // camelCase の境界（small→large）を _ へ変換し、secretKey → secret_key に正規化する。
    let mut with_boundaries = String::with_capacity(normalized.len() + 4);
    let mut previous: Option<char> = None;
    for ch in normalized.chars() {
        if ch.is_uppercase() && previous.is_some_and(|p| p.is_lowercase() || p.is_ascii_digit()) {
            with_boundaries.push('_');
        }
        with_boundaries.push(ch);
        previous = Some(ch);
    }
    let normalized = with_boundaries.to_ascii_lowercase();
    SENSITIVE_KEY_SUFFIXES
        .iter()
        .any(|suffix| normalized.ends_with(suffix))
}

/// エラー詳細の末尾に付く一般的な結果語かどうかを判定する。
///
/// 機微値の後続語を伏せ続けると `failed` などの結果語まで消えてトレース可能性が
/// 失われるため、値語を 1 語以上マスクした後に限りマスクを解除する目印として使う。
/// 結果語そのものを秘密として扱うことはしない（キー名側は常に伏せる）。
fn is_result_word(word: &str) -> bool {
    const RESULT_WORDS: &[&str] = &[
        "failed",
        "failure",
        "rejected",
        "denied",
        "expired",
        "invalid",
        "error",
        "errors",
        "timeout",
        "timed_out",
        "unavailable",
        "refused",
        "succeeded",
        "success",
        "done",
    ];
    let lowered = word.to_ascii_lowercase();
    RESULT_WORDS.contains(&lowered.as_str())
}

/// 内部エラーの詳細を tracing ログへ出す前に、パスとトークンらしい値を伏せる。
///
/// クライアントには汎用メッセージと相関 ID だけを返し、内部詳細はログへ残す。
/// その際にファイルパス（`/...` / `C:\...` / URL）や認証トークン値がログへ
/// 流出しないよう、該当する単語を `<redacted>` に置換する。
/// マスク継続中でも表示してよい既知のログフィールド名。
///
/// `def=123` のような値内部の代入記号を新しい KeyValue と誤認して公開する
/// ことを防ぐため、境界として認めるキー名を既知のものへ限定する。
fn is_known_log_field(key: &str) -> bool {
    matches!(
        key.to_ascii_lowercase().as_str(),
        "status"
            | "model"
            | "error"
            | "type"
            | "request_id"
            | "session_id"
            | "service"
            | "code"
            | "id"
            | "duration"
            | "attempt"
            | "retry"
            | "provider"
            | "message"
    )
}

pub(crate) fn redact_sensitive_detail(detail: &str) -> String {
    // ログ側のマスクは山括弧形式 `<redacted>` に固定する。
    // UI 表示側（opencode-tui）は `[redacted]` を用いる。共有定数を新設しない
    // スコープのため、テストで値を固定して形式の漂移を検出する。
    const REDACTED: &str = "<redacted>";
    let words: Vec<&str> = detail.split_whitespace().collect();
    let mut words_out: Vec<&str> = Vec::with_capacity(words.len());
    let mut redact_next = false;

    for (index, word) in words.iter().enumerate() {
        let trimmed = word.trim_matches(|c: char| matches!(c, ',' | ';' | ')' | ']'));
        let key = trimmed.split(['=', ':']).next().unwrap_or("");
        let secret_key = is_secret_key(key);
        let looks_like_path = trimmed.contains('/') || trimmed.contains('\\');
        let looks_like_token = trimmed.len() >= 24
            && trimmed
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | '+' | '='));
        // 既知フィールドの境界、または末尾の結果語だけがマスクを解除する。
        // 語数上限は設けず、長い秘密値の後続語が漏れないようにする。
        let known_boundary =
            (word.contains('=') || word.contains(':')) && !secret_key && is_known_log_field(key);
        let trailing_result = is_result_word(trimmed) && index + 1 == words.len();
        let release = known_boundary || trailing_result;

        if redact_next && !release {
            words_out.push(REDACTED);
        } else {
            if release {
                redact_next = false;
            }
            if secret_key || looks_like_path || looks_like_token {
                words_out.push(REDACTED);
            } else {
                words_out.push(word);
            }
            if secret_key {
                redact_next = true;
            }
        }
    }
    words_out.join(" ")
}

/// 相関 ID を払い出し、redact 済みの構造化フィールド付きでサーバエラーを記録する。
///
/// `InternalError` / `ProviderError` / セッション永続化失敗で共用する。
/// 呼び出し側は必ず redact 済みの詳細だけを渡し、生エラー文字列を渡さない。
/// クライアントには相関 ID だけを返し、内部詳細はログへ残す。
pub(crate) fn log_error_with_correlation_id(
    event: &'static str,
    kind: &'static str,
    safe_detail: &str,
) -> String {
    let correlation_id = uuid::Uuid::new_v4().to_string();
    tracing::error!(
        correlation_id = %correlation_id,
        error_kind = %kind,
        detail = %safe_detail,
        event = %event,
        "server error"
    );
    correlation_id
}

/// ProviderError のログ詳細を `provider_id` と `status` だけに絞る。
///
/// プロバイダのレスポンス本文・トークン値はこの関数へ渡されないため、
/// tracing ログへ漏れない。識別子も念のため redact を通す。
fn provider_log_detail(provider_id: &str, status: Option<u16>) -> String {
    format!(
        "provider_id={} status={}",
        redact_sensitive_detail(provider_id),
        status
            .map(|code| code.to_string())
            .unwrap_or_else(|| "none".to_owned())
    )
}

#[derive(Debug, thiserror::Error)]
pub enum ApiError {
    #[error("Session not found: {0}")]
    SessionNotFound(String),

    #[error("Not found: {0}")]
    NotFound(String),

    #[error("Bad request: {0}")]
    BadRequest(String),

    /// プロバイダ層の失敗。
    ///
    /// `provider_id` / `status` は tracing ログへ構造化フィールドとして残す。
    /// `detail`（プロバイダの本文）は redact してクライアント文言に載せるが、
    /// ログには渡さない（本文・トークン値の漏洩防止）。
    #[error("Provider error: {detail}")]
    ProviderError {
        provider_id: String,
        status: Option<u16>,
        detail: String,
    },

    #[error("Invalid request: {0}")]
    InvalidRequest(String),

    #[error("Internal error: {0}")]
    InternalError(String),

    /// 認証失敗（401）。
    ///
    /// `auth_middleware` の 401 レスポンスを `ApiError` へ集約するために追加した
    /// バリアント。後方互換のため旧 401 形式
    /// `{"error":"unauthorized","message":"..."}` のみを返す。共通スキーマの
    /// `error.type` に相当する値はトップレベル `error` の文字列値として保持され、
    /// ネストした `error` オブジェクト（`error.type` / `error.message`）は出力しない
    /// （詳細は `IntoResponse`）。
    #[error("Unauthorized: {0}")]
    Unauthorized(String),
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        // 4 要素目は旧 401 形式（レガシーなトップレベル `message`）を選ぶフラグで、
        // `Unauthorized` バリアントのみ true。
        // 5 要素目は InternalError / ProviderError の相関 ID（他バリアントは None）。
        // 共通スキーマは `{"error":{"message","type"}}` だが、旧 401 レスポンスは
        // `{"error":"unauthorized","message":"..."}` を返していた。後方互換のため
        // `Unauthorized` は旧形式のみを返し、共通スキーマの `error.type` に相当する値は
        // トップレベル `error` の文字列値として保持する。ネストした `error` オブジェクト
        // （`error.type` / `error.message`）は出力しない（wire 形式は不変）。
        let (status, message, error_type, include_legacy_message, correlation_id) = match self {
            ApiError::SessionNotFound(id) => (
                StatusCode::NOT_FOUND,
                format!("Session not found: {}", id),
                "session_not_found",
                false,
                None,
            ),
            ApiError::NotFound(msg) => (StatusCode::NOT_FOUND, msg, "not_found", false, None),
            ApiError::BadRequest(msg) => (StatusCode::BAD_REQUEST, msg, "bad_request", false, None),
            // 相関 ID を返し、tracing には provider_id と status だけを残す。
            // プロバイダの本文は redact してボディへ載せるが、ログへは渡さない。
            ApiError::ProviderError {
                provider_id,
                status,
                detail,
            } => {
                let safe_detail = redact_sensitive_detail(&detail);
                let log_detail = provider_log_detail(&provider_id, status);
                let correlation_id =
                    log_error_with_correlation_id("provider error", "provider_error", &log_detail);
                (
                    StatusCode::BAD_GATEWAY,
                    format!("Provider error: {safe_detail}"),
                    "provider_error",
                    false,
                    Some(correlation_id),
                )
            }
            ApiError::InvalidRequest(msg) => (
                StatusCode::BAD_REQUEST,
                format!("Invalid request: {}", msg),
                "invalid_request",
                false,
                None,
            ),
            // 内部詳細はボディへ出さず、相関 ID 付きで tracing ログへ残す。
            // ログにもパス / トークン値が出ないよう redact してから記録する。
            ApiError::InternalError(msg) => {
                let safe_detail = redact_sensitive_detail(&msg);
                let correlation_id =
                    log_error_with_correlation_id("internal error", "internal_error", &safe_detail);
                (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Internal server error".to_owned(),
                    "internal_error",
                    false,
                    Some(correlation_id),
                )
            }
            ApiError::Unauthorized(msg) => (
                StatusCode::UNAUTHORIZED,
                if msg.is_empty() {
                    "Invalid or missing authentication token".to_owned()
                } else {
                    msg
                },
                "unauthorized",
                true,
                None,
            ),
        };

        let body = if include_legacy_message {
            // 旧 401 契約 `{"error":"unauthorized","message":"..."}` を維持する。
            // 共通スキーマの `error.type` と同等の値をトップレベル `error` の文字列値
            // として載せる。ネストした `error` オブジェクトは出力しない。
            // `include_legacy_message` は Unauthorized バリアントのときだけ true
            // なので、この分岐は Unauthorized 専用かつ到達可能。
            json!({
                "error": error_type,
                "message": message
            })
        } else if let Some(correlation_id) = correlation_id {
            json!({
                "error": {
                    "message": message,
                    "type": error_type,
                    "correlation_id": correlation_id
                }
            })
        } else {
            json!({
                "error": {
                    "message": message,
                    "type": error_type
                }
            })
        };

        let mut response = (status, Json(body)).into_response();
        // RFC 9110 / RFC 6750: 401 レスポンスには WWW-Authenticate ヘッダが必須。
        // スキーム名 "Bearer" のみの固定値を返し、トークン値やパスは一切含めない。
        // 他のバリアント（4xx/5xx）にはヘッダを付与せずレスポンスを不変に保つ。
        if status == StatusCode::UNAUTHORIZED {
            response
                .headers_mut()
                .insert(header::WWW_AUTHENTICATE, HeaderValue::from_static("Bearer"));
        }
        response
    }
}

pub type Result<T> = std::result::Result<T, ApiError>;

#[cfg(test)]
mod tests {
    use super::*;

    async fn assert_response(
        error: ApiError,
        expected_status: StatusCode,
        expected_type: &str,
        expected_message: &str,
    ) {
        let response = error.into_response();
        assert_eq!(response.status(), expected_status);

        let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();
        let body: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(body["error"]["type"], expected_type);
        assert_eq!(body["error"]["message"], expected_message);
    }

    #[tokio::test]
    async fn session_not_found_maps_to_404() {
        assert_response(
            ApiError::SessionNotFound("abc".to_owned()),
            StatusCode::NOT_FOUND,
            "session_not_found",
            "Session not found: abc",
        )
        .await;
    }

    #[tokio::test]
    async fn not_found_maps_to_404() {
        assert_response(
            ApiError::NotFound("missing".to_owned()),
            StatusCode::NOT_FOUND,
            "not_found",
            "missing",
        )
        .await;
    }

    #[tokio::test]
    async fn bad_request_maps_to_400() {
        assert_response(
            ApiError::BadRequest("bad".to_owned()),
            StatusCode::BAD_REQUEST,
            "bad_request",
            "bad",
        )
        .await;
    }

    #[tokio::test]
    async fn provider_error_maps_to_502() {
        assert_response(
            ApiError::ProviderError {
                provider_id: "openai".to_owned(),
                status: Some(502),
                detail: "down".to_owned(),
            },
            StatusCode::BAD_GATEWAY,
            "provider_error",
            "Provider error: down",
        )
        .await;
    }

    #[tokio::test]
    async fn provider_error_returns_correlation_id_without_leaking_token() {
        // 回帰ガード (OBS-02): ProviderError も相関 ID を返し、
        // プロバイダ本文に含まれるトークン値をボディへ出さない。
        let secret = "sk-abcdefghijklmnopqrstuvwxyz0123456789";
        let response = ApiError::ProviderError {
            provider_id: "openai".to_owned(),
            status: Some(401),
            detail: format!("upstream rejected token={secret}"),
        }
        .into_response();
        assert_eq!(response.status(), StatusCode::BAD_GATEWAY);

        let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();
        let body: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(body["error"]["type"], "provider_error");
        let correlation_id = body["error"]["correlation_id"]
            .as_str()
            .expect("provider error must return a correlation id");
        assert!(
            uuid::Uuid::parse_str(correlation_id).is_ok(),
            "correlation id must be a UUID: {correlation_id}"
        );
        let text = body.to_string();
        assert!(!text.contains(secret), "token value must not leak: {text}");
    }

    #[test]
    fn provider_log_detail_includes_only_provider_id_and_status() {
        // 回帰ガード (OBS-02): tracing へ渡す詳細は provider_id と status のみで、
        // レスポンス本文やトークン値は含まれない。
        let detail = provider_log_detail("openai", Some(429));
        assert!(detail.contains("provider_id=openai"), "{detail}");
        assert!(detail.contains("status=429"), "{detail}");
        assert!(!detail.contains("body"), "{detail}");
        assert!(!detail.contains("token"), "{detail}");

        let secret = "sk-abcdefghijklmnopqrstuvwxyz0123456789";
        let redacted = provider_log_detail(secret, Some(500));
        assert!(!redacted.contains(secret), "{redacted}");
        assert!(redacted.contains("<redacted>"), "{redacted}");

        let unspecified = provider_log_detail("openai", None);
        assert!(unspecified.contains("status=none"), "{unspecified}");
    }

    /// 回帰テスト（R2）: 内部エラーのログマスクは山括弧形式 `<redacted>` に固定する。
    /// UI 表示側の `[redacted]` に漂移しないことを検出する。
    #[test]
    fn redact_sensitive_detail_uses_log_angle_bracket_marker() {
        let masked = redact_sensitive_detail("token=abc123");
        assert_eq!(
            masked, "<redacted>",
            "log mask must stay in angle-bracket form"
        );
        assert!(!masked.contains("[redacted]"));
        assert!(!masked.contains("abc123"), "token value leaked: {masked}");
    }

    #[tokio::test]
    async fn invalid_request_maps_to_400() {
        assert_response(
            ApiError::InvalidRequest("oops".to_owned()),
            StatusCode::BAD_REQUEST,
            "invalid_request",
            "Invalid request: oops",
        )
        .await;
    }

    #[tokio::test]
    async fn internal_error_maps_to_500_without_internal_detail() {
        // 回帰ガード: 内部メッセージはボディへ出ず、汎用メッセージ＋相関 ID のみ。
        let response = ApiError::InternalError("boom".to_owned()).into_response();
        assert_eq!(response.status(), StatusCode::INTERNAL_SERVER_ERROR);

        let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();
        let body: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(body["error"]["type"], "internal_error");
        assert_eq!(body["error"]["message"], "Internal server error");
        let correlation_id = body["error"]["correlation_id"]
            .as_str()
            .expect("correlation id must be returned");
        assert!(
            uuid::Uuid::parse_str(correlation_id).is_ok(),
            "correlation id must be a UUID: {correlation_id}"
        );
        assert!(!body.to_string().contains("boom"));
    }

    #[tokio::test]
    async fn internal_error_never_leaks_paths_or_tokens_to_body() {
        let secret = "sk-abcdefghijklmnopqrstuvwxyz0123456789";
        let response = ApiError::InternalError(format!(
            "read /home/user/.secrets/auth.json with token={secret} failed"
        ))
        .into_response();
        let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();
        let body: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        let text = body.to_string();
        assert!(!text.contains("/home/user"), "path must not leak: {text}");
        assert!(!text.contains("auth.json"), "path must not leak: {text}");
        assert!(!text.contains(secret), "token value must not leak: {text}");
    }

    #[test]
    fn redacted_internal_detail_hides_paths_and_token_values() {
        let redacted = redact_sensitive_detail(
            "read /home/user/.secrets/auth.json with token=sk-abcdefghijklmnopqrstuvwxyz012345 failed",
        );
        assert!(!redacted.contains("/home/user"), "{redacted}");
        assert!(!redacted.contains("auth.json"), "{redacted}");
        assert!(
            !redacted.contains("sk-abcdefghijklmnopqrstuvwxyz012345"),
            "{redacted}"
        );
        assert!(redacted.contains("<redacted>"), "{redacted}");
        // 無害な詳細はログに残る（トレース可能性を維持）。
        assert_eq!(
            redact_sensitive_detail("find_text scan task failed: JoinError"),
            "find_text scan task failed: JoinError"
        );
    }

    #[test]
    fn redacted_internal_detail_hides_inline_secret_key_values() {
        // 回帰ガード (R4): "token=abc123" のようにキーと値が同一語にある場合、
        // 値が 24 文字未満でもキー語自体を <redacted> に置換する。
        let redacted = redact_sensitive_detail("provider rejected token=abc123 request");
        assert!(!redacted.contains("abc123"), "{redacted}");
        assert!(!redacted.contains("token"), "{redacted}");
        assert!(redacted.contains("<redacted>"), "{redacted}");
    }

    #[test]
    fn redacted_internal_detail_hides_bearer_header_and_short_values() {
        // 回帰ガード (R4): "Authorization: Bearer xyz" のトークン値と、
        // 24 文字未満の機微値をログへ出さない。
        let redacted = redact_sensitive_detail("Authorization: Bearer xyz was rejected");
        assert!(!redacted.contains("xyz"), "{redacted}");
        assert!(!redacted.contains("Authorization"), "{redacted}");
        assert!(!redacted.contains("Bearer"), "{redacted}");

        let redacted = redact_sensitive_detail("secret hunter2 leaked");
        assert!(!redacted.contains("hunter2"), "{redacted}");

        let redacted = redact_sensitive_detail("password: short2 failed");
        assert!(!redacted.contains("short2"), "{redacted}");
    }

    #[test]
    fn is_secret_key_normalizes_case_and_separators_and_uses_suffix_match() {
        for key in [
            "token",
            "TOKEN",
            "client_secret",
            "client-secret",
            "CLIENT_SECRET",
            "access_token",
            "access-token",
            "ACCESS_TOKEN",
            "api-key",
            "api_key",
            "API_KEY",
            "apikey",
            "refresh_token",
            "id_token",
            "authorization",
            "Bearer",
            "password",
            "x-amz-security-token",
            "private_key",
        ] {
            assert!(is_secret_key(key), "expected secret key: {key}");
        }

        for safe in [
            "find_text",
            "model",
            "provider",
            "status",
            "duration",
            "JoinError",
        ] {
            assert!(!is_secret_key(safe), "unexpected secret key: {safe}");
        }
    }

    #[test]
    fn redacted_internal_detail_hides_camel_case_keys_and_multiword_values() {
        let detail =
            "oauth secretKey=abc123 accessKey: xyz privateKey=q7 client_secret: ab cd ef failed";
        let redacted = redact_sensitive_detail(detail);
        for leaked in [
            "abc123",
            "xyz",
            "q7",
            "secretKey",
            "accessKey",
            "privateKey",
        ] {
            assert!(!redacted.contains(leaked), "leaked {leaked}: {redacted}");
        }
        assert!(redacted.contains("<redacted>"), "{redacted}");
    }

    #[test]
    fn redacted_internal_detail_hides_multiword_secret_values_but_keeps_result_word() {
        // 回帰ガード (task-23): "secret: ab cd ef failed" の複数語値はすべて伏せる。
        // 旧実装は budget=1 のため 2 語目以降 (cd / ef) がレスポンス本文と
        // tracing ログへ漏れていた。結果語 failed はトレース可能性のため残す。
        let redacted = redact_sensitive_detail("secret: ab cd ef failed");
        assert_eq!(
            redacted, "<redacted> <redacted> <redacted> <redacted> failed",
            "all value words must be masked while the trailing result word stays: {redacted}"
        );
        for leaked in ["ab", "cd", "ef"] {
            assert!(!redacted.contains(leaked), "leaked {leaked}: {redacted}");
        }
        assert!(redacted.ends_with("failed"), "{redacted}");
    }

    #[test]
    fn redacted_internal_detail_masks_long_values_and_mid_value_result_words() {
        // R4-iter7: 語数上限を撤廃し、4 語目以降と値途中の結果語も漏らさない。
        let redacted = redact_sensitive_detail("secret: ab cd ef gh failed");
        assert_eq!(
            redacted, "<redacted> <redacted> <redacted> <redacted> <redacted> failed",
            "long value words must stay masked: {redacted}"
        );
        for leaked in ["ab", "cd", "ef", "gh"] {
            assert!(!redacted.contains(leaked), "leaked {leaked}: {redacted}");
        }

        // 値の途中に現れる結果語で解除してはならない。
        let redacted = redact_sensitive_detail("secret: alpha failed beta");
        assert_eq!(
            redacted, "<redacted> <redacted> <redacted> <redacted>",
            "mid-value result word must not release masking: {redacted}"
        );
        assert!(!redacted.contains("beta"), "{redacted}");
    }

    #[test]
    fn redacted_internal_detail_does_not_release_on_value_assignment() {
        // R4-iter7: 値に含まれる `=` を既知以外のキー境界と誤認しない。
        let redacted = redact_sensitive_detail("secret: ab cd def=123 status: ok");
        assert_eq!(
            redacted, "<redacted> <redacted> <redacted> <redacted> status: ok",
            "value assignment must not release masking: {redacted}"
        );
        assert!(!redacted.contains("def=123"), "{redacted}");
    }

    #[test]
    fn redacted_internal_detail_releases_at_next_key_boundary() {
        // 回帰ガード (task-23): 機微キーでない新しい KeyValue が出たら必ず解除し、
        // それ以降の通常語はマスクせず表示する（無限マスクでメッセージを壊さない）。
        let redacted = redact_sensitive_detail("secret: ab cd status: ok model=openai");
        assert_eq!(
            redacted, "<redacted> <redacted> <redacted> status: ok model=openai",
            "normal words after a new key must remain visible: {redacted}"
        );
        for leaked in ["ab", "cd"] {
            assert!(!redacted.contains(leaked), "leaked {leaked}: {redacted}");
        }
        assert!(redacted.contains("status: ok"), "{redacted}");
        assert!(redacted.contains("model=openai"), "{redacted}");
    }

    #[test]
    fn redacted_internal_detail_keeps_non_secret_lines_intact() {
        // 回帰ガード (task-23): 秘密キーを含まない行は過剰マスクしない。
        let detail = "find_text scan task failed: JoinError model=openai status=ok duration=12ms";
        assert_eq!(redact_sensitive_detail(detail), detail);
    }

    #[test]
    fn redacted_internal_detail_hides_oauth_keys_even_with_short_values() {
        // 回帰ガード (R2): OAuth 系のキーは完全一致でなくてもマスクし、
        // 値が短くてもキー語と後続値を <redacted> に置換する。
        let detail = concat!(
            "oauth client_secret=abcdef access_token: ghijkl ",
            "api-key=mnopqr refresh_token=stuvwx id_token=yzabcd client-secret=efghij"
        );
        let redacted = redact_sensitive_detail(detail);
        for leaked in [
            "abcdef",
            "ghijkl",
            "mnopqr",
            "stuvwx",
            "yzabcd",
            "efghij",
            "client_secret",
            "access_token",
            "api-key",
            "refresh_token",
            "id_token",
        ] {
            assert!(!redacted.contains(leaked), "leaked {leaked}: {redacted}");
        }
        assert!(redacted.contains("<redacted>"), "{redacted}");
        // 無害な語はトレース可能性のため残る。
        assert!(redacted.contains("oauth"), "{redacted}");

        // キーと値が別語でも、値が 2 文字でも伏せる。
        let short = redact_sensitive_detail("client_secret: q7 failed");
        assert!(!short.contains("q7"), "{short}");
        assert!(!short.contains("client_secret"), "{short}");
        assert!(short.ends_with("failed"), "{short}");
    }

    #[tokio::test]
    async fn unauthorized_maps_to_401_with_legacy_body_format() {
        // 回帰ガード (AUTH-401-SCHEMA-01): 401 ボディはドキュメント通り旧形式
        // `{"error":"unauthorized","message":"..."}` のみ。共通スキーマのネストした
        // `error` オブジェクト（`error.type` / `error.message`）は出力しない。
        let response = ApiError::Unauthorized("Invalid or missing authentication token".to_owned())
            .into_response();
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);

        let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();
        let body: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(
            body["error"], "unauthorized",
            "legacy clients read error as the string \"unauthorized\""
        );
        assert_eq!(
            body["message"], "Invalid or missing authentication token",
            "legacy top-level message must be preserved for older clients"
        );
        // `error` は文字列であり、ネストした error.type / error.message は存在しない。
        assert!(
            body.get("error").and_then(|v| v.get("type")).is_none(),
            "401 must stay in legacy format without nested error.type: {body}"
        );
    }

    #[tokio::test]
    async fn unauthorized_empty_message_uses_safe_default() {
        // 空文字でも旧形式の error 値 "unauthorized" だけを安全に返し、
        // トークン値を露出しない。
        let response = ApiError::Unauthorized(String::new()).into_response();
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);

        let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();
        let body: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(body["error"], "unauthorized");
        assert_eq!(body["message"], "Invalid or missing authentication token");
    }

    #[tokio::test]
    async fn unauthorized_response_includes_bearer_www_authenticate_header() {
        // 回帰ガード (AUTH-401-HEADER-01): 401 には固定値 "Bearer" の
        // WWW-Authenticate ヘッダが必要（RFC 9110 / RFC 6750）。
        // トークン値やパスはヘッダへ出さず、ボディの旧形式も不変とする。
        let response = ApiError::Unauthorized("Invalid or missing authentication token".to_owned())
            .into_response();
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);

        let authenticate = response
            .headers()
            .get(header::WWW_AUTHENTICATE)
            .expect("401 response must carry WWW-Authenticate");
        assert_eq!(authenticate.to_str().unwrap(), "Bearer");

        let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();
        let body: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        // 旧 401 ボディ形式 `{"error":"unauthorized","message":"..."}` は不変。
        assert_eq!(body["error"], "unauthorized");
        assert_eq!(body["message"], "Invalid or missing authentication token");
    }

    #[test]
    fn non_unauthorized_response_has_no_www_authenticate_header() {
        // 回帰ガード: ヘッダ追加は Unauthorized(401) のみに限定し、
        // 他のバリアントのレスポンスは不変（ヘッダ無し）を保つ。
        let response = ApiError::BadRequest("bad".to_owned()).into_response();
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
        assert!(response.headers().get(header::WWW_AUTHENTICATE).is_none());
    }

    #[tokio::test]
    async fn client_error_variants_keep_stable_shape_without_correlation_id() {
        let cases = vec![
            (
                ApiError::SessionNotFound("missing-session".to_owned()),
                StatusCode::NOT_FOUND,
                "session_not_found",
                "Session not found: missing-session",
            ),
            (
                ApiError::NotFound("nope".to_owned()),
                StatusCode::NOT_FOUND,
                "not_found",
                "nope",
            ),
            (
                ApiError::BadRequest("bad payload".to_owned()),
                StatusCode::BAD_REQUEST,
                "bad_request",
                "bad payload",
            ),
            (
                ApiError::InvalidRequest("field x is required".to_owned()),
                StatusCode::BAD_REQUEST,
                "invalid_request",
                "Invalid request: field x is required",
            ),
        ];

        for (error, expected_status, expected_type, expected_message) in cases {
            let response = error.into_response();
            assert_eq!(response.status(), expected_status);
            assert!(
                response.headers().get(header::WWW_AUTHENTICATE).is_none(),
                "non-401 should not set WWW-Authenticate"
            );

            let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
                .await
                .unwrap();
            let body: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
            assert_eq!(body["error"]["type"], expected_type);
            assert_eq!(body["error"]["message"], expected_message);
            assert!(
                body["error"].get("correlation_id").is_none(),
                "client errors should not include correlation_id: {body}"
            );
        }
    }
}

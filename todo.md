---
type: Todo
title: "OpenCodeRust プロジェクトTODO"
description: "OpenCodeRust 固有のタスク。横断タスクはグローバルTODOへ。"
tags:
  - todo
  - tasks
  - "opencoderust"
generated:
  by: opencode
  at: "2026-11-17T20:11:47+09:00"
reviewed:
  by: cross-review (20 reviewers / 6 validators)
  at: "2026-11-17T21:29:22+09:00"
status: current
---

## 進行中

（なし）

## 未着手

### 優先度: 高（swarm review+discovery 2026-11-28）

- [x] **Anthropic SSE モックの bind 失敗が graceful skip で green になる**
  — `provider_integration.rs:236-249` / R5-TS / high / confirmed
  - 2026-11-28 対応済み: Option 戻り値と early return を除去し、bind / local_addr
    失敗を `expect` による明示失敗へ変更。既存アサーションと NO_PROXY ガード維持。
  - 検証: `cargo test -p opencode-provider anthropic_stream`（3 passed, exit 0）
- [x] **破損した session_input.metadata 1 行でサーバ起動が失敗する**
  — `repository.rs:1219` / `routes.rs:4090` / R2-ER / high / confirmed
  - 2026-11-28 対応済み: `list_pending_all_tolerant` を追加し、破損行を warn＋
    failed 終端化、起動時 resume のみを切り替え。通常 API の fail-loud 維持。
  - 検証: `cargo test -p opencode-server`
    `resume_queued_prompts_tolerates_one_corrupt_row`（exit 0）
- [x] **ユーザー向け案内が存在しない `opencode` コマンドを指示する**
  — `cli/main.rs:3798, 5258, 5308, 5351` / R5-VU / high / confirmed
  - 2026-11-28 対応済み: `BIN_NAME` 定数を導入し、認証・upgrade・MCP 案内を
    `opencoderust` へ統一。旧コマンドが残らないソース走査テストを追加。
  - 検証: `cargo test -p opencode-cli`（124 passed, exit 0）
- [x] **`Config.keybinds` が TUI へ配線されず再割当できない**
  — `keybind.rs:147, 156` / `app_context.rs:145` / `schema.rs:151`
  / R5-UX / high / confirmed
  - `KeybindRegistry::new()` がデフォルト固定で config を読まない。
    Ctrl+S 等を占有する端末や代替キーが必要な利用者が詰まる。
  - 2026-12-24 確認済み: `run_tui()` → `App::new_with_config` →
    `AppContext::apply_ui_config` → `KeybindRegistry::apply_config` で配線済み（PR #21）。

### 優先度: 中（swarm review+discovery 2026-11-28）

- [ ] **HTTP/TUI 経路の LSP ツールが実処理されない（設計判断待ち）**
  — `server/Cargo.toml:21` / `lsp_tool.rs:189, 367` / `tool.rs:418-439`
  / R1-AR + R4-iter6 / confirmed
  - 2026-11-28: `features=["lsp"]` を試行したが、`ToolContext.lsp_registry` が
    `None` のままで "LSP registry not available" を返すだけの false green と
    判明し差し戻し。本番 ToolContext 生成箇所（executor.rs / main.rs / prompt.rs）
    への `LspClientRegistry` 構築・`with_lsp_registry` 注入が必要（ライフサイクル
    設計を含むためユーザー承認待ち）。feature 追加のみで LSP 対応と説明しない。
- [x] **`/log` の `message` に機微情報マスクが未適用**
  — `routes.rs:7295, 7380` / R4-OB / confirmed
  - 2026-11-28 対応済み: `redacted_log_message`（sanitize → redact → 再 sanitize）
    を適用し 4096 制限と extra 構造化を維持。ダミー トークン非露出の回帰追加。
  - 検証: `cargo test -p opencode-server log_observability_tests`（6 passed, exit 0）
- [x] **PATCH /config の永続化失敗が 200 成功として返る**
  — `routes.rs:4819-4904` / `README.md:171-179` / R4-DR / confirmed
  - 2026-11-28 対応済み: 失敗時のみ `persisted: false` を返し、成功時形状は
    不変。warn は固定エラー種別のみ（生エラー・パス・値なし）。README に
    再起動時に失われる旨を追記。
  - 検証: `cargo test -p opencode-server config_patch_runtime_tests`
    （13 passed, exit 0）
- [x] **機微キーの複数語値が redaction budget=1 で漏れる**
  — `error.rs:86-134` / R2-ER / confirmed
  - 2026-11-28 対応済み: 語数上限を撤廃し、既知ログフィールド境界か末尾の
    結果語でのみ解除。値途中の結果語や `def=123` 形式の値内部代入は境界と
    誤認しない（R4-iter7 の3指摘を R5 で修正）。
  - 検証: `cargo test -p opencode-server error::tests`（25 passed, exit 0）
- [x] **find_text/find_files の再帰が symlink 循環で無限再帰する**
  — `routes.rs:5830-6046` / R3-IV / confirmed
  - 2026-11-28 対応済み: canonicalize 済み visited HashSet と MAX_SCAN_DEPTH=128
    を導入し、`file_type()` で symlink ディレクトリの再帰をスキップ。
  - 検証: `cargo test -p opencode-server search_safety_tests`（5 passed, exit 0）
- [x] **`/file/read` と `/find/text` がファイル全体を無制限に読み込む**
  — `routes.rs:5603-5656` / R3-IV / confirmed
  - 2026-11-28 対応済み: `read_bounded_text` が metadata.len() と
    `Read::take(MAX+1)` の二重ガードで 8 MiB を遵守。超過は固定 BadRequest。
  - 検証: `oversize_file_returns_fixed_bad_request_for_read_and_find`（exit 0）
- [x] **MCP 削除/接続の生エラーが tracing と API ログへ流出**
  — `mcp_oauth.rs:153-161, 470-620` / R4-OB / confirmed
  - 2026-11-28 対応済み: 共有ヘルパを固定文言化し、`log_event` にも
    マスク済み固定値のみを渡す。API の `error` フィールド契約は不変。
  - 検証: `cargo test -p opencode-server mcp_oauth`（40 passed, exit 0）
- [x] **git diff 失敗が空の差分として握り潰される**
  — `snapshot.rs:148-246` / `summary.rs:167-184` / R2-ER / confirmed
  - 2026-11-28 対応済み: git 失敗を固定文言 `snapshot diff failed` の Err へ
    伝播し、summary 側は `snapshot_diff_failed` の固定 warn。空差分は warn なし。
  - 検証: snapshot 13件・compute_diff 2件（exit 0）
- [x] **batch 実行の `do_update_part` 失敗が完全に無視される**
  — `batch.rs:45-74, 187-287` / R2-ER / likely
  - 2026-11-28 対応済み: 3 状態すべてで固定 event/status/error_kind の warn
    を発行。BatchResult 形状は不変（wire を変えない方針）。
  - 検証: `cargo test -p opencode-tool batch`（9 passed, exit 0）
- [x] **generate の OpenAPI spec が 501 ルートを 200 として advertise する**
  — `cli/main.rs:4833-5006` / R1-AR / confirmed
  - 2026-11-28 対応済み: 9 件の 501 operation に `x-not-implemented: true` を
    付与。既存 operationId / responses / x-codeSamples は不変。
  - 検証: `cargo test -p opencode-cli generate_spec`（2 passed, exit 0）
- [x] **opencode.jsonc の ollama provider が黙って無視される**
  — `bootstrap.rs:2333-2346` / R1-CF / confirmed
  - 2026-11-28 対応済み: Ollama の /v1 を OpenAI-compatible 経路で登録。
    baseURL は既存ヘルパで解決し未設定时は localhost:11434/v1。api key 無し
    でもダミー固定値で登録し、他 provider の登録は不変。
  - 検証: `cargo test -p opencode-provider ollama`（3 passed, exit 0）
- [x] **ADR-0008 のカバレッジ表が古いスナップショットのまま**
  — `adr-0008:108-176` / `docs/README.md:34-35` / R5-DC / confirmed
  - 2026-11-28 対応済み: 表を当時スナップショットと明記し計測日/コマンドを
    付与。pty 行を履歴注記へ分離、現在 21 クレート、現行値 49.19%・前回
    49.20% に統一。テスト件数は履歴と現行（3495）を日付付きで分離。
  - 検証: markdownlint 0 issues / OKF validator all passed。
- [ ] **共有 CI ワークフローが可変タグ @v1 で参照されている**
  — `ci.yml:30` / `README.md:351` / R1-CF + R4-CI / likely
  - フルコミット SHA 固定＋Renovate 更新運用へ切り替えるか、タグ追従を
    ADR に明示する（同一根拠の二重指摘を統合）。
- [x] **Help ダイアログが固定 74x22 で小さい端末で末尾が切れる**
  — `components/dialogs/help.rs:49-73` / R5-UX / confirmed
  - スクロール状態が無く 80x24 前提。動的高さまたは PgUp/PgDn と
    80x20 の回帰テストを追加する。
  - 2026-12-24 確認済み: `scroll_offset` / `max_scroll` と PgUp/PgDn を実装し、
    80x20 を含む回帰テストを追加済み。
- [x] **USER_GUIDE と CLI リファレンスが現行フラグ/検証手順と乖離**
  — `USER_GUIDE.md:81, 275-284` / `docs/opencode-cli.md:26, 54-89` / R5-VU / confirmed
  - 2026-11-28 対応済み: `config --check` と警告継続挙動を追加、オプション
    一覧を docs/opencode-cli.md へ集約し現行 --help に更新。OKF 準拠も修正。
  - 検証: markdownlint 0 issues / OKF validator all passed。

### 優先度: 低（swarm review+discovery 2026-11-28）

- [ ] **stats の cost persistence 未実装（常に Cost unavailable）**
  — `cli/main.rs:4345, 8984` / `README.md:108` / R1-AR / confirmed
  - 実コスト永続化を実装するか README / CLI about を tokens-only に修正する。
- [x] **`formatter: true` が untagged で Disabled(true) に解釈される**
  — `opencode.jsonc:150` / `schema.rs:1734-1737` / R1-CF / likely
  - 有効化のつもりが無効化になる。bool を Enabled(空 map) へ変換するか
    `{ disabled: bool }` 形式へ統一し `config --check` で警告する。
  - 2026-12-24 確認済み: カスタム `Deserialize` が `true` を `Enabled(空 map)` へ
    変換し、`false` のみ無効化として扱う（回帰テストあり）。
- [ ] **PTY 生成 API がクライアント指定 env を無検証で注入する**
  — `routes.rs:6154-6167` / `pty.rs:169-172` / R3-AU / likely
  - `LD_PRELOAD` / `PATH` 等の上書きを許す。env allowlist と command 承認を検討。
- [ ] **worktree API が target_path / branch の正規化を行わない**
  — `routes.rs:7067-7094` / `worktree.rs:156-212` / R3-IV / likely
  - 絶対パス・`../`・先頭 `-` を拒否し、git ref format で検証する。
- [ ] **境界値/DB 整合の unprotected 経路を一括対応**
  — `compaction.rs:111-127` / `truncation.rs:112-117`
  / `repository.rs:142-146, 761-781` / R2-BV/DI / likely
  - TokenUsage の unchecked 加算、cleanup 日時アンダーフロー、負タイムスタンプの
    u64 ラップ、(speculative) `replace_for_session` の検証がトランザクション外。
    各々 saturating/checked と同一トランザクション化、境界テストを追加する。
- [x] **表示の旧ブランド `--version` 不在と Toast 色_only 表現**
  — `cli/main.rs:1205, 1207` / `components/toast.rs:29-123` / R5-UX / confirmed
  - `OpenCode` 表記を `OpenCodeRust` へ統一し `#[command(version)]` を検討。
    Toast は重要度をテキスト接頭辞でも示し、自動消去を緩和する。
  - 2026-12-24 対応済み: CLI は `#[command(version)]` と `OpenCodeRust` 表記（PR #48）、
    Toast は Success/Warning/Error のテキスト接頭辞（PR #47）。
- [ ] **security-audit runbook の残作業が現行 audit 設定と矛盾**
  — `security-audit.md:157-159` / `.cargo/audit.toml` / R4-DR / confirmed
  - ignore=[] の現状へ更新し、過去判断は日付付き triage 記録として残す。

### 優先度: 高

- [ ] **[H-01]** 秘密情報の平文保存（GitHub PAT）
  - `.env:1` に GitHub PAT が平文、`.envrc:1` の dotenv で direnv 自動ロード、copilot-auth.ts
    が `GITHUB_TOKEN` 参照。取り消し再発行し、リポジトリ外の秘密管理先へ移して dotenv を無効化する
  - 関連（2026-11-28 更新）: GET /config のマスキングは全設定へ拡張済み
    （provider / top-level env / mcp.env / mcp.environment / headers /
    oauth.clientSecret）。models.*.api_key は旧実装でも再帰マスク済みで stale。
    レガシー移行の opencode.json は 0600 atomic 書き出し済み、config.bak も
    Unix で 0600 固定＋権限設定失敗時の削除を実装済み。
  - 残存: Windows の ACL 非対称、config.bak が symlink のケース（ローカル書込権限
    が必要な speculative）、`.env` のトークン取り消し・再発行（外部認証操作のため
    ユーザー承認待ち）。
- [ ] **[H-03]** プラグイン subprocess bridge のサプライチェーン／信頼境界
  - 2026-11-19 一部対応: parse_npm_spec を Result 化し未指定/`*`/dist-tag/range を
    install 前に拒否、npm 名ルール検証、scoped 名保持、`--ignore-scripts` 付与。
    plugin-host.ts に validatePluginImportPath を追加（bare/scoped/pkg@version/file://
    のみ許可、`..` とパーセントエンコード traversal を拒否、import は正規化済み URL）。
    file:// 生成は `Url::from_file_path` へ（Windows/特殊文字対応）。
  - 残存: lockfile/integrity 完全固定、完全な許可リスト、auth.fetch の URL/ヘッダ検証、
    `$` ヘルパ、Deno `--allow-all`。信頼モデルと例外手続きは ADR-0010 に記録済み
    （2026-11-28）。Deno の `deno install --ignore-scripts` 対応は未確認（外部仕様）。
- [ ] **[H-04]** MCP 実行時依存の完全性検証（2 件は固定済み、残りに絞る）
  - `chrome-devtools-mcp` / `tavily-mcp` は Exact 固定済み。未対応は
    `@modelcontextprotocol/server-devtools` と `server-playwright` が公式 npm で
    404（パッケージ不在）のため固定不能。代替（`@playwright/mcp` 等）の選定、
    lockfile 生成、CI npm スキャン対象化）
  - 2026-11-19 調査: 推奨は**外部確認が必要**。代替候補 `@playwright/mcp` は名前のみ
    todo.md に存在し、実在性・バージョン・保守状況の裏付けがローカルに皆無。
    npm lockfile / package.json は存在せず新規設営から。CI は cargo audit のみで
    npm スキャン対象なし（共通ワークフロー委譲のため改修先の調整も必要）。
    chrome-devtools サーバが既存するため devtools は統合/削除の可能性もある（speculative）。
    persist キュー、session_repo.update/create とメッセージ置換の同一トランザクション化、
    古い snapshot の遅延 commit による更新喪失（推測のまま）
    セッション永続化と promoted 更新の同一トランザクション化（repository.rs 変更要）と、
    下流での queue_id による重複レスポンス排除。完全な二重課金防止は未検証
- [ ] **[H-13]** TUI イベントルートのブロッキング HTTP と全件再マッピング
  - 2026-11-19 一部対応: 常時 501 の `refresh_skill_list_dialog` /
    `refresh_lsp_status` を 5 秒 Tick から削除。LSP はステータス表示を開く時のみ、
    スキルは既存のスキル一覧オープン時のみ同期するよう変更（表示内容は不変）。
  - 2026-11-19 調査で訂正: 背景の「Tick 2 秒」は不正確。`TICK_RATE_MS=16` で
    2 秒は session 同期ゲート、5 秒は aux 同期ゲート（app.rs:41,786,792）。
    残存は `get_session` + `get_messages`（2 秒）と `list_sessions` 系 + status + MCP
    （5 秒）の同期 HTTP、全件再取得・再マッピング、30s timeout テールリスク。
  - 推奨は**イベント駆動・差分同期**（server に since/version ベースの増分
    メッセージ API、SSE の message.updated をトリガに全件 get_messages を差分適用へ）。
    spawn_blocking は TUI に Tokio runtime が無く直接用いられない。未計測で体感は speculative。

### 優先度: 中

- [ ] **CLI/server の agent 解決ロジック重複（ドリフトリスク）**
  — `cli/main.rs:147` / CFGMAP-01-R4 / 中
- [ ] **CLIARG-05 が attach/TUI 経路に適用されない**
  — `cli/main.rs:2940` / CFGMAP-01-R4 / 中
- [x] **default_agent 配線の CLI 統合回帰テスト不足**
  — 2026-11-28 対応済み（CLI 引列パース経由の回帰 8 件＋TUI 抽出 1 件）。
    旧 `cli/main.rs:2978` は attach フラグ必須チェックで stale。完了セクション参照。
- [ ] **[M-03]** 未接続クレートと責務重複（PTY）による責務分離の形骸化
  - 2026-11-19 対応済み: 外部参照 0 を再確認し、opencode-pty を workspace member から
    外しクレートごと削除（Cargo.lock のエントリも更新）。server 版 PtyManager は
    現状維持で /pty 契約・M-43 挙動に影響なし。自己テスト 1 件消失で総数 2214→2213。
  - 2026-11-19 調査: 2 つの PtyManager は API 非互換（sync spawn + `mpsc<String>` vs
    async CRUD + `broadcast<Vec<u8>>` + replay）で直接置換不可。配線は約 500 行の
    実移管で wire 契約・M-43 回収の回帰リスクあり（見積りは speculative）。
  - 前提を訂正: util は CLI が実使用（L-04 で配線済み）で「無依存」は stale。
    watcher は core の GitWatcher と config.watcher に機能分散（別 ADR 判断）。
    local-llm は外部 MCP 起動想定（登録有無は未確認）、codemode は ADR-0006 維持。
    2026-11-19 に opencode-tool の 12 ファイル 33 箇所を `execution_with_source` へ、
    opencode-provider の 20 ファイル 62 箇所を `api_error_with_source` /
    `network_error_with_source` へ置換（メッセージ不変・非対象は据え置き、旧パターン残存 0）。
    残存 `ExecutionError` 17 箇所は下位エラーが無い固定文字列／StatusCode／別バリアント。
    未対応: StreamError(e.to_string()) と InvalidArguments(e.to_string())（serde_json）。
    新バリアントは *enum 非 non_exhaustive* のため下流列挙には破壊的変更になりうる
- [x] **[M-05]** Todo 状態を最小配線（2026-11-19、swarm-coding R1-R6）
  - SessionPrompt に with_todo_manager / with_todo_hooks を追加し ToolContext へ
    with_todo_update / with_todo_get を注入（false success を解消）。server 側で
    state.todo_manager と todo.updated broadcast を配線、TUI はイベント受信と
    /event 再接続時の GET /session/{id}/todo 再同期を追加。
  - 残存: DB 永続化（with_database）、CLI 実コマンド、TodoStatus 3 重定義の統合、
    SessionPrompt::new のデフォルトコールバック None（本番経路は注入済み）。
- [ ] **[M-11 残り]** HTTP テストと OAuth フロー（SSE 行バッファは全adapter対応済み）
  - 2026-11-19 対応済み: Anthropic の SSE 行分割／UTF-8 境界を実 HTTP モックで検証。
    さらに全 16 アダプタを共通 `SseLineBuffer` ベースへ変更（4 エージェント並列）、
    空 TextDelta プレースホルダを全アダプタで廃止、azure/cohere/cerebras/deepinfra は
    try_unfold + 終端 flush 化（R4 の混在/flush 指摘を R5 で修正）。テスト +16 件。
  - 2026-11-19 調査で判明: MCP OAuth callback は実装・配線・テスト済みで旧 TODO は
    stale（server/mcp_oauth.rs:519-564, routes.rs:3228-3240）。state 省略による
    CSRF バイパス（保存 state をエコーして比較が空になる）を修正し、state 必須化
    ＋400 化の回帰テスト 2 件を追加。
  - 2026-11-19 対応済み: registry の OAuth manager を server 名キー HashMap 化し
    `add_http` / `add_sse` へ注入。server `connect()` は Authorized 時に
    `oauth_client_for` の manager を登録（複数 OAuth サーバのトークン誤送信を防止）。
    ログアウト時に manager を削除、read guard を跨ぐ await を解消。
    discovery.rs に loopback HTTP モック（新規依存なし・false green 回避）で
    7 件の実 HTTP テストを追加。テスト +11 件。
  - 2026-11-21 対応済み: openai.rs の per-chunk from_utf8_lossy を廃止し、
    生バイトを改行まで保持してからデコード（UTF-8 境界安全）。
  - 2026-11-28 対応済み: RFC8707 resource を AuthEntry へ後方互換永続化し、
    再起動相当の再読み込み後も authorize_url / token request の双方へ付与。
    永続化失敗時はメモリへ未永続化値を入れない順序に修正（R4 採用）。
  - 2026-11-28 対応済み: azure にループバック実 HTTP ハーネスを追加し、
    bytes_stream → try_unfold → Event の実経路で分段行・UTF-8 境界・終端 flush
    を検証。NO_PROXY ガードをテスト内へ追加。
  - 未対応: SSE transport は RemoteMcpConfig に選択肢が無く server connect から
    未到達（add_sse 側の注入自体は実装済み）。
  - 残存（R4 記録）: 50ms sleep によるチャンク分離は決定的でなく false green
    の可能性residual。bind 失敗時は明示失敗済み。イベント検証は完全一致でない。
    実行時は `NO_PROXY=127.0.0.1,localhost` 付与が必須（テスト doc に明記済み）。
  - 補足: provider/convert.rs は lib.rs から未配線のスタブで、テストを追加しても
    本クレートでは実行されない（2026-11-18 発見、追加は差し戻し済み）
- [x] **[M-15]** 依存の workspace 集約を完了（2026-11-19、swarm-coding R1-R6）
  - L-07 の 20 件＋残り 3 件（dashmap / jsonc-parser / toml）を集約。クレート側
    feature（jsonc-parser の serde）は維持し実効仕様不変。Cargo.lock 差分なし。
    厳密ピン拡充（8/61）は Cargo.lock コミット＋CI locked で再現性担保済みのため
    複数バージョン併存リスクの精査は不要と判断。
  - version/edition/authors/license の workspace 継承は 7 クレートとも完了済み
    逆依存はすべて DAG 内で循環は無く（AGENTS.md のハードルールは充足）、
    session は実質 composition root として provider/tool/mcp/lsp/plugin を直接
    参照するのは設計上説明可能。大規模なトレイト注入反転（90 参照超、
    plugin グローバル singleton の注入化が前提）はコスト対効果で見送り。
    2026-11-19 実施済み: `opencode_permission::BashArity` を tool 内へ移動し
    tool→permission 依存を解消（R4 の 2 トークン panic 指摘を R5 で修正）。
    残存は `opencode_lsp::detect_language` の移動（任意・低優先）。
  - 未使用の `SessionID` の sqlx::Type derive は削除済み。`SessionStatus` は storage が
    実使用し orphan rule で storage への直接移管は不可（newtype＋From/Into 案は未検証）。
- [x] **[M-17 一部]** transform / registry を pub(crate) 化
  （2026-11-19、swarm-coding R1-R6）
  - 外部フルパス参照ゼロの 7 モジュールに加え transform / registry を縮小。
    残存は bootstrap / skill（ファサードへ未再エクスポートの型あり）と provider
    実装 12 モジュール（意図的な公開 API、意図は speculative）。
- [ ] **[M-34 残り]** 依存更新検知の Renovate 委譲とスクリプトゲート
  - 2026-11-19 対応済み: ci.yml に all-features と unsafe lint ゲートを追加（`extra_gates`
    / `clippy_args`、ローカルで両方 green、共通ワークフロー README で入力仕様確認）。
    2026-11-19 追加済み: `renovate.json`（$schema + config:recommended の最小構成）を
    配置。cargo outdated は時間依存で time-bomb になるため CI には入れない方針で、
    依存更新検知は Renovate へ委譲。**GitHub App / self-hosted の有効化は外部サービス
    操作のためユーザー判断として未実施**（設定ファイルだけでは動作しない）。
    `scripts/opencode_llm_mcp.rs` は workspace member 外で `--locked` 再現性の観点から
    ゲート化を見送り（恒久対策は member 化）。脆弱性監査は `audit: true` で既にゲート済み。
- [ ] **[M-37 残り]** 共通 canonicalize ヘルパの async 化（現状維持・実測トリガ付き保留）
  - 2026-11-19 対応済み: find 系 spawn_blocking、read_file の tokio::fs 化、
    get_file_status / current_project_info の git subprocess を tokio::process 化、
    list_files の read_dir/next_entry/file_type/metadata を非同期化（R4 の
    next_entry Err 打ち切り指摘を R5 で修正）、tool 側 glob/read の WalkDir も
    spawn_blocking 化。
  - 2026-11-19 調査: 推奨は**現状維持**。直接呼び出し 5 + 間接 3 の 8 箇所に波及、
    うち 2 箇所は spawn_blocking 内で `block_on` は採用不可。対象パスはローカル cwd 配下
    で実害未計測。真のホットスポットは list_files がエントリ毎に root を再 canonicalize
    する点（syscall 半減可能で async 化より先に最適化候補）。
  - 再検討トリガ: NFS/FUSE マウント対応、または list_files のワーカー占有計測。
    実装時は「純粋述語 + 同期 I/O 版 + 非同期 I/O 版」の 3 層構成を推奨。
- [x] **[M-38 一部]** /stream の初期切断検知を追加（2026-11-19、swarm-coding R1-R6）
  - chat_stream().await を tx.closed() と biased select! で競合、切断時に future を
    ドロップし永続化してから早期リターン（R4 の永続化回帰指摘を R5 で修正）。
    残存: provider 側の上流キャンセル（CancellationToken 追加は 25 実装以上波及で
    高リスク）、/prompt の fire-and-forget 契約上の切断検知不可（明示 abort のみ）。

### 優先度: 低

- [ ] **permissions 配線の load_all 経路・責務分離テスト不足**
  — `config/loader.rs:5296` / CFGMAP-03-R4 / 低
- [ ] **OAuth 失敗時に低レベル CSRF/PKCE 状態が残存**
  — `mcp_oauth.rs:739` / STATE-R1-01-R4 / 低
- [ ] **stream error redact が実 SSE 経路で未検証＋ログ残留**
  — `server/routes.rs:8443` / APICON-01-R4 / 低
- [ ] **[L-04 残り]** tracing の残課題（observability / 効率のみ）
  - 2026-11-19 対応済み: http_request スパン完成（/api session_id 対応、
    TraceLayer on_response で status/latency/outcome、x-request-id 正規化 128 文字）。
    TUI（Tui / Attach / サブコマンドなし）起動時のみログをファイルへ出力し
    stdout 描画干渉を解消。WorkerGuard は main のローカル束縛で保持し終了時
    フラッシュを保証（R4 の static 保持では終了時フラッシュされない指摘を修正）。
  - 2026-11-19 一部対応: load_config の 11 呼び出しを cwd キーの `OnceLock` キャッシュ
    経由へ集約（同一 cwd の再パースを排除、`--dir`/PROJECT/ACP の cwd 切替は维持、
    エラー伝播と .ok() の握り潰しは不変）。
  - 2026-11-28 対応済み: /log の extra を構造化フィールドへ変更（秘密マスクと
    制御文字除去・4096 文字制限を維持）、prompt/stream に session_id と
    request_id のみの開始・完了・切断ログを追加。
  - 残存: prompt 実行の早期 return 経路で完了ログが出ない箇所、新規 request_id
    が HTTP x-request-id と別系列である点（session_id で結合可能）。
    extra の表現が文字列から Debug 構造へ変わったため、既存ログ利用者の
    パーサー更新が必要なら別途対応。rolling 未使用はファイルログを本運用する
    段階で検討。二重初期化は .init() が panic するため呼び出しは 1 箇所に限定。
    設定ファイルのプロセス中変更・env 変更は cwd スナップショット化で反映されない
    （意図した意味論変化。--config / 設定書き込み経路は現状存在しない）。
- [ ] **[L-14 残り]** スナップショット全件 clone の実害計測（現状維持）
  - list_messages の後方互換 pagination は対応済み。2026-11-19 調査で「Arc による
    メッセージ COW」という前提は誤りと判明: メッセージは所有 `Vec<SessionMessage>` で、
    実態は Arc<dyn Fn(&Session)> の update_hook 経由で Session 全体を deep clone
    （1 エミットあたり最大 3 回、TextDelta は 50ms スロットル）。
    Arc::make_mut はスナップショット側が Arc を保持する限り deep clone するため
    O(n) を除去できず、不完全木／構造共有は wire・永続化形式の変更リスクが高い。
    推奨は**現状維持＋実害計測を先行**。まずエミット回数と clone 時間を測り、
    問題が確認されればスナップショット全件送りを増分イベント送りへ変更する検討。

### 優先度: 高（残タスク調査で追加）

- [ ] **[P-01 残り]** upstream 126 パスの直接照合（external_required）
  - /api エイリアスは 2026-11-19 に追加済み（既存ルート維持、TUI/CLI 変更不要）。
    `session_id_from_path()` の /api/session 対応と回帰テストも実装済み
    （server.rs:1987-1993, 2712-2724）で follow-up は stale。互換方針は ADR-0009
    に記録済み（2026-11-28）。
  - 残るは上流 checkout の git object 取得後の 126 パス直接照合のみ。参照先 object
    はローカルに無く、情報は `.cache/investigation/round3-upstream.md:25,150` の
    間接引用。ローカル `.route()` は 109 件だが上流 126 とは同一指標ではない。
- [ ] **[P-02]** `/experimental/generate` の契約が upstream と完全に不一致（現状維持）
  - 2026-11-19 調査（swarm-coding R2）: 推奨は**現状維持（501）＋定義の再設定**。
    Rust 側は既に 501 の not_implemented を返し、旧 placeholder レスポンスは
    wire に出ていない（todo.md の記述は古い）。upstream 想定の
    `/api/experimental/generate/{text,image,decisions}` は未登録で 404 になる。
    upstream 契約の一次情報はローカルに無く（間接引用のみ）、full parity は
    5〜10 ファイル・300〜800 行超の speculative 見積り。
    再定義: 「実装」ではなく「サブパス 404 を契約として明記し 501 方針を維持」。
    follow-up（2026-11-28 完了）: 実際の行番号は experimental_routes()
    登録 `routes.rs:6900` / ハンドラ `6992-6993`（テスト `10970, 11001`）へ
    更新し、MAPPING.md に 404/501 の区別を追記済み。
    実 handler 実装は upstream checkout 取得後の別タスク。
    text/image/decisions を実装し、一覧・有効/無効 (`routes.rs:4411-4421`) も実処理へ
    2026-11-28 対応済み: api_alias_tests に 501 と未登録サブパス 404 の
    実ルータ回帰テストを追加（experimental 固有文言も固定）。

### 優先度: 高（swarm review+discovery 2026-11-20）

### 優先度: 高（swarm review+discovery 2026-11-19）

### 優先度: 中（残タスク調査で追加）

- [ ] **[P-04]** interleaved thinking の runtime 反映（現状維持・定義を再設定）
  - 2026-11-19 調査: 推奨は**現状維持（明記のみ）**。model.interleaved → runtime
    capabilities の変換は bootstrap.rs:965-971 で完了済み。未配線は transform 側だけ
    ではなく、(a) RuntimeModelInfo が capabilities を落とし config が届かない
    (b) PartType::Reasoning が prompt/server の変換で破棄され transform が no-op
    (c) Anthropic wire が thinking ブロック/signature 非対応、の複合。
    `transform_messages` の一括配線は unsupported_parts/normalize/remap の適用で
    wire 回帰リスクあり。完全対応は 4-6 ファイル・60-150 行超（speculative）で
    別タスク。現状は `apply_caching` のみが本番使用。
- [x] **[P-05]** MCP protocol Auto の probe
  - 2026-12-24 確認済み: `initialize` が Auto のとき `2026-07-28` を試し、
    protocol version 拒否時のみ `2025-11-25` へフォールバックする
    (`opencode-mcp/src/client.rs`、PR #23、回帰テスト #24)。
- [ ] **[P-06]** upstream 新規設定キー（timezone 対応、他は明記済み）
  - `timezone` は型が確定（`Option<String>`）し追加済み、回帰テストあり。
    `policies` / `worktree` は構造判明だが runtime 配線が scope 外、`update` / `commands` /
    `plugins` は Rust 側と型不一致（alias すると parse 失敗）のため未対応。
    全キーの型・出典・理由は MAPPING.md に明記済み。未対応はこれら実際の配線
- [ ] **[P-07]** upstream 2026-08〜10 追加グループの parity ギャップ
  - artifacts (G-05)、persistent-pty (G-06)、websearch/rpc/migration/form/media (G-08)、
    v2 core credential/integration/location (G-09)、native ACP (G-11)、JS SDK (G-12)。
    出典は `docs/investigation-final-report.md` と `.cache/investigation/round3-upstream.md`。
    2026-11-28 対応: `docs/parity-gap-priorities.md` に G-01〜G-12 の暫定優先度
    （(a) 確認済み / (b) 未確認 / (c) 次のアクション）を記録済み。確定値ではない。
    voice (G-07) は外部送信を伴うため「合意待ち」として分離し、採用には別途合意が必要

### 優先度: 中（swarm review+discovery 2026-11-20）

- [ ] **リトライでプラグインフックの外部副作用が二重発火**
  — `session/llm.rs:737-744` / ERR2-06 / 中（speculation）
- [ ] **OpenAI Responses→legacy フォールバックが session リトライと掛け算**
  — `openai.rs:1026-1083` / ERR2-07 / 中（speculation）
- [ ] **POST /prompt に冪等キーが無く再送で二重実行**
  — `routes.rs:1991-1999` / API-05 / 中（speculation）
- [ ] **Snapshot::revert が一部失敗で中途半端な復元状態を残す**
  — `session/snapshot.rs:65-137` / ERRPATH-06 / 中（設計判断）
- [ ] **reset_processing が DB 全体の processing を書き換え**
  — `server.rs:672-674` / STATE-06
- [ ] **[残り]** custom fetch proxy が opencode-provider の process-global
  （plugin loader / MCP OAuth は per-instance 化済み）
  — `server.rs:1037` / 既知残存

### 優先度: 中（swarm review+discovery 2026-11-19）

## 完了

- [x] **[Object 文言/Unicode テスト 1 件]** 4 関数を統一
  （2026-11-21、swarm-coding R1-R6）
- [x] **[タイトル warn 実経路テスト 1 件]** Err 分岐を直接検証
  （2026-11-21、swarm-coding R1-R6）
- [x] **[WarnVisitor 検証精度 1 件]** 構造化 error も検出
  （2026-11-21、swarm-coding R1-R6）
- [x] **[タイトル生成エラー 1 件]** 固定 warn で可視化
  （2026-11-21、swarm-coding R1-R6）
- [x] **[CLI パス露出 1 件]** 読み取りエラーを固定文言化
  （2026-11-21、swarm-coding R1-R6）
- [x] **[ls 走査エラー 1 件]** 件数付き warn で通知
  （2026-11-21、swarm-coding R1-R6）
- [x] **[well-known poison 回復 1 件]** キャッシュ操作を黙って捨てない
  （2026-11-21、swarm-coding R1-R6）
- [x] **[エラー/Object 静的メソッド 2 件]** URI エラー固定化と入力統一
  （2026-11-21、swarm-coding R1-R6）
- [x] **[wellknown 内部マージ 1 件]** permissions をキー単位集約
  （2026-11-21、swarm-coding R1-R6）
- [x] **[wellknown permissions 1 件]** 全レイヤ事前正規化を完了
  （2026-11-21、swarm-coding R1-R6）
- [x] **[agent 名正規化 1 件]** CLI と server の trim/空値を統一
  （2026-11-21、swarm-coding R1-R6）
- [x] **[TUI default_agent 1 件]** current_agent へ反映
  （2026-11-21、swarm-coding R1-R6）
- [x] **[default_agent 配線 1 件]** CLI --agent 既定値によるマスクを解消
  （2026-11-21、swarm-coding R1-R6）
- [x] **[レイヤ間 permissions 1 件]** キー単位マージへ（破棄防止）
  （2026-11-21、swarm-coding R1-R6）
- [x] **[permissions Names 1 件]** permission 名を実効 Allow へ
  （2026-11-21、swarm-coding R1-R6）
- [x] **[permissions 配線 1 件]** 権限エンジンへ変換・反映
  （2026-11-21、swarm-coding R1-R6）
- [x] **[formatter 未配線 1 件]** MAPPING.md へ明記
  （2026-11-21、swarm-coding R1-R6）
- [x] **[レガシー MCP disabled 1 件]** V2 と同じ解釈へ統一
  （2026-11-21、swarm-coding R1-R6）
- [x] **[OAuth callback 1 件]** 失敗時に Pending を解除し再認証可能に
  （2026-11-21、swarm-coding R1-R6）
- [x] **[MCP origin TOCTOU 1 件]** 判定と insert を原子的に
  （2026-11-21、swarm-coding R1-R6）
- [x] **[replied イベント処理 1 件]** 共有 ID 集合を更新
  （2026-11-21、swarm-coding R1-R6）
- [x] **[MCP OAuth redact 1 件]** 生 message を 400 ボディから除去
  （2026-11-21、swarm-coding R1-R6）
- [x] **[send_message ロック 1 件]** prompt 実行中の上書きを防止
  （2026-11-21、swarm-coding R1-R6）
- [x] **[stream error redact 1 件]** provider 生エラーの SSE 露出を防止
  （2026-11-21、swarm-coding R1-R6）
- [x] **[API 契約 2 件]** 質問 404 冪等化・session.deleted 配信
  （2026-11-21、swarm-coding R1-R6）
- [x] **[永続化トランザクション 1 件]** session/message を原子保存
  （2026-11-21、swarm-coding R1-R6）
- [x] **[command subtask 1 件]** 未配線として MAPPING.md へ明記
  （2026-11-21、swarm-coding R1-R6）
- [x] **[task_id 検証 1 件]** 生成形式を受理し再開を維持
  （2026-11-21、swarm-coding R1-R6）
- [x] **[plugin チャンク検証 1 件]** 不正 chunk を Protocol エラー化
  （2026-11-21、swarm-coding R1-R6）
- [x] **[search query 検証 1 件]** 空拒否・trim・上限 4096 char
  （2026-11-21、swarm-coding R1-R6）
- [x] **[mcp.timeout 検証 1 件]** 不正値を設定エラー化
  （2026-11-21、swarm-coding R1-R6）
- [x] **[LSP 入力検証 1 件]** 座標 0・空 rename 名を拒否
  （2026-11-21、swarm-coding R1-R6）
- [x] **[CodeMode センチネル 1 件]** Infinity トークンを一意化
  （2026-11-21、swarm-coding R1-R6）
- [x] **[CLI 空入力 1 件]** 暗黙 Yes 選択を防止
  （2026-11-21、swarm-coding R1-R6）
- [x] **[unified diff 行解析 1 件]** hunk 内ヘッダ誤認を修正
  （2026-11-21、swarm-coding R1-R6）
- [x] **[apply_patch 行解析 1 件]** `--` / `++` 始まりデータ行を保持
  （2026-11-21、swarm-coding R1-R6）
- [x] **[入力検証 2 件]** Plan 誤承認と CodeSearch エラー露出を修正
  （2026-11-21、swarm-coding R1-R6）
- [x] **[TUI theme 1 件]** 起動時に config.theme / tui.sidebar を反映
  （2026-11-21、swarm-coding R1-R6）
- [x] **[SSE join 1 件]** 終了時の待ちを 2 秒の期限付き並列待ちへ
  （2026-11-21、swarm-coding R1-R6）
- [x] **[extractor rejection 1 件]** 400 を JSON エラー envelope へ統一
  （2026-11-21、swarm-coding R1-R6）
- [x] **[MCP config 回収 1 件]** 完全削除時に connection_config も破棄
  （2026-11-21、swarm-coding R1-R6）
- [x] **[session cleanup 1 件]** 削除時に per-session コレクションを回収
  （2026-11-21、swarm-coding R1-R6）
- [x] **[todo SSE 原子化 1 件]** 更新と ID 読戻しを同一ロックで実行
  （2026-11-21、swarm-coding R1-R6）
- [x] **[todo SSE id 1 件]** GET と同じ安定 id を配信
  （2026-11-21、swarm-coding R1-R6）
- [x] **[StreamProcessor 1 件]** 本番未使用を明記して現状確定
  （2026-11-21、swarm-coding R1-R6）
- [x] **[Config.username 1 件]** 未配線として MAPPING.md へ明記
  （2026-11-21、swarm-coding R1-R6）
- [x] **[skills.urls 配線 1 件]** ローカル URL を探索ルートへ反映
  （2026-11-21、swarm-coding R1-R6）
- [x] **[default_agent 下流検証 1 件]** PromptInput/metadata を直接検証
  （2026-11-21、swarm-coding R1-R6）
- [x] **[default_agent 配線 1 件]** エージェント選択/downstream へ反映
  （2026-11-21、swarm-coding R1-R6）
- [x] **[404/405 JSON 契約 1 件]** fallback envelope を追加
  （2026-11-21、swarm-coding R1-R6）
- [x] **[設定配線 2 件]** LSP env と MCP OAuth clientId
  （2026-11-21、swarm-coding R1-R6）
- [x] **[wire/doc 2 件]** JSON-RPC 要求分類と 401 ドキュメント整合
  （2026-11-21、swarm-coding R1-R6）
- [x] **[server wire 2 件]** todo SSE 正規化と 401 Bearer ヘッダ
  （2026-11-21、swarm-coding R1-R6）
- [x] **[compaction 設定配線 1 件]** auto/prune/reserved を実行系へ反映
  （2026-11-21、swarm-coding R1-R6）
- [x] **[CLI SSE UTF-8 1 件]** チャンク境界のマルチバイト破壊を防止
  （2026-11-21、swarm-coding R1-R6）
- [x] **[設計判断 2 件]** timeout 既定 / limit=0 を現状維持で確定
  （2026-11-21、swarm-coding R1-R6）
- [x] **[要求 ID 競合 1 件]** 調査の結果・修正不要（到達不能）と判断
  （2026-11-21、swarm-coding R1-R6）
- [x] **[要求 ID 削除 1 件]** 回答/拒否成功時に共有集合から削除
  （2026-11-21、swarm-coding R1-R6）
- [x] **[要求 ID 去重 1 件]** SSE/resync の双方向去重を共有状態へ集約
  （2026-11-21、swarm-coding R1-R6）
- [x] **[SSE 保留要求再同期 1 件]** 再接続時に permission/question を復元
  （2026-11-21、swarm-coding R1-R6）
- [x] **[OAuth 共有ロック 2 件]** プロセス共有化と 401 経路の直列化
  （2026-11-21、swarm-coding R1-R6）
- [x] **[OAuth refresh 1 件]** 同一インスタンスの並行 refresh を抑制
  （2026-11-21、swarm-coding R1-R6）
- [x] **[CodeMode 空白 2 件]** ECMAScript 準拠の trim / 日付区切り
  （2026-11-21、swarm-coding R1-R6）
- [x] **[パス区切り 2 件]** ls ignore / grep glob の Windows 区切り対応
  （2026-11-21、swarm-coding R1-R6）
- [x] **[CORS 大小文字 2 件]** whitelist / ビルトイン許可リストを統一
  （2026-11-21、swarm-coding R1-R6）
- [x] **[CR 改行 2 件]** Edit / skill の正規化を apply_patch と統一
  （2026-11-21、swarm-coding R1-R6）
- [x] **[質問再送 1 件]** 送信成功時のみ要求を削除
  （2026-11-21、swarm-coding R1-R6）
- [x] **[権限 reply 冪等化 1 件]** 再送 404 でプロンプトを閉じる
  （2026-11-21、swarm-coding R1-R6）
- [x] **[権限 await ロック外 1 件]** Head-of-line ブロックを解消
  （2026-11-21、swarm-coding R1-R6）
- [x] **[file_time 配線 1 件]** 本番 ToolContext で stale 検出を有効化
  （2026-11-21、swarm-coding R1-R6）
- [x] **[WriteTool ロック 1 件]** Write/Edit 間の lost update を防止
  （2026-11-21、swarm-coding R1-R6）
- [x] **[provider 空配列 1 件]** whitelist / blacklist を明示クリア可能へ
  （2026-11-21、swarm-coding R1-R6、空配列クリア残存を完結）
- [x] **[skills 空配列 1 件]** paths / urls を明示クリア可能へ
  （2026-11-21、swarm-coding R1-R6）
- [x] **[grep エラー伝播 1 件]** 一部ファイル失敗を握りつぶさない
  （2026-11-21、swarm-coding R1-R6）
- [x] **[差分表示幅 1 件]** Unicode 表示幅基準・Split モード対応
  （2026-11-21、swarm-coding R1-R6）
- [x] **[文字列境界 2 件]** TaskKind 誤分類・空ファイル名候補
  （2026-11-21、swarm-coding R1-R6）
- [x] **[column/version 2 件]** UTF-16 column・LSP version checked
  （2026-11-21、swarm-coding R1-R6）
- [x] **[util 文字数 2 件]** バイト数ではなく文字数で算出
  （2026-11-21、swarm-coding R1-R6）
- [x] **[tool_calls index 1 件]** u64→u32 切詰による衝突を防止
  （2026-11-21、swarm-coding R1-R6）
- [x] **[数値境界 2 件]** 使用率 100% クランプ・選択肢キー境界
  （2026-11-21、swarm-coding R1-R6）
- [x] **[空配列クリア 1 件]** primary_tools を ExplicitStringList 化
  （2026-11-21、swarm-coding R1-R6）
- [x] **[空配列クリア 1 件]** watcher.ignore を ExplicitStringList 化
  （2026-11-21、swarm-coding R1-R6）
- [x] **[Anthropic tool_use 1 件]** 空 ID イベントを出さない
  （2026-11-21、swarm-coding R1-R6）
- [x] **[session status 1 件]** 取得失敗時に busy 表示を維持
  （2026-11-21、swarm-coding R1-R6）
- [x] **[username 永続化 1 件]** 環境由来既定値をファイルへ書かない
  （2026-11-21、swarm-coding R1-R6）
- [x] **[glob 1 件]** 不正メタ文字の全マッチ化を修正
  （2026-11-21、swarm-coding R1-R6）
- [x] **[codemode 2 件]** NaN ソート順序と truncated 判定
  （2026-11-21、swarm-coding R1-R6）
- [x] **[McpClient close 1 件]** in-flight receive とデッドロックしない
  （2026-11-21、swarm-coding R1-R6）
- [x] **[BashTool 完了判定 1 件]** 背景子の EOF 待ちでハングしない
  （2026-11-21、swarm-coding R1-R6）
- [x] **[MCP stderr 1 件]** stdio 子の stderr を null 化してブロック防止
  （2026-11-21、swarm-coding R1-R6）
- [x] **[clipboard zombie 1 件]** 書込失敗時も子を reap
  （2026-11-21、swarm-coding R1-R6）
- [x] **[MCP SSE 再接続 2 件]** 旧リスナ abort と violation/Notify リセット
  （2026-11-21、swarm-coding R1-R6）
- [x] **[乱数並行安全性 1 件]** Math.random を CAS 更新へ
  （2026-11-21、swarm-coding R1-R6）
- [x] **[config 並行更新 1 件]** PATCH の read-modify-write を直列化
  （2026-11-21、swarm-coding R1-R6）
- [x] **[URLSearchParams 1 件]** WHATWG urlencoded 規則（'+' ↔ 空白）
  （2026-11-21、swarm-coding R1-R6）
- [x] **[トランザクション/エンコーディング 2 件]** cascade 削除・ログ Cf 除去
  （2026-11-21、swarm-coding R1-R6）
- [x] **[agent 解決 1 件]** 未知名を build へ黙って化けさせない
  （2026-11-21、swarm-coding R1-R6）
- [x] **[CLI 引数検証 4 件]** attach URL / mcp 排他 / session ID / upgrade
  （2026-11-21、swarm-coding R1-R6）
- [x] **[Ctrl+Shift+C 1 件]** プロンプト入力のコピーへルーティング
  （2026-11-21、swarm-coding R1-R6）
- [x] **[セッション一覧選択 1 件]** 背景更新時も選択を維持
  （2026-11-21、swarm-coding R1-R6）
- [x] **[権限ボタン座標 1 件]** render 時の実ボタン行を記録
  （2026-11-21、swarm-coding R1-R6）
- [x] **[TUI 権限応答 2 件]** reply 共通化と成功時のみ要求削除
  （2026-11-21、swarm-coding R1-R6）
- [x] **[port=0 起動 1 件]** state URL / ログに実バインドポートを反映
  （2026-11-21、swarm-coding R1-R6）
- [x] **[IPv6 hostname 1 件]** bind/URL 生成と unspecified 正規化
  （2026-11-21、swarm-coding R1-R6）
- [x] **[provider URL 1 件]** Vertex/Google base_url の末尾スラッシュ正規化
  （2026-11-21、swarm-coding R1-R6）
- [x] **[Agent part status 1 件]** task 成否を completed/error へ反映
  （2026-11-21、swarm-coding R1-R6）
- [x] **[キュー再試行 1 件]** 上限超過を failed 終端化
  （2026-11-21、swarm-coding R1-R6）
- [x] **[MCP ディスク同期 1 件]** 削除・無効化をインメモリへ反映
  （2026-11-21、swarm-coding R1-R6）
- [x] **[設定/再試行 2 件]** PATCH 正規化と Retry-After 大小文字対応
  （2026-11-21、swarm-coding R1-R6）
- [x] **[provider 添付生成 1 件]** 画像出力から ToolResult attachments を生成
  （2026-11-21、swarm-coding R1-R6）
- [x] **[ToolResult 添付 2 件]** FilePart 保持と本番 prompt/HTTP wire への配線
  （2026-11-21、swarm-coding R1-R6）
- [x] **[ID/Part 境界 7 件]** timestamp・todo ID・旧 JSON 互換・要約 redact
  （2026-11-21、swarm-coding R1-R6）
- [x] **[TUI ローカル保存 2 件]** atomic 化・権限保持・破損時退避
  （2026-11-21、swarm-coding R1-R6）
- [x] **[デコード/既定値 5 件]** warn 可視化・max_tokens/URL 共有定数化
  （2026-11-21、swarm-coding R1-R6）
- [x] **[compact status 1 件]** Archived/Completed を往復で復元
  （2026-11-21、swarm-coding R1-R6）
- [x] **[ログ redact 2 件]** SSE エラー・chat_stream 開始エラーの生出力防止
  （2026-11-21、swarm-coding R1-R6）
- [x] **[設定/状態不変 3 件]** timeout 0・archive 解除・steps 0
  （2026-11-21、swarm-coding R1-R6）
- [x] **[文字列/I/O 5 件]** auth atomic 0600・非UTF8 上書き防止・truncate 境界
  （2026-11-21、swarm-coding R1-R6）
- [x] **[数値/並行 4 件]** days 境界・timeout・登録競合・subsession 直列化
  （2026-11-21、swarm-coding R1-R6）
- [x] **[パス/URL 安全性 7 件]** symlink・共有 URL・blacklist・スキーム等
  （2026-11-21、swarm-coding R1-R6）
- [x] **[serde/後始末 5 件]** old-key alias・round-trip・busy リーク・楽観 msg
  （2026-11-21、swarm-coding R1-R6）
- [x] **[ページネーション引数露出 1 件]** directory/roots/start を API に追加
  （2026-11-21、swarm-coding R1-R6）
- [x] **[run_status 復帰 1 件]** ストリーム異常終了で Idle に戻す
  （2026-11-21、swarm-coding R1-R6）
- [x] **[compaction 状態終端化 1 件]** Compacting を Active に戻す
  （2026-11-21、swarm-coding R1-R6）
- [x] **[unwatch 整合性 1 件]** 失敗時も内部状態をクリーンアップ
  （2026-11-21、swarm-coding R1-R6）
- [x] **[subagent 深さ復元 1 件]** 永続化ラウンドトリップで深さを保持
  （2026-11-21、swarm-coding R1-R6）
- [x] **[optimistic メッセージ残存 1 件]** Home 経路の失敗時 cleanup
  （2026-11-21、swarm-coding R1-R6）
- [x] **[境界 panic 6 件]** 1文字引用符・全角空白・オーバーフロー・巨大年
  （2026-11-21、swarm-coding R1-R6）
- [x] **[client_ip XFF 1 件]** 信頼プロキシ opt-in・fail-closed
  （2026-11-21、swarm-coding R1-R6）
- [x] **[limit クランプ通知 1 件]** x-limit-clamped と CORS expose
  （2026-11-21、swarm-coding R1-R6）
- [x] **[OAuth TTL 1 件]** 放置フローを回収し期限切れを明示エラー化
  （2026-11-21、swarm-coding R1-R6）
- [x] **[plugin loader per-instance 1 件]** process-global を削除し状態を分離
  （2026-11-21、swarm-coding R1-R6）
- [x] **[MCP OAuth per-instance 1 件]** process-global を削除し状態を分離
  （2026-11-21、swarm-coding R1-R6）
- [x] **[part 冪等化 1 件]** 任意 ID 受け付けと再送重複の防止
  （2026-11-21、swarm-coding R1-R6）
- [x] **[provider キー統一 1 件]** /provider に providers エイリアスを追加
  （2026-11-21、swarm-coding R1-R6）
- [x] **[SessionRow status 1 件]** レガシー行がライフサイクル状態を保持
  （2026-11-21、swarm-coding R1-R6）
- [x] **[strict env 1 件]** opt-in で未定義参照を fail-closed 化
  （2026-11-21、swarm-coding R1-R6）
- [x] **[DELETE 冪等性 1 件]** 404 を既削除として扱う
  （2026-11-21、swarm-coding R1-R6）
- [x] **[wellknown/真値 2 件]** ブロックリスト拡張と fail-closed 統一
  （2026-11-21、swarm-coding R1-R6）
- [x] **[inline config 文書 1 件]** 相対ファイル参照の基準を明記
  （2026-11-21、swarm-coding R1-R6）
- [x] **[空モデル ID 1 件]** type 付きエラー化と明示指定も検査
  （2026-11-21、swarm-coding R1-R6）
- [x] **[provider リスト 1 件]** 明示的空配列によるクリア
  （2026-11-21、swarm-coding R1-R6）
- [x] **[error retryable/SSE 2 件]** type フォールバックと失敗伝播
  （2026-11-21、swarm-coding R1-R6）
- [x] **[--project logLevel 1 件]** 起動時設定読み込み先の是正
  （2026-11-21、swarm-coding R1-R6）
- [x] **[wellknown/tools 2 件]** 検証共有と Deny 優先の決定的変換
  （2026-11-21、swarm-coding R1-R6）
- [x] **[usage/走査順 2 件]** デコード失敗の可視化と決定的ソート
  （2026-11-21、swarm-coding R1-R6）
- [x] **[config 移行/文書 2 件]** 明示 mode 保持と設定源の網羅
  （2026-11-21、swarm-coding R1-R6）
- [x] **[MCP/Anthropic error 2 件]** フラグ復元と SSE error 昇格
  （2026-11-21、swarm-coding R1-R6）
- [x] **[LSP/一時ファイル 2 件]** close_document と RAII ガード
  （2026-11-21、swarm-coding R1-R6）
- [x] **[PTY セッション回収 1 件]** reaped フラグと async 側 prune
  （2026-11-21、swarm-coding R1-R6）
- [x] **[リソース累積 2 件]** writer_lock 回収と plugin レジストリ排水
  （2026-11-21、swarm-coding R1-R6）
- [x] **[メッセージ wire 統一 1 件]** get_message を list_messages と同一化
  （2026-11-21、swarm-coding R1-R6）
- [x] **[リソース上限 2 件]** TUI レスポンスキューと MCP ログのリング化
  （2026-11-21、swarm-coding R1-R6）
- [x] **[TUI API 契約 3 件]** compact/revert/fork の不一致を解消
  （2026-11-21、swarm-coding R1-R6）
- [x] **[ビルトイン auth fail-closed 1 件]** load_all の Err 伝播と redact
  （2026-11-21、swarm-coding R1-R6）
- [x] **[rotate_key 永続化 1 件]** persist-before-commit とロールバック
  （2026-11-21、swarm-coding R1-R6）
- [x] **[設定検証コマンド 1 件]** `config --check` 追加
  （2026-11-21、swarm-coding R1-R6）
- [x] **[shutdown キュー終端化 1 件]** プロンプト abort と再スケジュール停止
  （2026-11-21、swarm-coding R1-R6）
- [x] **[APP_VERSION_DATE 1 件]** 2026.11.21 へ同期（固定ラベル方針明記）
  （2026-11-21、swarm-coding R1-R6）
- [x] **[シグナル終了時フラッシュ 1 件]** graceful shutdown で既にカバー
  （2026-11-21、親が実コードで事実確認）
- [x] **[MCP 同期失敗警告 1 件]** ヘッダ伝播とワイヤ互換維持
  （2026-11-21、swarm-coding R1-R6）
- [x] **[高優先: plugin/session 2 件]** init 競合の可視化と sync 削除スコープ
  （2026-11-21、swarm-coding R1-R6）
- [x] **[入れ子キー/不正値警告 2 件]** ユーザー定義名のマスクと warn
  （2026-11-21、swarm-coding R1-R6）
- [x] **[設定エラー/スキーマ明記 2 件]** 値非露出と情報源の明確化
  （2026-11-21、swarm-coding R1-R6）
- [x] **[テスト信頼性 2 件]** overflow 同期と心拍の継続観測
  （2026-11-21、swarm-coding R1-R6）
- [x] **[テスト信頼性 4 件]** env 直列化・時間依存の解消
  （2026-11-21、swarm-coding R1-R6）
- [x] **[共有型 3 件]** AgentColor 正規化・diffs 既定値・PtyStatus 集約
  （2026-11-21、swarm-coding R1-R6）
- [x] **[permission 二重エンコード 1 件]** PATCH 後の CorruptData を解消
  （2026-11-21、swarm-coding R1-R6）
- [x] **[設定ロード失敗警告 1 件]** 値非依存フォールバック通知
  （2026-11-21、swarm-coding R1-R6）
- [x] **[provider 警告/frontmatter/TUI join 3 件]** 値非露出の警告とスレッド回収
  （2026-11-21、swarm-coding R1-R6）
- [x] **[plugin/設定警告 3 件]** kill フォールバックと非推奨キー警告
  （2026-11-21、swarm-coding R1-R6）
- [x] **[graceful shutdown 4 件]** シグナル・flush・設定警告 replay
  （2026-11-21、swarm-coding R1-R6）
- [x] **[移行/マスク/timeout 3 件]** バックアップ順序と形式の明記
  （2026-11-21、swarm-coding R1-R6）
- [x] **[定数整合 6 件]** 単一情報源化と SSE バックオフ文書修正
  （2026-11-21、swarm-coding R1-R6）
- [x] **[永続化/境界 4 件]** 認証整合・ログアウト・models 境界・metadata
  （2026-11-21、swarm-coding R1-R6）
- [x] **[移行 fingerprint 1 件]** 起動時一度きりの設計意図を確認・復元
  （2026-11-21、swarm-coding R1-R6）
- [x] **[完了ログ/variant キャッシュ 2 件]** request_id 明示と無効化
  （2026-11-21、swarm-coding R1-R6）
- [x] **[認証通知/設定反映 3 件]** 起動時固定と README 追随
  （2026-11-21、swarm-coding R1-R6）
- [x] **[readiness/TUI env 2 件]** 失敗 reason と RAII 復元
  （2026-11-21、swarm-coding R1-R6）
- [x] **[loader warn/redact 1 件]** 重複登録の可視化とキー正規化
  （2026-11-21、swarm-coding R1-R6）
- [x] **[observability/dogfood 12 件]** 相関 ID・構造化ログ・手順反映
  （2026-11-21、swarm-coding R1-R6）
- [x] **[共有型集約 1 件]** types 単一情報源化を既存実装として確認
  （2026-11-21、親が実コードで事実確認）
- [x] **[OpenAI UTF-8 境界 1 件]** per-chunk デコードの廃止
  （2026-11-21、swarm-coding R1-R6）
- [x] **[Markdown 表/wrap_spans 2 件]** 幅クランプの本番配線と wide char 境界
  （2026-11-21、swarm-coding R1-R6）
- [x] **[Plugin/Todo 型 2 件]** async_trait 統一・単一情報源化
  （2026-11-21、swarm-coding R1-R6）
- [x] **[MCP progress/OAuth/ratatui 3 件]** hard deadline・並行フロー・feature
  （2026-11-21、swarm-coding R1-R6）
- [x] **[stream/フック 3 件]** 切断即検知・Drop cleanup・個別 timeout
  （2026-11-21、swarm-coding R1-R6）
- [x] **[TUI 表示幅 5 件]** 全角幅計算・centered 境界・toast 省略
  （2026-11-21、swarm-coding R1-R6）
- [x] **[plugin/tool/mcp 4 件]** hook redact・userinfo 除去・npm 排水
  （2026-11-21、swarm-coding R1-R6）
- [x] **[設定階層/retryable 3 件]** .opencode 維持・schema 非公開・retry 保持
  （2026-11-21、swarm-coding R1-R6）
- [x] **[設定キャッシュ/protocol/hook 3 件]** fingerprint・正規化・coalescing
  （2026-11-21、swarm-coding R1-R6）
- [x] **[リソース/ドキュメント 7 件]** 回収・再帰上限・履歴スナップショット
  （2026-11-21、swarm-coding R1-R6）
- [x] **[storage/mcp 5 件]** metadata/cost 往復・v3 移行・権限 fail-closed
  （2026-11-21、swarm-coding R1-R6）
- [x] **[config/wire/glob 7 件]** env 配線・serde 対称化・連鎖置換
  （2026-11-21、swarm-coding R1-R6）
- [x] **[リソース境界/ドキュメント 6 件]** 8 MiB 上限・ログ ring・ADR 追随
  （2026-11-21、swarm-coding R1-R6・制限プロファイル）
- [x] **[config/API/ADR high 10 件]** マージ・再 bootstrap・境界整備
  （2026-11-21、swarm-coding R1-R6・制限プロファイル）
- [x] **[health/ping/logwarn 3 件]** 認証除外・O(1) readiness・失敗可視化
  （2026-11-20、swarm-coding R1-R6）
- [x] **[ログ/health 2 件]** 一意名と世代保持、liveness/readiness 分離
  （2026-11-20、swarm-coding R1-R6）
- [x] **[R4 残存 4 件]** stream redact・serde 集約・OAuth fail-loud・折返し
  （2026-11-20、swarm-coding R1-R6）
- [x] **[wire/秘密/レンダ high 11 件]** 互換・redaction・fail-loud
  （2026-11-20、swarm-coding R1-R6）
- [x] **[テスト品質 8 件]** 恒真・環境依存・env 後始末・start 原子的化
  （2026-11-20、swarm-coding R1-R6）
- [x] **[config/UX/並行 11 件]** コメント判定・トークンマスク・リーク解消
  （2026-11-20、swarm-coding R1-R6）
- [x] **[config/storage 永続化 3 件]** 0600 atomic・jsonc 整合・DB パス
  （2026-11-20、swarm-coding R1-R6）
- [x] **[新 discovery high 10 件]** env/500/stream/権限/plugin
  （2026-11-20、swarm-coding R1-R6）
- [x] **[CORS 分離/Renovate 2 件]** ServerState 単位化と依存グループ化
  （2026-11-20、swarm-coding R1-R6）
- [x] **[permission Always/TLS 2 件]** 動的 allow と rustls 統一
  （2026-11-20、swarm-coding R1-R6）
- [x] **[重複整理 3 件]** Bedrock/CodeMode/local-llm の完了を反映
  （2026-11-20、親が実コードで確認）
- [x] **[rotation/LazyLock/corpus 4 件]** API 提供・標準化・コーパス拡張
  （2026-11-20、swarm-coding R1-R6）
- [x] **[plugin/provider 3 件]** symlink 防御・モデル決定性・EOF 終了
  （2026-11-20、swarm-coding R1-R6）
- [x] **[CLI/session/docs 11 件]** JSON 契約・実配線・セッション保全
  （2026-11-20、swarm-coding R1-R6）
- [x] **[重複整理 18 件]** 過去ラウンドで対応済みの未着手を完了へ
  （2026-11-20、親が実コードで確認）
- [x] **[観測性/整合性 9 件]** ログ・相関 ID・retry・Runbook
  （2026-11-20、swarm-coding R1-R6）
- [x] **[Bash/Web/CI 8 件]** env 検証・上限・audit/TSRV/release ゲート
  （2026-11-20、swarm-coding R1-R6）
- [x] **[Slash クリック・ADR 整合]** ポップアップ選択と 6 文書の追随
  （2026-11-20、swarm-coding R1-R6）
- [x] **[中優先 6 件]** TUI 操作・RPC バージョン・local-llm 上限
  （2026-11-20、swarm-coding R1-R6）
- [x] **[ストリーム構造化エラー]** Retry-After 到達とエンベロープ堅牢化
  （2026-11-20、swarm-coding R1-R6）
- [x] **[provider 残存 3 件]** OAuth 期限配線・ヘッダ保持・共通サニタイズ
  （2026-11-20、swarm-coding R1-R6）
- [x] **[新観点 high 8 件]** 構造化エラー・TUI 入力・ReDoS・Retry-After
  （2026-11-20、swarm-coding R1-R6）
- [x] **[sessions.metadata 列]** スキーマ・ALTER マイグレーション・往復を追加
  （2026-11-20、swarm-coding R1-R6）
- [x] **[SessionRow 可用性]** 起動時一覧のみ破損行スキップ（2026-11-20、swarm-coding R1-R6）
- [x] **[認証・設定の残存 2 件]** 定数時間比較・起動時固定・instructions presence
  （2026-11-20、swarm-coding R1-R6）
- [x] **[中優先 6 件]** CORS/401/auth・worktree 非同期・config 読み取り専用化
  （2026-11-20、swarm-coding R1-R6）
- [x] **[R4 残存 5 件]** ストリーミング上限・summary 永続化・URL redaction
  （2026-11-20、swarm-coding R1-R6）
- [x] **[review+discovery high 11 件]** no-op・fail-open・OOM・ログ基盤を修正
  （2026-11-20、swarm-coding R1-R6）
- [x] **[認証/設定 3 件]** attach パスワード・CLI fail-open・well-known 再注入
  （2026-11-19、swarm-coding R1-R6）
- [x] **[設定/CI/ドキュメント 3 件]** PTY 追随・NO_AUTH fail-open・all-features
  （2026-11-19、swarm-coding R1-R6）
- [x] **[discovery high 3 件]** deny 最優先・OAuth 0600・deps 再検証
  （2026-11-19、swarm-coding R1-R6）
- [x] **[discovery low 3 件]** util symlink・SSE 上限・limit クランプ
  （2026-11-19、swarm-coding R1-R6）
- [x] **[discovery low 4 件]** read/ls/skill symlink・replace_all・metadata・PTY cursor
  （2026-11-19、swarm-coding R1-R6）
- [x] **[discovery medium 3 件]** Broker pending 修正・detached worktree・symlink
  （2026-11-19、swarm-coding R1-R6）
- [x] **[モデルパッチ / OpenRouter]** Update/Move 解釈とヘッダ unwrap 排除
  （2026-11-19、swarm-coding R1-R6）
- [x] **[discovery high 2 件]** UTF-8 境界 panic と apply_patch stale 破壊
  （2026-11-19、swarm-coding R1-R6）
- [x] **[L-04 一部]** load_config を cwd キャッシュへ集約（2026-11-19、swarm-coding R2）
- [x] **[M-03 一部]** orphan クレート opencode-pty を削除（2026-11-19、親が直接実施）
- [x] **[H-03 一部]** npm spec 厳密化と import 検証（2026-11-19、swarm-coding R1-R6）
- [x] **[H-13 一部]** 501 終点のポーリング除去（2026-11-19、swarm-coding R2）
- [x] **[M-55]** Bedrock ストリームの行バッファ化（2026-11-19、swarm-coding R1-R6）
- [x] **[M-11 一部]** OAuth トークン注入と discovery HTTP テスト
  （2026-11-19、swarm-coding R1-R6）
- [x] **[FK 統一 / M-11 一部]** Storage::new の FK cascade と OAuth CSRF 修正
  （2026-11-19、swarm-coding R1-R6）
- [x] **[L-16/L-18/L-19]** キュー終端化・GitWatcher 整理・LLM 切断検知
  （2026-11-19、swarm-coding R1-R6）
- [x] **[L-10〜L-17 一部]** 入力検証・デッドコード・CORS 等を修正
  （2026-11-19、swarm-coding R1-R6）
- [x] **[M-61/62/63/65/66]** TodoManager・SQLite・FileWatcher を修正
  （2026-11-19、swarm-coding R1-R6）
- [x] **[M-60/M-64/M-67]** worktree・cleanup・edit を修正
  （2026-11-19、swarm-coding R1-R6）
- [x] **[M-56〜M-59]** SSE/境界/存在判定/type フィルタを修正
  （2026-11-19、swarm-coding R1-R6）
- [x] **[H-26/H-27]** revert 経路のデータ損失を修正（2026-11-19、swarm-coding R1-R6）
- [x] **[M-11 一部]** 全 16 アダプタの SSE 行バッファ化（2026-11-19、swarm-coding R1-R6）
- [x] **[M-34 一部]** renovate.json を追加（2026-11-19、親が直接実施）
- [x] **[L-04 一部]** TUI ログをファイル出力へ切替（2026-11-19、swarm-coding R1-R6）
- [x] **[M-16 一部]** BashArity を tool 内へ移動し依存を解消
  （2026-11-19、swarm-coding R1-R6）
- [x] **[M-11 一部]** Anthropic SSE 行バッファと実 HTTP 回帰テスト
  （2026-11-19、swarm-coding R1-R6）
- [x] **[M-37 一部]** tool 側 WalkDir の spawn_blocking 化
  （2026-11-19、swarm-coding R1-R6）
- [x] **[M-20]** core Bus と全 publish 配線を削除（2026-11-19、swarm-coding R1-R6）
- [x] **[M-21]** 残存 static 4 件は現状維持（2026-11-19、swarm-coding R1-R6）
- [x] **[M-37 一部]** read_file/git status の非同期化（2026-11-19、swarm-coding R1-R6）
- [x] **[M-34 一部]** CI に all-features / unsafe lint ゲートを追加
  （2026-11-19、swarm-coding R1-R6）
- [x] **[M-37 一部]** find 系走査の spawn_blocking 化（2026-11-19、swarm-coding R1-R6）
- [x] **[L-04 一部]** http_request スパンを完成（2026-11-19、swarm-coding R1-R6）
- [x] **[P-01 一部]** /api エイリアスを追加（2026-11-19、swarm-coding R1-R6）
- [x] **[M-46]** /stream の位置づけを MAPPING.md に明記（2026-11-19、swarm-coding R1-R6）
- [x] **[L-07]** 残り 20 件の workspace 依存へ集約（2026-11-19、swarm-coding R1-R6）
- [x] **[L-14 一部]** list_messages に後方互換 pagination を追加（2026-11-19、swarm-coding R1-R6）
- [x] **[L-07]** tokio `full` を9 feature へ削減（2026-11-19、swarm-coding R1-R6）
- [x] **[L-07 一部]** 未使用 workspace 依存 11 件を削除（2026-11-19、swarm-coding R1-R6）
- [x] **[M-47]** permission pattern の明示引数化（2026-11-19、swarm-coding R1-R6）
- [x] **[M-49]** provider の未使用 retry ヘルパーを削除（2026-11-19、swarm-coding R1-R6）
- [x] **[M-50]** FreeUsageLimit の非リトライ化（2026-11-19、swarm-coding R1-R6）
- [x] **[M-48]** tool_result の ID 保持と tool_use の会話伝播
  （2026-11-19、swarm-coding R1-R6）
- [x] **[M-45 フォロー]** 残り 5 ハンドラの 501 化と CLI/TUI の整理
  （2026-11-19、swarm-coding R1-R6）
- [x] **[M-44 一部]** 復元時 total_cost を 0.0 に修正（2026-11-19、swarm-coding R1-R6）
- [x] **[M-45]** 未実装 14 ハンドラを 501 化（2026-11-19、swarm-coding R1-R6）
- [x] **[M-50 一部]** retry-after に RETRY_MAX_DELAY を適用（2026-11-19、swarm-coding R1-R6）
- [x] **[M-43]** PTY の status 遷移と child 回収（2026-11-19、swarm-coding R1-R6）
- [x] **[M-51/M-52]** キーバインド登録と bool 応答の厳密化（2026-11-19、swarm-coding R1-R6）
- [x] **[M-53]** UTF-8 境界を尊重するスライス（2026-11-19、swarm-coding R1-R6）
- [x] **[H-19]** MCP OAuth に RFC 8707 resource を追加（2026-11-19、swarm-coding R1-R6）
- [x] **[H-21]** サブセッションへ disabled_tools を継承（2026-11-19、swarm-coding R1-R6）
- [x] **[H-22/H-23]** Anthropic SSE を状態付きパーサへ変更（2026-11-19、swarm-coding R1-R6）
- [x] **[H-25]** LSP を Content-Length フレーミングへ変更（2026-11-19、swarm-coding R1-R6）
- [x] **[H-16]** NetworkErrorWithSource をリトライ判定へ追加（2026-11-19、swarm-coding R1-R6）
- [x] **[H-17]** env 展開を JSON 文字列として安全に挿入（2026-11-19、swarm-coding R1-R6）
- [x] **[H-18]** MCP initialized を notification 送信へ変更（2026-11-19、swarm-coding R1-R6）
- [x] **[H-20]** FileSystemImpl にパス検証を追加（2026-11-19、swarm-coding R1-R6）
- [x] **[H-15]** multiedit に権限確認（external_directory/edit/file_time_assert/
  with_file_lock）を追加（2026-11-19、swarm-coding R1-R6）
- [x] **[M-54]** apply_patch Move の移送先検証を追加（2026-11-19、swarm-coding R1-R6）
- [x] **[H-24]** WebFetch の SSRF 対策（IP 範囲・DNS 解決・リダイレクト再検証）
  （2026-11-19、swarm-coding R1-R6）
- [x] `todo.md` をプロジェクト内へ配置（2026-11-17）
- [x] プロジェクト全体クロスレビュー 5 回＋第 6 回統合（2026-11-17）
- [x] 残タスク・機能追加案の調査 5 回＋第 6 回重複吸収（2026-11-17）
- [x] **[L-12]** read ツールの `limit=0` 時に「0 lines read」を返すよう修正（2026-11-17）
- [x] **[M-07]** Bedrock 署名の HeaderValue パースを `map_err(...)?` でエラー伝播に修正（2026-11-17）
- [x] **[M-28]** `LineTrimmedReplacer` の範囲外インデックスを早期 return で回避（2026-11-17）
- [x] **[M-29]** `apply_patch` の行番号オーバーフローを `InvalidArguments` としてエラー化（2026-11-17）
- [x] **[M-30]** メッセージ順序に `rowid ASC` タイブレークを追加しキューと統一（2026-11-17）
- [x] **[M-31]** ID 生成を単一 Mutex + 12bit カウンタに変更し timestamp 破損を防止（2026-11-17）
- [x] **[M-32]** README のバイナリ名を `opencoderust` に修正（2026-11-17）
- [x] **[H-12]** 認証トークンのログ出力をマスク（先头4文字＋長さ）に変更（2026-11-17）
- [x] **[M-24]** 検索処理の WalkDir / ファイル読み取りエラーを伝播（2026-11-17）
- [x] **[M-26]** auth.json 由来の環境変数書き換えにキー検証を追加（2026-11-17）
- [x] **[M-25]** TUI 許可応答の送信失敗をトーストで通知（2026-11-18）
- [x] **[M-14]** サーバ起動時の認証警告を実態（ランダム Bearer / NO_AUTH）に修正（2026-11-18）
- [x] **[L-10]** POST /log の service/message/extra をサニタイズ（2026-11-18）
- [x] **[L-06]** GET/PATCH /config の provider api_key をマスク（2026-11-18）
- [x] **[L-13]** RegExp lastIndex を i64 で保持し負数を JS と同じく保持（2026-11-18）
- [x] **[L-05]** 全クレートへ `[lints] workspace = true` を継承（2026-11-18、lints-worker）
- [x] **[L-11]** レガシー設定マイグレーションで `.bak` 退避を追加（2026-11-18、migration-worker）
- [x] **[M-21/P0]** CONFIG_STATE を ServerState.config へ移行（2026-11-18、state-worker）
- [x] **[M-35]** file_index 検索を Top-K ヒープへ（2026-11-18、index-worker）
- [x] **[M-36]** watch debounce を leading-edge 合体で実装（2026-11-18、watch-worker）
- [x] **[M-21/P0-②]** TUI キュー群を ServerState フィールドへ移行（2026-11-18、queue-worker）
- [x] **[M-27]** MCP `read_resource` に catalog timeout を適用（2026-11-18、mcp-timeout-worker）
- [x] **[L-04 一部]** `build_filter(level)` で logLevel を反映（2026-11-18、logging-worker）
- [x] **[H-09]** LSP の実 timeout・pending 削除・子プロセス回収を実装（2026-11-18、lsp-worker）
- [x] **[H-06]** LLM リトライ上限と 300s ストリーム timeout を適用（2026-11-18、llm-timeout-worker）
- [x] **[M-22]** ALIGNMENT を 974 件／36.27% へ更新（2026-11-18、docs-worker）
- [x] **[H-05]** prompt タスクの AbortHandle 登録と cancel/Idle 配線（2026-11-18、abort-worker）
- [x] **[H-10 一部]** マイグレーションを単一トランザクション化＋metadata 判定を PRAGMA 化（2026-11-18、storage-worker）
- [x] **[M-10]** local-llm サブプロセスを async 化＋timeout/kill（2026-11-18、local-llm-worker）
- [x] **[H-02]** パス判定を canonicalize + コンポーネント比較へ変更（2026-11-18、path-worker）
- [x] **[M-13]** 動的実行検出時は常に承認要求へフォールバック（2026-11-18、bash-worker）
- [x] **[M-04 一部]** CommandError で source チェーン保持（2026-11-18、command-error-worker）
- [x] **[H-07]** マイグレーションに PRAGMA user_version を記録（2026-11-18、migration-version-worker）
- [x] **[M-12]** 未信頼ツール結果を変換点で system-reminder ラップ（2026-11-18、prompt-wrap-worker）
- [x] **[M-09]** opencode.jsonc の認証キーを env 参照へ（2026-11-18、config-key-worker）
- [x] **[H-14]** 認証情報のエラーを try_* API と状態アクセサで明示
  （2026-11-18、auth-error-worker）
- [x] **[M-19]** compaction 永続化失敗を伝播、TodoManager は warn 明記
  （2026-11-18、persist-worker）
- [x] **[M-06]** /experimental/* 4  endpoint を 501 化
  （2026-11-18、placeholder-worker + 親）
- [x] **[H-04 一部]** npx 依存 2 件を Exact 固定（2026-11-18、mcp-pin-worker）
- [x] **[M-18]** SessionOps の静的ディスパッチ意図を明記（2026-11-18、sessionops-worker）
- [x] **[M-33]** ADR の date と TERMUX_BUILD verified を OKF 準拠へ（2026-11-18、okf-worker）
- [x] **[M-08]** 未知キーと未定義 env を警告化（値は非記録）（2026-11-18、config-key2-worker）
- [x] **[M-23]** request/session id の構造化スパンを導入（2026-11-18、span-worker）
- [x] **[H-08]** plugin subprocess の JoinHandle abort とロック timeout（2026-11-18、plugin-lock-worker）
- [x] **[M-01]** fail-open 因果は否定、root とテストで明記（2026-11-18、permission-worker）
- [x] **[M-15 一部]** CI locked 明示＋workspace 集約 6 件（2026-11-18、deps-worker）
- [x] **[H-14]** 認証永続化失敗を HTTP 500/400 へ反映（2026-11-18、auth-wire-worker）
- [x] **[M-34 一部]** workspace lints に unsafe_code = deny（2026-11-18、unsafe-lint-worker）
- [x] **[M-21 一部]** SESSION_RUN_STATUS / PROMPT_LOCKS を state 化（2026-11-18、static-migrate-worker）
- [x] **[M-11 一部]** database.rs に rollback/commit/分離テスト追加（2026-11-18、db-test-worker）
- [x] **[H-07]** Storage::migrate を schema.rs の ALL_MIGRATIONS へ統一（2026-11-18、storage-path-worker）
- [x] **[H-11]** promote 失敗時 failed 化と assistant へ queue_id 付与（2026-11-18、queue-idem-worker）
- [x] **[M-33]** ADR の status/generated と TERMUX_BUILD title を OKF 準拠化
  （2026-11-18、okf2-worker）
- [x] **[H-10]** replace_for_session で delete+create を原子化＋server.rs へ配線
  （2026-11-18、atomic-helper-worker + 親）
- [x] **[M-38]** SSE 切断を tx.closed() で検知し早期停止
  （2026-11-18、stream-cancel-worker）
- [x] **[M-11 一部]** mcp_oauth.rs に 14 テスト追加（2026-11-18、oauth-test-worker）
- [x] **[M-37]** grep_tool の走査を spawn_blocking へ（2026-11-18、grep-blocking-worker）
- [x] **[L-01]** Event Bus のコールバックをロック解放後に実行（2026-11-18、eventbus-worker）
- [x] **[L-02]** MCP list_changed の非対称を MAPPING.md へ明記
  （2026-11-18、listchanged-worker + 親）
- [x] **[M-15]** 7 クレートの version 等を workspace 継承へ（2026-11-18、workspace-version-worker）
- [x] **[L-04]** init_tracing を CLI へ配線し logLevel を実効化（2026-11-18、tracing-wire-worker）
- [x] **[L-03]** 未配線 dead code 約 400 行と抑制属性を削除（2026-11-18、deadcode-worker）
- [x] **[H-07]** migrate_pool 切り出しで 2 経路を完全統一（2026-11-18、migrate-unify-worker）
- [x] **[M-11 一部]** server/oauth.rs に 7 テスト追加（2026-11-18、oauth2-test-worker）
- [x] **[L-08]** types/core にクレートドキュメントと主要 pub mod の doc（2026-11-18、apidoc-worker）
- [x] **[M-11 一部]** server/pty.rs に 6 テスト追加（2026-11-18、pty-test-worker）
- [x] **[M-11 一部]** mcp/oauth.rs に 8 テスト追加（2026-11-18、mcp-oauth-test-worker）
- [x] **[L-08 第2段]** 残り 12 クレートの lib.rs に //!（2026-11-18、apidoc2-worker）
- [x] **[M-11 一部]** provider models/bootstrap に 11 テスト（2026-11-18、provider-test-worker）
- [x] **[M-04]** 公開 3 メソッドを Result<_, CommandError> 化（2026-11-18、command-api-worker）
- [x] **[L-08 第3段]** missing_docs 276 件を 0 件へ（2026-11-18、apidoc3-worker）
- [x] **[L-09]** 未実装 LiteRT を登録せず警告（2026-11-18、litert-worker）
- [x] **[M-16 一部]** 未使用の SessionID の sqlx derive を削除（2026-11-18、sqlx-derive-worker）
- [x] **[M-11 一部]** watcher に debounce 対照テスト 2 件（2026-11-18、watcher-test-worker）
- [x] **[M-11 一部]** codemode/tools.rs に 4 テスト（2026-11-18、codemode-test-worker）
- [x] **[L-14]** stream_message の冗長な全履歴 clone を削除（2026-11-18、routes-io-worker）
- [x] **[M-11 一部]** mcp/protocol.rs に 17 テスト＋camelCase 修正
  （2026-11-18、mcp-protocol-test-worker + 親）
- [x] **[M-11 一部]** plugin/subprocess/protocol.rs に 8 テスト
  （2026-11-18、plugin-protocol-test-worker）
- [x] **[M-11 一部]** tui/context/keybind.rs に 17 テスト（2026-11-18、keybind-test-worker）
- [x] **[M-11 一部]** tui/command.rs に 10 テスト（2026-11-18、tui-command-test-worker）
- [x] **[M-11 一部]** agent/message.rs に 7 テスト（2026-11-18、agent-message-test-worker）
- [x] **[M-11 一部]** tui/event.rs に 12 テスト（2026-11-18、event-test-worker）
- [x] **[M-17 一部]** 7 モジュールを pub(crate) 化（2026-11-18、pubmod-worker）
- [x] **[M-11 一部]** tui/session_context.rs に 11 テスト（2026-11-18、session-ctx-test-worker）
- [x] **[M-04 一部]** source 付きエラーバリアントを追加（2026-11-18、error-source-worker）
- [x] **[M-21]** PROJECT_METADATA を ServerState へ移行（2026-11-18、project-meta-worker）
- [x] **[M-11 一部]** storage/schema.rs に 7 テスト（2026-11-18、schema-test-worker）
- [x] **[M-11 一部]** mcp/tool.rs に 8 テスト（2026-11-18、mcp-tool-test-worker）
- [x] **[P-03]** 未配線設定フィールドを MAPPING.md へ明記（2026-11-18、p03-worker）
- [x] **[P-04]** interleaved の no-op 関数と呼び出しを削除（2026-11-18、p04-worker）
- [x] **[M-11 一部]** provider/tools.rs に 17 テスト（2026-11-18、provider-tools-test-worker）
- [x] **[P-05]** protocol Auto の実挙動を明記＋回帰テスト（2026-11-18、p05-worker）
- [x] **[P-08]** ADR-0006 の参照と事実関係を修正（2026-11-18、p08-worker）
- [x] **[M-11 一部]** util/logging.rs に build_filter の 3 テスト（2026-11-18、logging-test-worker）
- [x] **[P-06]** timezone 追加と他キーの未対応を明記（2026-11-18、p06-worker）
- [x] **[L-01 一部]** core/bus.rs に 8 テスト（L-01 の中核も検証）（2026-11-18、bus-test-worker）
- [x] **[M-11 一部]** plugin/subprocess/mod.rs に 2 テスト（2026-11-18、plugin-subproc-test-worker）
- [x] **[M-11 一部]** opencode-types 4 ファイルに 16 テスト（2026-11-18、types-data-test-worker）
- [x] **[M-11 一部]** plugin/subprocess/auth.rs に 10 テスト（2026-11-18、plugin-auth-test-worker）
- [x] **[M-11 一部]** tool/edit/mod.rs に 7 テスト（2026-11-18、edit-test-worker）
- [x] **[M-11 一部]** provider/message.rs に 14 テスト（2026-11-18、provider-message-test-worker）
- [x] **[M-11 一部]** plugin/subprocess/runtime.rs に 6 テスト（2026-11-18、runtime-test-worker）
- [x] **[M-21]** TODO_MANAGER / PTY_MANAGER を ServerState へ移行（2026-11-18、managers-state-worker）
- [x] **[M-11 一部]** provider/google.rs に 8 テスト（2026-11-18、google-test-worker）
- [x] **[M-11 一部]** provider/mistral.rs・deepseek.rs に 12 テスト（2026-11-18、mistral-deepseek-test-worker）
- [x] **[M-11 一部]** provider/azure.rs (10)・groq.rs (6)・xai.rs (7) にテスト（2026-11-18）
- [x] **[M-11 一部]** provider/together.rs (6)・perplexity.rs (7)・cerebras.rs (6)（2026-11-18）
- [x] **[M-11 一部]** provider/cohere.rs (8)・deepinfra.rs (8)・openrouter.rs (10)
  （2026-11-18、swarm-coding R1-R6）
- [x] **[M-11 一部]** TUI router(11)・branding(4)・state(3)・slash(13)・hooks(14)
  （2026-11-18、swarm-coding R1-R6）
- [x] **[M-11 一部]** TUI router Default 修正(1)・terminal(4)・todo_item/tool_call(24)
  （2026-11-18、swarm-coding R1-R6）
- [x] **[M-11 一部]** TUI border(8)・markdown parser(9)・status(3)・help(8)・alert(12)
  （2026-11-18、swarm-coding R1-R6）
- [x] **[M-11 一部]** TUI confirm(13)・session_rename(20)・tag(28)・session_text(9)
  （2026-11-18、swarm-coding R1-R6）
- [x] **[M-11 一部]** TUI fork(18)・prompt_stash(27)・code_block(13)・command_palette(30)
  （2026-11-18、swarm-coding R1-R6）
- [x] **[M-11 一部]** TUI session_list(37)・model_select(32)・theme_list(30)・agent_select(21)
  （2026-11-18、swarm-coding R1-R6）
- [x] **[M-11 一部]** TUI session_export(22)・timeline(19)・skill_list(27)・subagent(22)
  （2026-11-18、swarm-coding R1-R6）
- [x] **[M-11 一部]** TUI mcp(28)・provider(24)・permission(20)
  （2026-11-18、swarm-coding R1-R6）
- [x] **[M-11 一部]** TUI dialog(6)・message(12)・home(9)・markdown renderer(12)
  （2026-11-18、swarm-coding R1-R6）
- [x] **[M-11 一部]** TUI api(13)・context/app_context(14)・clipboard(7)
  （2026-11-18、swarm-coding R1-R6）
- [x] **[M-02 一部]** list_messages の snake_case 契約を双方向で固定
  （2026-11-19、swarm-coding R1-R6）
- [x] **[M-04 一部]** tool 12 ファイル 33 箇所を execution_with_source へ置換
  （2026-11-19、swarm-coding R1-R6）
- [x] **[M-04 一部]** provider 20 ファイル 62 箇所を api/network_with_source へ置換
  （2026-11-19、swarm-coding R1-R6）
- [x] **[config API 秘密マスキング]** GET/PATCH 応答の全設定をマスク
  （2026-11-28、swarm-coding R1-R6）
  - provider/providers 限定を廃止し Value 全体へ is_secret_key 再帰マスク。
    env / environment / headers は任意キー・大文字・入れ子配列まで値ベースでマスク。
    secretKey / authToken / passphrase 等の別名もキー集合へ追加。
  - 検証: `cargo test -p opencode-server config_for_response`（3 passed, exit 0）
- [x] **[レガシー移行バックアップ権限]** config.bak を Unix で 0600 に固定
  （2026-11-28、swarm-coding R1-R6）
  - fs::copy 直後に set_permissions(0o600)、失敗時は best-effort で削除して移行中止。
    0644 の元ファイルからの回帰テストを追加。
  - 検証: `cargo test -p opencode-config legacy_toml_migration`（4 passed, exit 0）
- [x] **[依存整理]** lazy_static の workspace.dependencies 削除
  （2026-11-28、親が直接）
  - Cargo.lock 不変、`cargo check --workspace --all-targets --locked` 警告 0 件。
- [x] **[ADR-0009 / MAPPING 整合]** API 互換性方針を記録
  （2026-11-28、swarm-coding R1-R6）
  - 既存ルート維持 + /api nest、501/404 の区別、上流 126 パス external_required、
    ローカル 109 件は非同一指標。MAPPING の stale 行番号・型表記を修正。
  - 検証: markdownlint 0 issues / OKF validator all passed。
- [x] **[M-11 / OAuth resource 永続化]** RFC8707 resource を再起動後も保持
  （2026-11-28、swarm-coding R1-R6）
  - AuthEntry に後方互換の resource を追加し、永続化成功後にメモリ反映、
    復元は書き込みロック内で再確認（R4 の競合指摘を R5 で修正）。
  - 検証: `cargo test -p opencode-mcp oauth::tests`（25 passed, exit 0）
- [x] **[M-11 / azure 実 HTTP ハーネス]** try_unfold 実経路をループバックで検証
  （2026-11-28、swarm-coding R1-R6）
  - 分段行・マルチバイト境界・終端 flush の3ケース。NO_PROXY ガードと
    ヘッダ完全読み取りを追加（R4 指摘を R5 で修正）。
  - 検証: `cargo test -p opencode-provider azure_stream`（3 passed, exit 0）
- [x] **[L-04 / observability]** /log extra 構造化と相関ログを追加
  （2026-11-28、swarm-coding R1-R6）
  - 秘密マスク・制御文字除去・4096 上限を維持しつつ extra を構造化。
    prompt/stream に session_id / request_id のみの開始・完了・切断ログ。
  - 検証: `cargo test -p opencode-server log_observability_tests`（4 passed, exit 0）
- [x] **[P-02 / 境界テスト]** 501 と未登録サブパス 404 を実ルータで固定
  （2026-11-28、swarm-coding R1-R6）
  - 検証: `cargo test -p opencode-server api_alias_tests`（10 passed, exit 0）
- [x] **[依存整理]** opencode-watcher の serde_json を dev-dependencies へ移動
  （2026-11-28、親が直接）
  - テストモジュールのみの使用で、通常ビルドの unused warning を解消。
    Cargo.lock 不変。
- [x] **[CLI default_agent 回帰]** 引列パース経由のテストを追加
  （2026-11-28、swarm-coding R1-R6）
  - `--agent` 未指定 / 明示 / 空白 / 未知名、config 未知名 / 空白の各ケースを
    Run 経由で固定。TUI は `OPENCODE_TUI_AGENT` 抽出のみを別テストで検証。
  - 検証: `cargo test -p opencode-cli resolve_run_agent_name`（18 passed, exit 0）
- [x] **[ADR-0010]** プラグイン信頼モデルを記録（2026-11-28、swarm-coding R1-R6）
  - 信頼主体・境界ごとの検証責任・例外手続きと残課題（lockfile、許可リスト、
    auth.fetch、`$`、Deno `--allow-all`）を明記。docs/README.md の索引にも接続。
  - 検証: markdownlint 0 issues / OKF validator all passed。
- [x] **[テスト信頼性]** MCP auth store の env 競合フレークを修正
  （2026-11-28、親が直接）
  - auth.rs / oauth.rs のテストで共有 Mutex を保持し、process-global な
    `OPENCODE_MCP_AUTH_FILE` の操作を直列化。
  - 検証: `cargo test -p opencode-mcp` を並列で2回連続実行し 128 passed。
- [x] **[規約整合]** AGENTS.md の検証コマンドを README/CI 正本へ一致
  （2026-11-28、親が直接）
  - check → test → clippy → release build の4コマンド・順序・文字列を完全一致。
- [x] **[parity ギャップ優先度]** G-01〜G-12 の暫定表を記録
  （2026-11-28、swarm-coding R1-R6）
  - `docs/parity-gap-priorities.md` に (a) 確認済み / (b) 未確認 / (c) 次の
    アクションを分離。F-23b は調査レポート上の項目で todo タスクではない旨を明記。
    voice (G-07) は合意待ち、npm/上流 checkout は external_required。
  - 検証: markdownlint 0 issues / OKF validator all passed。
- [x] **[CLI custom agent 回帰]** config 定義エージェントを default に設定
  （2026-11-28、swarm-coding R1-R6）
  - ヘルパへ config.agent を注入し、カスタム名が解決されることと未定義名が
    build へフォールバックすることを固定（false green 対照）。
  - 検証: `cargo test -p opencode-cli resolve_run_agent_name`（20 passed, exit 0）

## メモ

- 2026-11-28 swarm-coding イテレーション10: R2 3件 → R4 1件 → R5 親が
  Runtime Proof で4指摘を修正 → R6 検証。採用: env fallback を未登録 provider
  のみへ限定（ollama 設定下でも他 provider を補う）、501 テスト名を自己整合性へ
  変更、USER_GUIDE のリンクと OKF 時刻を改訂、docs/opencode-cli.md の
  YAML description を引用符で囲みパース失敗を解消。
  基本採用: ollama の OpenAI-compatible 登録、generate spec の 501 フラグ、
  USER_GUIDE / CLI リファレンスの現状整合。tracing 捕捉テスト
  `sync_failure_warn_is_fixed_without_error_value_or_path` が並列実行で1回だけ
  red になるフレークを観測（単独・全体再実行は green、既知の subscriber 競合）。
- 2026-11-28 テスト信頼性: TUI clipboard の `write_with_command` テストが
  `/bin/true` / `/bin/false` の即終了で Broken pipe フレークを起こしていた。
  stdin を消費する `/bin/sh -c 'cat >/dev/null'` 系へ変更し、2 回連続
  `cargo test -p opencode-tui`（995 passed）で green を確認。
- 2026-11-28 swarm-coding イテレーション9: R2 3件 → R4 1件 → R5 親が
  Runtime Proof で batch テストの未 import を修正 → R6 検証。採用: PATCH
  永続化失敗の `persisted: false`、MCP ログの固定文言化、batch 状態更新失敗
  の固定 warn。README にも再起動時の永続化失敗の影響を追記。
- 2026-11-28 swarm-coding イテレーション8: R2 3件 → R4 1件 → R5 親が
  Runtime Proof で clippy の too_many_arguments を理由付き allow で解消し、
  symlink ファイルの検索扱いと ADR-0008 の合計値も修正 → R6 検証。
  採用: 検索の symlink/サイズガード、git diff 失敗伝播、ADR-0008 文書整理。
  残存: 8 MiB 超ファイル1件で find_text 全体が 400 になる可用性トレードオフ、
  MAX_SCAN_DEPTH=128 の深いツリー除外（いずれも仕様明記済み）。
- 2026-11-28 swarm-coding イテレーション7: R2 2件 → R4 1件 → R5 親が
  Runtime Proof で上位3指摘を修正 → R6 検証。採用: /log message の redact、
  起動時キュー破損の tolerant 化、redaction の語数上限撤廃と既知フィールド
  境界／末尾結果語解除。残存（R4 指摘のうち設計判断/低優先）:
  `enqueue_with_raw_metadata` が `#[doc(hidden)] pub` で本番から呼べる
  (`repository.rs:1148-1173`)、mark_as_failed 失敗時に当該セッションが
  起動ごとに詰まる (`repository.rs:1250-1255`)、破損 warn の二重発行、
  resume テストの破損 ID assert が空振り、`routes.rs:11725-11739` の
  2 秒ポーリングが再スケジュール最大 31 秒と矛盾する可能性。
- 2026-11-28 swarm-coding イテレーション6: R2 3件 → R4 1件 → R5 親が
  Runtime Proof で採用/却下 → R6 検証。採用: Anthropic モックの明示失敗化、
  CLI 案内文の BIN_NAME 統一（env! 化とサブコマンド走査拡張）。
  却下: server の lsp feature 追加は `LspClientRegistry` 未配線で false green
  のため差し戻し、設計判断待ちとして未着手へ戻した。
- 2026-11-28 swarm review+discovery（6観点・R6 集約）: 47 件の指摘を重複
  排除のうえ 高4 / 中15 / 低7 を `## 未着手` へ追記。却下・保留:
  CI @v1 と ADR-0008 文書群は同一根拠を統合。ワイルドカード bind 時の
  state URL（`server.rs:2513-2522`、likely）、google/openrouter の env
  fallback（speculative）、compaction の 3 書き込み非アトミック
  (`compaction.rs:488-491, 581-614`、likely)、git status の UTF-8 バイト
  スライス (`routes.rs:5706-5711`、likely)、summary.rs:437 の update_message
  握り潰し (likely)、カバレッジ計測コマンドの固定化 (likely) は設計判断
  または追加計測が必要なため候補として残す。
- 2026-11-28 swarm-coding イテレーション2: R2 3件 → R4 2件 → R5 親が Runtime Proof
  で採用指摘を修正 → R6 検証。採用: resource 永続化順序、restore のロック内再確認、
  書式制御文字キーのマスク回避、秘密キー配下 object/array の再帰マスク、extra の
  全ノード計上と最終丸め、501 の experimental 固有文言、NO_PROXY ガード、
  ヘッダ完全読み取り。却下/残存: 50ms sleep のチャンク分割は決定的でない、
  request_id の系列差、早期 return の完了ログ欠落。MCP auth store の env 競合
  フレークはイテレーション3で根本修正（共有ロック）済み。
- 2026-11-28 swarm-coding イテレーション3: R2 2件 → R4 1件 → R5 親がRuntime Proof
  で採用 → R6 検証。採用: AGENTS.md の検証コマンドを README/CI の4コマンドへ
  完全一致、CLI ヘルパを Run 経路へ限定し TUI は別テストで抽出のみ検証、
  auth.rs / oauth.rs のテスト環境変数を共有ロックで直列化。
  ヘルパがビルトインのみだった残存はイテレーション4で解消。
- 2026-11-28 swarm-coding イテレーション4: R2 2件 → R4 1件 → R5 親がRuntime Proof
  で採用 → R6 検証。採用: OKF type を Table から Reference へ修正（validator の
  許容値に合わせる）、F-23b が調査レポート上の項目であることを明記、
  docs/README.md に Analysis 導線を追加。TUI clipboard の Broken pipe フレークは
  今回変更と無関係な baseline として分離し、修正しない。

- 2026-11-28 swarm-coding イテレーション1: R1 6観点 → R2 2件 + R3 1件 →
  R4 3件 → R5 親が採用指摘を修正 → R6 検証。R4 の参照行ずれ（501/404、
  テスト、fallback）、is_secret_key 別名漏れ、config.bak 失敗時残存、
  任意キーマップの大文字/配列/入れ子を親が Runtime Proof で確認して採用。
  非 Unix の ACL と symlink シナリオは残存として記録。

- 2026-11-24 Object 文言/Unicode: 4 関数の型エラー文言を
  "expects a data object (including Error), array, or string." へ統一。
  マルチバイトテストは JS の \\u エスケープで直接リテラルを回避し
  chars() 単位を検証。R4 の low（Error 型の列挙漏れ）を親が直接修正。
- 2026-11-24 タイトル warn 実経路テスト: chat() が Err を返す
  FailingProvider を prompt.rs に追加し、generate_session_title_llm の
  Err 分岐（fallback、warn 1回、固定文言、全フィールド非露出）を直接検証。
  R4 指摘なし。
- 2026-11-24 WarnVisitor: summary.rs / prompt.rs の WarnVisitor に
  all_values を追加し全フィールド値を退避。should_panic 回帰で構造化
  error フィールドの漏洩が検出されることを直接検証。親が clippy
  type_complexity を型エイリアスで修正。R4 指摘なし。
- 2026-11-24 タイトル生成エラー: summary.rs の .ok()? を match 化し
  失敗時に固定 warn（event="title_generation_failed"）。子が申告した
  prompt.rs のエラー本文ログも親が直接修正。R4 が prompt.rs 側の実失敗
  テスト不在と WarnVisitor の構造化 error フィールド破棄（偽陽性）を
  medium で指摘、残存 triage として最大2回で停止。
- 2026-11-24 CLI パス露出: read_document_file ヘルパを追加し 3 箇所の
  read_to_string エラーを固定文言 "Failed to read document file" へ。
  4617 の remove_dir_all エラーは別機能で未修正（子が事実申告）。R4 が
  /tmp ハードコードを指摘、親が std::env::temp_dir() へ修正。残存 low
  （3 呼び出しサイトの静的ガード欠落）は記録のみ。
- 2026-11-24 ls 走査エラー: filter_map(|e| e.ok()) を廃止し Err を数えて
  走査完了後に固定 warn（件数のみ、パス・ファイル名・本文非露出）を1回。
  注入テスト2件、R4 指摘なし。
- 2026-11-24 well-known poison: lock_cache ヘルパで PoisonError::into_inner
  による回復＋固定文言 warn。親が clear_poison の不安定 API 誤用を修正し、
  warn は回復のたび（poison フラグは残り得る）。R4 が clear_cache の
  poison 回復漏れとテストの並列順序依存を指摘、親が lock_cache 経由化と
  直接ロックの poison 許容化で修正。並列実行も green を確認。
- 2026-11-24 cross-skill 集約（swarm328、2 担当・5 件、観点: エラー伝播 /
  コレクション境界）: medium 2 件（CLI file URI エラー固定化、Object 静的
  メソッドの Array/String 受付統一）を coding、残り 5 件を triage。
  親が子のテストバグ（区切り文字、raw string 行末バックスラッシュ、
  マルチバイト直接リテラル）を直接修正。R4 の残存 4 件はテスト品質・
  文言のため記録のみ。
- 2026-11-24 wellknown 内部マージ: 各エントリの cached/fetched Config も
  merge 直前に正規化し、複数エントリの permissions がキー単位で集約される
  ように。回帰1件（キャッシュヒット経路、実 fetch 未検証）。R4 が 5 件
  （既存 debug URL 露出、fetched 分岐テスト未検証、キャッシュの暗黙契約、
  非露出テスト欠落、HashMap 順の非決定性）を指摘したが、本次差分外／
  テスト品質のため残存記録として停止。
- 2026-11-24 wellknown permissions: load_all_with_remote で wellknown も
  事前正規化するよう修正。R4 が本番呼び出し site のテスト未カバーを medium
  で指摘、R2 が merge_wellknown_layer ヘルパへ集約し本番とテストの双方から
  呼ぶ形へ。残存 low（wellknown.rs 内部の複数エンドポイント集約では
  permissions が丸ごと置換される）は triage。最大2回で停止。
- 2026-11-24 agent 名正規化: resolve_run_agent_name に registry を追加し
  cli_agent も trim、空値は未設定として config へ委ね、config 未知名は
  build へ graceful fallback（server と揃う）。明示 --agent の未知名は
  CLIARG-05 でエラー維持。R4 が明示空文字の非対称を medium で指摘、
  親が直接修正＋回帰追加。残存 low（attach/TUI の CLIARG-05 範囲、
  共有ヘルパのドリフトリスク）は triage。
- 2026-11-24 TUI default_agent: apply_ui_config に config.default_agent を
  反映（trim 非空なら set_agent）。env OPENCODE_TUI_AGENT は app.rs 側で
  後に set_agent されるため明示指定が優先される順序は不変。回帰4件。
  R4 指摘なし。
- 2026-11-24 default_agent: CLI の --agent を Option 化し "build" 強制渡しを
  停止。ローカル run に --agent > config.default_agent > build の解決を追加、
  TUI 起動は未指定時に OPENCODE_TUI_AGENT を remove_var（R4）して既定 build を
  保証。TUI 側には config.default_agent を読む経路が無く未対応（子が申告、
  R4 も指摘、triage 済み）。R4 の trim 正規化不一致・統合テスト不足も triage。
- 2026-11-24 レイヤ間 permissions: normalize_permissions_field を抽出し各
  レイヤ merge 直前に呼ぶ（permissions→permission の事前正規化）。上位
  レイヤのルールが permission の DeepMerge でキー単位に勝つ。回帰4件。
  R4 が ENV_LOCK の並列分離不足を medium で指摘、親が load_all を呼ぶ
  全回帰テストへロックを追加。残存 low（wellknown レイヤ未正規化）は
  既存挙動の可能性があるため triage。
- 2026-11-24 permissions Names: スキーマ doc の「permission names」に従い
  各値を Allow ルールのキーへ変換。単独 allow/deny/ask のみ "*" グローバル
  行動の後方互換を維持。R4 が空文字混入で global action 判定が壊れる low を
  指摘、親が実効要素数で判定するよう直接修正＋回帰追加。
- 2026-11-24 permissions 配線: resolve_permissions_rules を追加し top-level
  permissions を config.permission へ変換（明示 permission 優先、入力専用化）。
  R4 が high（同一 action の複数ルールが後勝ちで deny を失う権限バイパス）を
  指摘、R2 が Object へのマージ（具体パス保持、"*" キー昇格）で修正。
  親が edition 2021 let-chain と既存テストの新契約を直接修正。残存 medium
  （Names 形式の実効性、レイヤ間破棄）と low（テスト範囲）は triage。
- 2026-11-24 formatter 未配線: MAPPING.md の未配線節へ明記。R4 が 5 件
  （runtime 消費 0 件の表現、verified.at 鮮度、DeepMerge 行番号、
  HashMap キー型、enum 行レンジ）を指摘、親が出典 4 件を直接修正。
  verified.at は受け入れ条件「不変」を優先し現状維持。
- 2026-11-24 レガシー MCP disabled: McpServer に disabled を追加し legacy
  deserialize 直後に enabled=!disabled 正規化（V2 と同解釈、明示 enabled 優先）。
  R4 が設定値を含む serde エラー漏れを指摘したため親が固定文言化。残存 low
  （マージ往復テスト、enabled/disabled の矛盾組）は記録のみ。子が read-only
  grep を1回実行（書き込みなし）。
- 2026-11-24 cross-skill 集約（swarm314、2 担当・5 件、観点: 設定マッピング /
  状態遷移）: state から OAuth callback 失敗時の Pending 残存（medium）を
  coding、configmap 4 件＋R4 残存 1 件を triage。R4 が並行 callback の
  Authorized 上書きなど 4 件を指摘、親が上書きガードを直接修正し残存記録。
  最大2回で停止。
- 2026-11-24 MCP origin TOCTOU: add_server_with_origin の origin 判定と
  insert を単一 servers.write + Entry API で原子的に実行。Disk 由来保持、
  config/enabled 上書き、disk_server_names 条件は不変。並行 disk/CRUD 追加
  テスト 100 反復。R4 指摘なし。
- 2026-11-24 replied イベント: forward_server_event に permission.replied /
  question.replied（＋親が question.rejected も追加）分岐を追加し requestID から
  共有集合を forget。空 requestID ガード・rejected テスト・二重 forget テストを
  親が R4 指摘で直接追加。R2→R4→親修正の2回で停止。
- 2026-11-24 MCP OAuth redact: OAuthFailed/RuntimeError の生 message を捨て
  固定文言 BadRequest へ、warn も固定イベント名のみ（disk-sync 失敗と同方針）。
  ServerNotFound/OAuthNotSupported の server 名エコーと OAuthInProgress は不変。
  R4 が回帰テストの IntoResponse 実経路不足を指摘したが、wire 露出防止という
  目的は達成のため残存記録のみ。
- 2026-11-24 send_message ロック: セッション単位 prompt_locks を sessions.lock
  より前に取得するよう変更（stream_message / prompt タスクと取得順を統一、
  逆順取得箇所なし）。回帰2件（静的順序ガード＋動的ロック待ち／全件置換後の
  メッセージ保持）。R4 指摘なし。
- 2026-11-24 stream error redact: StreamEvent::Error 分岐の SSE error を
  safe_prompt_failure_client_info 経由の汎用文言へ。stream_failed は生保持
  （永続化側で redact）。R4 が 4 件（回帰が実 SSE 経路を通らない、
  ソース検査の脆弱性、相関 ID 二重発火、短いトークンがログに残る）を
  指摘したが、最大2回に達したため wire 露出防止を達成として停止、
  残存記録のみ。
- 2026-11-24 cross-skill 集約（swarm306、2 担当・7 件、観点: 並行/所有権 /
  API 契約）: medium 2 件（質問 404 冪等化、session.deleted 配信）を coding、
  残り 5 件を triage。R4 が低 2 件（200 成功パスのテスト欠落、SSE 統合
  経路未検証）を指摘したが実装は条件を満たすため残存記録のみ。
- 2026-11-24 永続化トランザクション: SessionPersistence::upsert_session_with_messages
  を追加し session upsert + message 置換を同一プール上で単一トランザクション化。
  既存 SessionRepository / MessageRepository の API・SQL・破損行拒否は共有
  ヘルパー化で不変。途中失敗 rollback 回帰 3 件。親が clippy 2 件を直接修正、
  R4 指摘なし。
- 2026-11-24 command subtask: Config.command は loader が parse／DeepMerge
  するが runtime 消費 0 件、/command 一覧は 501。機能全体が未実装という
  過剰一般化を R4 が指摘したため親が表現を修正（POST /{id}/command の
  キュー投入と CLI CommandRegistry は別経路で動作）。subtask 単独配線は
  意味を持たないため MAPPING.md 未配線セクションへ明記。
- 2026-11-24 task_id: 生成 ID の実形式が `task_{agent}_{uuid}`（simple/
  standard）であることを親が確認（最初の sub_{uuid} という判断は
  PartInput::Subtask の別 ID で誤り）。検証を task_ 形式も受理するよう
  拡張し、実生成 ID の往復テストを追加して再開機能の全面停止という high
  回帰を解消。所有権チェックは session 側に既存機構が無く未実装と明記。
  R2→R4→R2 の最大2回で停止。
- 2026-11-24 plugin チャンク: auth.fetch.stream.chunk の非文字列値を固定文言
  Protocol エラー化（stream.end が正常完了に見えないように）。status の
  unwrap_or(200) は旧ホスト互換のため据え置き（子の判断）。R4 指摘なし。
- 2026-11-24 search query: WebSearch/CodeSearch に validated_query（空拒否、
  trim、4096 char 上限）を追加し External API・permission・title で検証済み値
  を共有。CodeSearch の PermissionRequest は metadata を持たず ToolResult 側
  のみ（子の事実報告、新規 metadata は追加せず）。R4 が WebSearch 側の
  経路テスト不足を指摘したが実装は条件を満たすため残存記録のみ。
- 2026-11-24 mcp.timeout: デシリアライズ失敗を '?' で伝播し固定文言エラーへ。
  R4 が 3 件指摘（サーバー風キー混在時のゴースト残存、servers 解析エラーの
  値露出、明示 null のハードエラー化）— looks_like_mcp_server の設計変更を
  伴う／既存経路／旧挙動未確認のため残存記録のみ。McpTimeoutConfig の実
  フィールドは startup/catalog/execution（shutdown は存在しない）。
- 2026-11-24 LSP 入力検証: zero_based_position で座標 0 を早期拒否、
  resolve_new_name で空/空白のみ拒否＋前後空白を trim。R4 が低 3 件を指摘、
  親が newName trim を直接修正し最大2回で停止。残存 low（位置を使わない
  操作でも line=0 が拒否される後方互換副作用、デフォルト new_name の
  実 LSP 呼び出しアサーション欠落）は記録のみ。
- 2026-11-24 CodeMode センチネル: 固定 Infinity センチネルを呼び出しごとの
  一意トークン（SystemTime ナノ秒＋AtomicU64）へ変更し、ユーザー文字列の
  誤変換を防止。R4 が 2 件（不正 JSON 数値 `01e400` / `1.e400` の誤受理、
  生成トークンがオブジェクトキーへ漏洩）を指摘、R2 が RFC 8259 number 文法
  検証と object キーのセンチネル拒否を追加。最大2回で停止。
- 2026-11-24 CLI 空入力: Yes を含む選択肢では空入力の先頭選択肢フォールバックを
  無効化し空回答を返す（Plan 側 require_approval が fail-closed で拒否）。
  stdin 読み取りと回答パースを分離し純粋関数化、回帰4件。R4 が低（テストが
  実経路を通らない、yes 判定が plan.rs の APPROVE_LABEL と文字列分離で
  改名時に暗黙承認が復活し得る）を指摘したが、今回の目的は達成のため記録のみ。
- 2026-11-24 unified diff 行解析: file_header/new_file_header 判定を !in_hunk
  ゲート内へ移動し、hunk 内のスキップ条件も削除。子が `diff --git` なし
  複数ファイル連続形式は元々未対応と指摘、親がコードコメントへ明記し
  標準 git diff の直接テストを追加。R4 low 2 件を直接修正。
- 2026-11-24 apply_patch 行解析: モデル patch 側（parse_model_patch）の
  in_hunk で diff ヘッダ形式のスキップ条件を削除し、`-` / `+` 始まりのデータ行を
  すべて Remove/Add へ。行数省略 hunk でエラーなく無変更になる問題を修正。
  子の finding: unified diff 側 parse_multi_file_patch:553-556 にも同一条件が
  残るが、file_header 正規表現が先に評価されるためスキップ条件の削除だけでは
  修正にならず、本次は未変更として triage。R4 指摘なし。
- 2026-11-24 cross-skill 集約（swarm289、2 担当・10 件、観点: パース境界 /
  入力検証と権限）: 入力検証から medium 2 件（PlanEnter/Exit の誤承認、
  CodeSearch の生エラー露出）を coding、計 8 件を triage。R4 指摘なし。
  Plan の承認判定を許可リスト（Yes のみ）へ反転。子が CLI 空入力の
  Yes フォールバック（AV-03）を残存として指摘し triage 済み。
- 2026-11-24 TUI theme 配線: opencode-tui に workspace 内 opencode-config 依存
  を追加し、AppContext::apply_ui_config / new_with_config と App::new_with_config
  を追加。config I/O は run_tui 起動経路のみに限定し new() は副作用なし
  （UI 状態 kv.json の読み込みは従来どおり）。R4 が new() への I/O 波及と
  起動経路テスト不足を指摘したため 2 段で修正。tui.mode/scroll/diff_style と
  layout は対応フィールドが無くスキップ（明記済み）。親が clippy 3 件と
  doc の副作用表現を直接修正。
- 2026-11-24 SSE join: Drop の直接 join を期限付き（2秒）待ちへ変更。
  R4 が直列待ちで最悪 4 秒になる点を指摘したため、spawn_join_notifier +
  wait_join_notifiers の 2 段 API へ分割し deadline 基準で並列待ちに。
  待機スレッドは join() 完了まで残るが JoinHandle は消費され、プロセス
  終了時に OS が回収。R4 最終指摘なし。
- 2026-11-24 extractor rejection: JsonBody/QueryParams を追加し 58 引数を
  置換、rejection を ApiError::BadRequest の JSON envelope へ変換。
  R4 が回帰テストの実ルータ経路不足を指摘したため実 HTTP 経由テストを
  追加。親が独自 `Result<T>` alias との E0107 衝突を `std::result::Result` へ
  直接修正。R4 最終指摘なし。
- 2026-11-24 MCP config 回収: remove は restart 契約のため connection_config
  を残す挙動を維持し、新規 purge を追加。完全削除経路（remove_server）を
  purge へ接続し、接続失敗時の config 残留も修正。R4 が purge の本番接続
  漏れを指摘したため親が直接修正。残存 low（restart 経由失敗時の契約変更
  記録不足、並行 add の所有権取り違え、接続失敗ログの URL 露出）は記録のみ。
- 2026-11-24 cross-skill 集約（swarm278、2 担当・2 件、観点: 境界値 /
  Resource リーク）: boundary 0 件。resource から TUI セッション削除時の
  per-session コレクション残留（medium）を coding、MCP connection_configs
  残留（low）を triage。削除処理を delete_session_confirmed ヘルパへ抽出し
  本番とテストが同じ経路を通るようにした。親がテストのスタブ判定
  ("DELETE /session ") の誤りを直接修正。R4 が削除失敗アラートへの
  セッション ID 再挿入と SSE 経路の一覧未更新を指摘、親が直接修正。
  残存 low（キーハンドラ経路のテスト）は記録のみ。
- 2026-11-24 R4 残存（todo SSE 原子化の修正時）: update_and_get_with_ids を
  追加し writer_lock 内で update_locked → get_with_ids_locked を連続実行。
  公開 update/get_with_ids の挙動（DB 失敗時 early return 含む）は不変。
  R4 が並行回帰テストの原子性ガードの弱さ（テスト用遅延フックが必要）と
  DB 失敗時 early return の専用テスト欠落を指摘したが、テスト専用フックの
  本番混入を伴うため設計判断として記録のみ。実装の原子性はコードレビュー
  で確認済み。
- 2026-11-24 R4 残存（todo SSE id の修正時）: update → get_with_ids が
  writer lock 外で非アトミック（並行更新時に後勝ちスナップショットが
  配信され得る）、回帰テストが実コールバック/broadcast 経路を通らず
  ペイロード生成を手作業で複製、DB 永続化失敗時に旧状態を配信する挙動差
  — いずれも TodoManager API 設計／統合テスト構築／エラーパス設計を伴う
  ため設計判断として記録のみ。SSE と GET の id の 1:1 対応は達成。
  親が子のテストの format string 問題を直接修正。
- 2026-11-23 StreamProcessor の確定: new() の呼び出し 9 件はすべて
  llm.rs テストモジュール内で本番配線 0 件、本番の compaction gate は
  SessionPrompt 側（routes.rs:3429 で配線済み）が担う事実を doc と MAPPING.md
  へ明記。API/wire/動作は不変。R4 が「テストモジュール専用」表現の不正確さ
  （型は pub re-export 済み）を指摘したため親が呼び出しベースの表現へ修正。
- 2026-11-23 Config.username の確定: runtime consumer 0 件を再確認し
  MAPPING.md の未配線一覧へ明記（USER/USERNAME 注入、永続化抑止、URL の
  username は別物）。子が指示の行番号誤りを指摘し実コード (loader.rs:2410)
  に修正。R4 が全参照を実コードで照合し指摘なし。
- 2026-11-23 R4 残存（skills.urls の修正時）: 親が medium（file:// の
  スキーム除去）と low（大文字スキーム判定）を直接修正し回帰テストを追加。
  残存 low（paths と urls の同名スキル衝突時の後勝ち優先順）は設計判断
  として記録のみ。http(s) URL は固定文言 debug でスキップ（値・URL 非露出）。
- 2026-11-23 R4 残存（下流直接検証の修正時）: 親が low（前後空白のある agent
  名が trim されず build に落ちる）を直接修正し回帰テストを追加。残存 low
  （PromptInput 全フィールドのアサーション不足、未知名 task_agent が
  config.default_agent より優先される挙動）はテスト品質／設計意図として
  記録のみ。clippy too_many_arguments は PromptInputParts 構造体で解消。
- 2026-11-23 R4 残存（default_agent 配線の修正時）: 下流経路の回帰ガードが
  実際の PromptInput/metadata 構築を通していない（medium、テスト品質）、
  hidden エージェントが解決候補として受理され得る、設定値の前後空白が
  trim されずカスタムエージェントが build に落ちる（low 2 件）— 後方互換
  に関わるため記録のみ。親が子の指摘で未知名/空文字を build へ正規化する
  よう直接修正済み。session.metadata の config 非反映は config ロード
  順序の問題で resume_session 未呼び出しのため即時影響なし。
- 2026-11-23 R4 指摘（404/405 fallback の修正時）: 子が記録した
  「ネスト内サブルーターには fallback が効かない」は axum 0.8.9 の実装と
  矛盾。親が一時テストで実挙動を確認（GET /session/no-such は JSON
  session_not_found、POST /api/health は 405 + JSON）し、正式テストを追加
  して正しい範囲を固定。子の誤記録は撤回。
- 2026-11-23 設定配線 2 件: opencode_lsp::LspServerConfig に env を追加し
  build_server_command で envs 適用（未指定時は親環境継承）、CLI が
  server.env を配線。MCP は oauth.clientId を RemoteOAuthSettings へ取り込み
  RemoteMcpConfig.client_id のフォールバックに使用（legacy トップレベル
  が優先、REST API 経路は対象外で不変）。R4 指摘なし。
- 2026-11-23 wire/doc 2 件: parse_json_str が method キーを最優先で検査し
  id+method 要求を Notification へ分類（旧実装は空 Response に誤分類）。
  Unauthorized の doc を実装（legacy 形式のみ）に合わせ到達不能分岐を削除、
  401 ボディと WWW-Authenticate ヘッダは不変。R4 が残存コメントを指摘、
  親が直接修正。
- 2026-11-23 server wire 2 件: todo.updated ペイロードをヘルパへ抽出し GET と
  同じ canonical 値へ（todo_manager の保存値は生値のまま）、Unauthorized に
  WWW-Authenticate: Bearer 固定値を追加。R4 指摘なし。
- 2026-11-23 R4 残存（compaction 配線の修正時）: 親が low（load_config 失敗時に
  env kill switch が fail-open になる問題）を、失敗経路のみ env override を
  適用する match 方式へ直接修正（成功時に再適用すると managed config の
  優先順位が壊れるため）。残存 low（StreamProcessor 未配線、env→実行系の
  E2E テスト欠落、env 名の表記ゆれ DISABLE_PRUNE vs OPENCODE_DISABLE_PRUNE）
  は記録のみ。StreamProcessor は本番呼び出し 0 件で現行の本番ループは
  prompt.rs 側の gate が機能するため実害なし。
- 2026-11-23 cross-skill 集約（swarm261、2 担当・16 件、観点: 設定適用漏れ /
  レスポンス契約）: response の high（CLI SSE の per-chunk UTF-8 破壊）を
  coding、他 15 件を triage。compaction 設定未配線（CFGAPPLY-01）は high だが
  session 側への配線が必要なため次ラウンド以降。R4 が low 2 件を指摘、親が
  行契約テストを直接追加。残存 low（loopback の単一 read 前提）は
  confidence low のため記録のみ。
- 2026-11-23 設計判断 2 件の確定: timeout 既定（bash 2 分 / local-llm 5 分）
  は用途差（一般シェル vs モデルダウンロードを伴う推論）による意図的な
  不一致、limit=0 はサーバが Some(0)=空結果と明記し TUI は 0 を送らない
  ため実害なし — いずれも 2026-11-22 の技術判断を再確認し現状維持で確定。
  API 契約変更が必要な統一は行わない。
- 2026-11-23 TUI SSE join / Snapshot::revert / reset_processing の調査:
  いずれも設計判断を伴う（blocking read の外からの中断機構、原子的復元の
  トランザクション設計、全 processing の復旧意図）ため今回は未着手として
  維持。コード変更なし。
- 2026-11-23 要求 ID 競合の事実確認: サーバ側の要求 ID は
  `routes.rs:2503` / `:2944` で `uuid::Uuid::new_v4()` により生成されており、
  R4 が想定した「ID 再利用による forget/mark 競合」は実質到達不能
  （UUID v4 は 122 ビット乱数）。根拠を記録し修正不要として完了。
  将来 ID 生成方式が可変 ID 等へ変更された場合は再評価が必要。
- 2026-11-23 R4 残存（ID 削除経路の修正時）: 親が low 2 件（reply/reject の
  send() エラーに reqwest URL が混入する問題の固定文言化、reject 失敗時の
  キー保持テスト）を直接修正。残存 medium（古い要求の forget と新規要求の
  mark がスレッド間で競合し誤スキップ／誤削除され得る）は世代情報付きキー
  等の設計を伴うため中優先 TODO へ。未回答要求がサーバ側で消えた場合の
  キー残存も同根として記録。
- 2026-11-23 R4 残存（双方向去重の修正時）: 親が low 2 件（既存 warn の
  要求 ID 露出、parse_question_asked の空 ID 検証欠落）を直接修正。残存
  medium（回答/拒否時に共有集合から ID を削除する経路が無く、ID 再利用時に
  新規要求が誤スキップ＋集合が単調増加）は削除契機の設計を伴うため中優先
  TODO へ。
- 2026-11-23 R4 残存（SSE 再同期の修正時）: 親が low（通信エラーの生 URL
  露出）を固定文言へ直接修正。残存 medium（resync 専用 thread_local と SSE
  の去重が分断され同一 ID が二重 enqueue され得る）は App 側共通状態の
  設計変更を伴うため中優先 TODO へ。low（question の一括 typed デシリアライズ
  で 1 件の不正データが全件を失う、thread_local ID が無期限成長）も記録のみ。
- 2026-11-23 R4 指摘（OAuth 共有ロックの修正時）: 親が REFRESH_LOCKS の
  エントリを remove_auth で回収（forget_refresh_lock、PREPARE_SLOTS と
  同ライフサイクル）。残存 low（TokenMock の peak 計測が write 後に
  active 減算で flaky 可能性）は confidence low のため記録のみ。
- 2026-11-23 Betterleaks 全履歴スキャン: 2 件検出（discovery.rs のマスキング
  対象例示 `https://user:pass@host/...?api_key=...` と api.rs テストの
  ダミー JWT `{"sub":"dummy"}` + `dummysignaturebase64url_123`）。いずれも
  実際の機微情報ではないため、履歴書き換え（force push を伴う破壊的操作）は
  ユーザー確認なしには行わず、検出事実と判断を記録。pre-commit 未設定。
- 2026-11-23 R4 残存（OAuth refresh の修正時）: refresh_lock がインスタンス
  単位で、公開 refresh_token()（401 再試行）がロック外。プロセス共有ロック
  と client.rs の再設計を伴うため中優先 TODO へ。本次は同一インスタンス内の
  二重 refresh 防止として確定。他の low（ネットワーク I/O 全体でロック保持、
  回帰テストの経路不足、refresh 後の再期限チェック欠落）も記録のみ。
- 2026-11-23 R4 指摘（CORS 正規化の修正時）: 親が「Url::parse は scheme を
  小文字化するが host は保持する」をデバッグ確認し、判定側と whitelist 側
  双方で host を to_ascii_lowercase して比較するよう直接修正。残存 low
  （大文字リモート host 拒否テスト欠落、path/query 付き whitelist の許可範囲）は
  記録のみ。
- 2026-11-23 R4 指摘（CR 改行の修正時）: 親が重複する normalize_line_endings
  を replacers の公開実装へ一本化（DRY）。残存 low（エスケープ `\r` の
  一致、pub API の generate_unified_diff / trim_diff が CR 未正規化）は
  設計判断として記録のみ。
- 2026-11-23 R4 指摘（質問再送の修正時）: 親が複数質問（2 問）の
  失敗→再送で answers が重複しない回帰テストを直接追加。HTTP スタブの
  記録がリクエスト全体なのでボディ部分を取り出してパース。
- 2026-11-23 cross-skill 集約（swarm249、2 担当・12 件、観点: リトライ冪等性 /
  文字列正規化）: retry から high の RETRY-01（権限 reply 再送 404）を coding、
  他 3 件を triage。norm 8 件すべて triage（NORM-01 中、他低）。
  R4 指摘なし。reply_permission の 404 を delete_session と同じ冪等化方式で
  Ok(()) へ変換し、既存テストの失敗ケースを 500/503 へ整合。
- 2026-11-23 R4 残存（2 フェーズロックの修正時、2 回目のレビューで停止）:
  Edit の第2フェーズに create_dir_all が無い（Write と非対称）、セッション
  未 read ファイルでは stale 検出が no-op（内容ハッシュが必要）、並行
  Write/Edit テストが stale 検出を無効化して期待を緩めている。
  2 件目（新規作成中に他操作が作成した場合の上書き）は親が try_exists
  再検証で直接修正。親が子のテスト型エラー 2 件も直接修正。
- 2026-11-23 R4 残存（file_time 配線の修正時、2 回目のレビューで停止）:
  mtime 単独変動の誤検出（内容ハッシュ必要）、本番注入 site の回帰テスト欠落、
  metadata 一時エラーの種別区別、file_times のライフタイム（終了時のクリア
  無し）— いずれも設計判断として記録のみ。R2 が medium 2 件（mtime+size
  比較、パス正規化）を修正し R4 最終指摘なし。
- 2026-11-23 cross-skill 集約（swarm245、2 担当・4 件、観点: 初期化 / I/O順序）:
  init は 0 件。ioorder から IOORDER-01（WriteTool 無ロック）を coding、
  他 3 件を triage。R4 が 4 件指摘（権限確認 await を跨ぐロック保持、
  ロックキー未正規化、LSP 診断がロック内、非 UTF-8 回帰テスト欠落）したが、
  いずれも EditTool の既存パターンを拡張したもので新規回帰ではないため記録のみ。
- 2026-11-23 provider 空配列修正: whitelist/blacklist も ExplicitStringList 化、
  cli/server の 4 箇所を as_slice().to_vec() へ。R4 指摘なし。これで
  watcher/primary_tools/skills/provider の空配列クリア残存はすべて解消。
- 2026-11-23 R4 指摘（skills 空配列の修正時）: 親が
  merge_explicit_string_list_replace の doc comment 対象一覧へ
  skills.paths / skills.urls を追記。残り provider.whitelist/blacklist
  は他クレート参照が多いため別タスクとして残存。
- 2026-11-23 R4 指摘（grep エラー伝播の修正時）: 親が limit 到達時の
  「最初の limit 件の一致が確定した時点で打ち切り、その時点までの errors
  のみ伝播」という仕様をコメントへ明記。残存 low（既存の cwd 走査テストが
  環境依存で壊れやすい）は記録のみ。
- 2026-11-23 R4 残存（差分表示幅の修正時）: タブ等を 0 幅として扱うため
  実描画（タブストップ 8 列）では枠を超過し得る、折返し判定 threshold
  (width-12) と切詰め上限 (width-15) の非対称で全角行が不要に短縮される
  — いずれも設計判断として記録のみ。R4 high（Split 未適用）は親が
  fit_content を全分岐へ適用して修正。子が一度だけ read-only bash を
  実行しており制約違反を申告済み。R4 最終指摘なし。
- 2026-11-23 R4 指摘（TaskKind の修正時）: トークン完全一致化で区切りなし
  ビルトイン名（todowrite / todoread / multiedit）が ToolCall へ回帰したため、
  親が完全一致分岐と回帰テストを直接追加。clippy manual_pattern_char_comparison
  も直接修正。
- 2026-11-23 R4 残存（column/version の修正時）: file_versions カウンタの
  u32::MAX overflow（約43億回編集で到達、子も記録済み）、open_document の
  version 読取と更新が別ロックで非アトミック（変更非起因の既存構造）、
  LspClientRegistry::touch_file の既存エラーログが絶対パスを出力（今回の
  差分では新規露出なし）。いずれも既存残存として記録のみ。
- 2026-11-23 util 文字数修正: ansi_length と token::estimate を chars().count()
  基準へ（日本語/絵文字の見積もり過大を解消）。ASCII/空文字は不変、R4 指摘なし。
- 2026-11-23 R4 指摘（tool_calls index の修正時）: 親が warn-once テストを
  範囲外 index 2 件で強化。残存 low（u64 超過 index が as_u64 None 経由で
  0 にフォールバックする可能性）は旧コードと同挙動で新規回帰ではないため
  記録のみ。
- 2026-11-23 cross-skill 集約（swarm235、2 担当・10 件、観点: 文字列 / 数値）:
  親が NUM-01/02 を read で事実確認し即座 coding（使用率 100% クランプ、
  選択肢 27 個目以降の番号キー）。親が子のテスト期待（160 件ではヒント行が
  描画されない）と R4 指摘（27 個目以降はキー選択不可の明記）を直接修正。
  残り 8 件を triage（NUM-03 中、他低）。
- 2026-11-23 R4 指摘（primary_tools の修正時）: 親が
  merge_explicit_string_list_replace の doc コメントを provider 専用から
  replacement セマンティクス一般（provider lists / watcher.ignore /
  primary_tools）へ直接修正。機能バグではない。
- 2026-11-23 R4 残存（watcher.ignore の修正時）: 同種の残り 4 フィールド
  （skills.paths/urls、provider.whitelist/blacklist、primary_tools）は今回
  スコープ外として中優先 TODO へ明示。なお config の watcher.ignore は
  opencode-watcher の ignore_patterns へ配線されておらず、R4 も「今回の
  回帰ではない」と指摘（既知の watch.ignore 未配線として既に記録済み）。
  親がテストの move エラー（base.watcher の二重 expect）を直接修正。
- 2026-11-23 R4 残存（Anthropic tool_use の修正時）: 同一 index に旧ブロック
  が残ると後続 partial_json が誤った id へ属性付けされる可能性（R4 も
  confidence low）、マルチブロック混在の回帰テスト不足。親が空白のみ
  id/name の trim ガードを直接修正。
- 2026-11-23 R4 指摘（session status の修正時）: 親が到達回数アサーション
  を == 2 へ、api.rs の get_session_status 生 reqwest エラーを固定文言へ
  直接修正。残存 low 1 件（テストの loopback スタブ JoinHandle が 10 秒
  残存）は記録のみ。
- 2026-11-23 R4 指摘（username 永続化の修正時）: 親が routes.rs の blocker
  （新シグネチャ呼び出し）と PATCH インメモリ側の引数 false 検証テストを
  直接修正。残存 low 2 件（update_global_config の回帰テスト欠落、
  起動時注入テストが他設定ソースを分離していない）は記録のみ。
- 2026-11-23 cross-skill 集約（swarm228、2 担当・6 件、観点: 設定値変換 /
  エラー伝播）: ERRPROP-01（不正 glob が全マッチ）を read で事実確認し即座
  coding、他 5 件を triage。R4 は git_diff 取得制約のため read で全体検証し
  findings なし。ERRPROP-02 は opencode-tool 側 M-24 と同一方針か要確認。
- 2026-11-23 cross-skill 集約（swarm226、2 担当・2 件、観点: コレクション /
  状態遷移）: 両件を read で事実確認し即座 coding（Array.sort の NaN を
  unorderable として末尾退避、bound_output の truncated を Some/None 根拠に）。
  親が clippy explicit_auto_deref 2 件を直接修正。R4 指摘なし。
- 2026-11-23 R4 指摘（McpClient close の修正時）: 親が notify_waiters() を
  notify_one()（permit 保存で notified 登録前の競合を解消）へ、progress 側の
  timeout 分岐で shutdown 再確認・hard_deadline チェックを shutdown の後ろへ
  直接修正。sticky フラグにより close 後再利用は TransportError だが、
  restart は新規クライアント生成のため実害なし。
- 2026-11-23 R4 残存（BashTool 完了判定、3 回目の修正で停止）: 後段の
  残り時間 wait / グレース drain の間は abort トークンをポールしないため、
  その間に取り消されると Cancelled にならない可能性（low）。親の初期診断
  「child.wait() の再 poll」は誤りで、実原因は完了済み drain future の
  グレース再 poll だった（子が訂正）。drain_completed フラグ・wait future
  単一化・pending の Drop flush・biased abort で主要経路は修正済み。
- 2026-11-23 R4 指摘（MCP stderr の修正時）: 子は inherit() を選んだが、
  親が null() へ変更。子側トークン値・パスの親ログ流出と大量 stderr による
  ログフラッドを防ぐため（plugin 側は inherit のまま）。回帰テストのダミー
  を 1 MiB へ増やし pipe-max-size 引き上げ環境でも検出感度を維持。
- 2026-11-23 却下（FILEIO-01、apply_patch 末尾改行）: 子が元ファイルの
  末尾改行を復元する修正を実装したが、既存テスト 5 件が「末尾改行は付かない」
  と明記して仕様化しており（OpenCode 互換）、discovery の「バグ」判定は
  誤検知。親が差分を `git checkout --` で取り消し、全テスト green を再確認。
- 2026-11-23 cross-skill 集約（swarm221、2 担当・13 件、観点: ファイル IO /
  シグナル）: clipboard の zombie 回収 1 件を coding、他 12 件を triage。
  R4 指摘なし。残存には MCP close デッドロック（SIG-01 high）、stderr
  未ドレイン（SIG-02/04）、BashTool の EOF 待ち（SIG-03）等がある。
- 2026-11-23 R4 残存（MCP SSE 再接続の修正時、2 回目のレビューで停止）:
  close() が Notify 差し替え時に待機中の receive() を古い Notify へ取り残す
  可能性、connect() 側の差し替えが回帰テストで未検証（close を挟むため）。
  いずれも同一インスタンス再接続の公開 API 課題で本番では新規トランスポート
  生成のため未到達。親が型エラー（Arc::clone(&*guard)）を直接修正。
- 2026-11-23 cross-skill 集約（swarm218、2 担当・4 件、観点: リソース寿命 /
  並行アクセス）: 親が CONC-01 を read で事実確認し即座 coding（AtomicU64 の
  load/store を try_update CAS へ）。親が deprecated fetch_update→try_update、
  clippy hex grouping、子の手計算ミス期待値、R4 指摘（決定的 CAS テスト・
  expect 化）を直接修正。MCP transport/client の再接続時クリーンアップ 3 件は
  現行本番経路で未到達（毎回新規インスタンス）だが公開 API 不整合として
  triage。乱数は 1 スレッド出力列不変・並行同一 UUID 防止を検証。
- 2026-11-23 R4 指摘（config ロックの修正時）: 親が並行回帰テストの
  ベストエフォート性（Barrier は read 直前の同時解放に過ぎずロック無しでも
  両キーが残り得る）をコメントに明記。read-modify-write 全体の包絡、
  poisoned 回収、再帰取得なしは確認済み。
- 2026-11-23 R4 指摘（URLSearchParams の修正時）: 親が form_encode の
  unreserved 集合を WHATWG 準拠（英数字と `* - . _` のみ、! ~ ' ( ) は %XX）
  へ直接修正。残存 low: 配列初期化子の非 sequence 要素が TypeError に
  ならない、un-awaited Promise が文字列化されデータ境界を通る、
  URL 本体の searchParams は '+' を空白と解釈しない（受け入れ条件(3)で
  不変と指定した設計）。受け入れ条件(1)の期待値は配列エントリがリテラル
  なので 'a=b%2Bc' が正（親の条件文の誤記）。
- 2026-11-23 cross-skill 集約（swarm214、2 担当・7 件、観点: トランザクション /
  エンコーディング）: 親が medium 2 件を read で事実確認し即座 coding（session
  削除の FK cascade 一本化、ログ Cf 除去）。R4 がツリー横断の原子性 limits を
  指摘（設計判断のため記録のみ）。残存 medium 3 件（sync トランザクション、
  PATCH 無ロック、URLSearchParams '+'）と low 2 件（data URL percent decode、
  import 原子的性）を triage。
- 2026-11-23 R4 指摘（agent 解決の修正時）: 親が unknown agent エラーを
  固定文言化（CLI 引数をエコーしない方針へ他ヘルパと統一）。
- 2026-11-23 R4 指摘（CLI 引数検証の修正時）: 親が validate_attach_url の
  scheme/authority 厳格化、mcp add 実行時排他ガード、session/upgrade の
  trim 済み値使用、attach テストの回帰検出力を直接修正。子のテスト期待
  （有効入力が Err になる矛盾）も親が空入力へ修正。
- 2026-11-23 R4 指摘（Ctrl+Shift+C の修正時）: 親が大文字 'C'（crossterm の
  SHIFT 報告）の直接コピー分岐、copy_selection が選択をクリアすることによる
  二重コピー（had_selection 退避）、clippy missing_const_for_thread_local を
  直接修正。R4 が大文字分岐のテスト欠落を指摘し親が回帰 1 件追加。
- 2026-11-23 cross-skill 集約（swarm207、2 担当・19 件、観点: CLI 引数 /
  TUI イベント）: 親が high 2 件（権限 reply）を read で事実確認し即座
  coding。R4 が high（送信前に要求削除でハング）を指摘し親が
  reply_permission を Result 化、成功時のみ要求削除へ修正。追加 R4 の
  low 3 件のうち client None のログ欠落を親が直接修正、他は記録のみ。
  親が clippy type_complexity を type alias で修正。high 2 件・medium 8 件を
  処理/triage、low 8 件は記録のみ。残存: 権限ボタン座標（TUIEV-03）、
  deny/always の失敗時テスト網羅、approve_always が本番パスから外れた
  保守リスク、CLI 引数 various。
- 2026-11-23 R4 残存（port=0 起動の修正時、記録のみ）: 回帰テストがヘルパ
  のみを検証し配線・ログは未担保、wildcard bind（0.0.0.0/[::]）では state URL
  に到達不能なホストが入る、local_addr() 取得が副作用の後。親が
  run_server_with_state の doc comment に port=0 時の契約を明記。
- 2026-11-23 R4 指摘（IPv6 hostname の修正時）: 親が unspecified（:: / [::]）
  の接続先 loopback 正規化、角括弧付き [::1] の loopback 判定、完全形式 IPv6
  の URL assertion を直接追加。port=0 は CLI が 3000 へ置換する既存挙動で、
  ライブラリ直接呼び出しのみの課題として残存。
- 2026-11-23 却下（DATETIME-02、存在しない日付）: 子の実装後 parity corpus
  が失敗（expected 2024-03-01、V8 生成）。MDN 非標準日付文字列の表によれば
  V8 は 2024-02-30 を正常な日付へ正規化し、厳密化は V8 互換からの意図的な
  逸脱になる。repo の Date.parse は V8 準拠を正とし、親が date.rs の変更を
  `git checkout --` で取り消し（codemode テスト green を再確認）。
- 2026-11-23 R4 指摘（provider URL の修正時）: 親が "https://" のような
  スキームのみ base が trim で "https:" に退化するケースを protection
  （元 base を維持）へ直接修正。共通ヘルパ化（vertex/google/azure/openai に
  散在する trim 処理）は設計判断として記録のみ。
- 2026-11-22 cross-skill 集約（swarm201、2 担当・9 件、観点: 日時 / ネットワーク）
  : 親が medium 4 件を read で事実確認、4 件（TUI base_url 正規化・時刻 Local
  化、CLI wait probe の no_proxy + timeout）を即座 coding。R4 がテストの
  識別力（UTC ホスト、timeout 上限 3s）を指摘し親が timeout テストを強化、
  時刻テストは本番コードが正しいため既存の制約コメントを維持。親が子の
  LocalResult::expect→single() を直接修正。残存 5 件を中優先で triage。
- 2026-11-22 却下（CFG-LIFE-02、json/jsonc 優先順）: discovery は「優先順と
  書き戻し選択が逆」と指摘したが、親が read で事実確認した結果、
  load_global_from / load_project / load_managed_config はいずれも
  jsonc→json の順で json が勝ち、update_global_config(:2685) と
  project_config_write_path(:2555) も json を優先して書き込んでおり
  読み込み側と一致していた。managed は読み取り専用の別レイヤーで
  PATCH が project 側へ書くのは設計どおり。誤検知として却下。
- 2026-11-22 R4 指摘（Agent part status の修正時）: 親が TaskInput に
  `#[serde(alias = "subagent")]` を追加（LLM への指示文 `subagent:` と
  実 TaskTool の引数名の不一致を解消）。残存（記録のみ）: Err のみを成否
  根拠にしている、同名全件更新のため反復 task 呼び出しの 2 回目以降が
  no-op（子が全件更新を選択、决定済み仕様）。親がテストの text part 混在
  と wire の part_type ネストを直接修正。
- 2026-11-22 R4 残存（キュー再試行の修正時、記録のみ）: DB 読取失敗経路は
  queue_id 不明のため None を渡し failed 化できない。DB 障害が永続する場合は
  再起動時の再投入で attempt がリセットされる（運用監視でカバー、または
  session_id キーの failed 化 API が別途必要）。親がテストの private
  フィールド／FK／型エラー／clippy を直接修正。
- 2026-11-22 R4 指摘（MCP ディスク同期の修正時）: 親が origin 上書き
  （CRUD 追加が disk 由来を消す）を直接修正。High 残存: remove_server が
  永続化済み OAuth 認証情報を消さず再追加時に古いトークンが復活する（削除
  semantics の設計判断が必要）。他: set_server_enabled(true) が status を
  デフォルトで上書き、マルチソース Config のマージ結果と削除判定の食い違い、
  設定書き換え中間状態での全削除リスク。
- 2026-11-22 cross-skill 集約（swarm196、2 担当・8 件、観点: 設定ライフサイクル /
  再試行バックオフ）: 親が high 1 件（PATCH が transforms を通らない）と
  medium 1 件（Retry-After 大小文字）を read で事実確認、2 件即座 coding。
  R4 指摘なし。親が子のテストタイポ（rEtRaY→rEtRy）を直接修正。残存: json
  優先順と書き戻しの不一致、MCP ディスク同期が追加専用、キュー再試行上限の
  再起動リセット、PATCH cwd と起動時 cwd の食い違い、inline {file:...}
  基準と fingerprint、SessionRunStatus::Retry が本番未構築。
- 2026-11-22 R4 指摘（却下、provider 添付生成の修正時）: 「非画像 MIME が
  伝播する」「大文字拡張子を取りこぼす」の 2 件を指摘されたが、親が read で
  事実確認した結果、前者は match が許容リスト方式で text/html 等は既に
  image/png へフォールバック、後者は `to_ascii_lowercase()` で既に対応済み
  （符号化クエリ %3F は「クエリをパースしない」設計と整合）。コード変更不要
  と判断し却下。親が clippy manual_pattern_char_comparison 2 件を直接修正。
- 2026-11-22 R4 重要指摘（本番配線後も未達の実益）: 実 provider（responses.rs
  の全 ToolResultOutput）が `attachments: Some(...)` を一切生成せず、新規テストの
  モック 1 件のみ。したがって本番配線は仕組みとしては動くが実経路では常に None。
  さらに永続化往復（server.rs:1175/1264）で attachments が落ちる（HTTP wire は
  受け渡す）、provider-executed ツール（file_search 等）は ToolCallEnd を出さず
  Part 生成ループに到達しない。実益を得るには provider 側の添付生成・永続化
  スキーマ・provider-executed ツールの Part 生成が別途必要（設計判断）。親が
  DRY 化（llm.rs の変換ヘルパを pub(crate) 化し prompt.rs から利用）を直接修正。
- 2026-11-22 R4 重要指摘（ToolResult 添付の修正時）: `StreamProcessor::new` は
  テスト内のみで本番呼び出しが無く、実運用の prompt.rs:1448 は
  StreamEvent::ToolResult を no-op で無視するため、本次の FilePart 保持修正は
  デッドコードパス。本番配線には prompt.rs の chat_stream ループと
  PartType::ToolResult（wire 拡張）への伝播が必要。親が read で事実確認し
  フォローアップタスクとして未着手に追加。他 R4 指摘（添付が LLM メッセージ
  変換で読み捨てられる、テストのログ非捕捉、alias/空文字テスト欠落、
  ToolCall 状態確認前の変換）も記録のみ。
- 2026-11-22 cross-skill 集約（swarm190、2 担当・10 件、観点: ID 生成 / Part 変換）:
  親が medium 4 件を read で事実確認、7 件を即座 coding。子の blocker 2 件
  （compaction.rs:711 の summary:None、todo 安定 ID getter）を親が直接補完。
  R4 が要約全文の info ログ（パス漏洩）を指摘し親が長さのみ記録へ修正。
  残存（記録のみ）: timestamp u64::MAX 近傍の round-trip、todo ID が読み取り
  専用（set_status/remove は index ベース）、provider 添付の落ちる 3 件。
- 2026-11-22 R4 指摘（TUI ローカル保存の修正時）: 親が atomic write の権限
  引き継ぎ（0600 が 0644 に落ちる機密性リグレッション）、退避 warn の
  rename 成否反映、clippy ptr_arg 6 件を直接修正。残存: 親ディレクトリの
  fsync なし、prompt 側の失敗時テストが temp 削除を未検証。
- 2026-11-22 cross-skill 集約（swarm187、2 担当・16 件、観点: シリアライズ
  / 初期化デフォルト）: 親が high 1 件（tool_calls.arguments）を read で事実確認、
  5 件（args/tc_args/headers の固定 warn、max_tokens→OUTPUT_TOKEN_MAX、
  DEFAULT_SERVER_URL→3000）を coding。R4 が compaction max_output の 8192
  残存と空 arguments の誤警告を指摘し親が直接修正。残存（記録のみ）: TUI
  kv/prompt 履歴の読み込み空化と非 atomic 保存、SSE data 行の無音無視、
  question/permission の型不一致ドロップ、watch.ignore 未配線、
  既定ポートの共有定数化、timeout コメントの食い違い。
- 2026-11-22 R4 指摘（compact status の修正時）: 親が finish_compacting の冪等
  ガード、skip_deserializing、永続化 Compacting の Archived 救済を直接修正。
  残存: 永続化を跨ぐ Completed の復元は現スキーマで判定不能（要スキーマ変更
  または storage 有効時の Archived/Completed compact 拒否の設計判断）。
- 2026-11-22 cross-skill 集約（swarm185、2 担当・8 件、観点: 型/所有権 /
  構造化ログ一貫性）: 親が high 1 件（MCP SSE エラー生ログ）を read で事実確認、
  2 件（SSE 固定文言化、切断 warn→info）を即座修正。R4 が chat_stream 開始
  エラーの生ログを指摘し親が status_code のみ記録へ修正。残存（記録のみ）:
  prompt.rs の session_id 構造化、mcp_name/server・retry_attempt/attempt・
  queue_id/input_id・err/error のフィールド別名、event の snake_case 規約、
  TextComplete フック結果の no-op、正常 SSE 終端の error ログ。
- 2026-11-22 cross-skill 集約（swarm183、2 担当・12 件、観点: 設定値検証 /
  状態遷移不変）: 親が high 1 件（MCP timeout 0）と medium 2 件を read で
  事実確認、3 件（timeout 0 fallback、archive:false unarchive、steps=0 既定化）
  を即座 coding。R4 が unarchive の time.compacting 残存を指摘し親が直接修正。
  残存（記録のみ）: start_compacting→finish の Archived/Completed 格下げ、
  abort_incomplete_tools の時刻上書き、shutdown の Busy 残存、StreamProcessor
  attempt リセット、logLevel 不正値、temperature/top_p 範囲、model 区切り子、
  LSP true、URL 形式検証。
- 2026-11-22 cross-skill 集約（swarm182、2 担当・10 件、観点: 文字列エンコーディング
  / ファイル I/O）: 親が high 1 件（auth.json 非 atomic + 権限露出）を read で
  事実確認、5 件（auth atomic 0600、WriteTool 非 UTF-8、添付 truncate、&amp;
  デコード、provider フィルタ）を即座修正。R4 が set_permissions 失敗時の tmp
  残留を指摘し親が直接修正。残存（記録のみ）: apply_patch 部分適用、models
  キャッシュ親ディレクトリ、find/text と markdown の read 失敗スキップ、
  TUI サジェスト非 ASCII 自己除外、auth エラーのパス出力（既存設計）、非 Unix
  の 0600 保証なし（umask は Unix 固有）。
- 2026-11-22 cross-skill 集約（swarm180、2 担当・6 件、観点: 並行/ロック /
  数値単位）: 親が中 2 件を read で事実確認、4 件（数値2+並行2）即座 coding
  完了。R4 が webfetch ボディのタイムアウト未適用と prompt provider エラーの
  生ログを指摘し親が直接修正。残存: TUI Notify permit 合体（ループ先頭で
  キュー再確認があるため実害低いと保留）、prompt/agent の subsession ロックが
  別レジストリ（ID は uuid 付きで衝突稀）、limit クランプ通知ヘッダが
  list_sessions のみ、不正 days が全期間へフォールバック。
- 2026-11-22 cross-skill 集約（swarm178、2 担当・7 件、観点: パス/URL 安全性
  / コレクション境界）: 親が medium 3 件を read で事実確認、7 件すべて即座
  coding 完了。R4 が symlink 走査の不完全さ（glob literal base / find_up）を
  指摘し親が cwd 起点の全 component 検査へ修正。Low も親が import_session_data
  の完全 URL（トークン query を含む可能性）をユーザー向けエラーへ出す経路を
  safe_import_source_label（host+path / ファイル名のみ）へ修正。
- 2026-11-22 技術判断（現状維持、設計判断のため未変更）: コマンド timeout は
  bash 2 分（opencode-tool の `DEFAULT_TIMEOUT_MS`、呼び出し側で上書き可）と
  local-llm 5 分（`OPENCODE_LOCAL_LLM_TIMEOUT_SECS` で上書き可）で用途が異なり
  （一般シェル vs モデルダウンロードを伴う推論）、不一致は意図的と判断。
  limit=0 はサーバが Some(0)=空結果と明記し既存テストも固定しており、
  TUI は 0 を送らないため実害なし。統一には API 契約変更が必要。
- 2026-11-22 cross-skill 集約（swarm176、2 担当・5 件、観点: serde round-trip /
  エラーパス後始末）: 親が中 2 件を read で事実確認、5 件すべて即座 coding
  完了。R4 指摘なし。子の finding: untagged enum 構造上 protocol=Some の
  手作り Remote JSON は File にマッチするが、コード生成の Remote は
  protocol=None のため実害なし。
- 2026-11-22 R4 指摘（ページネーション引数の修正時）: send() の生エラーが
  reqwest の URL（directory パス）を表示し得るため固定文言へ変換（親が修正）。
  limit=0 の意味論は設計判断（0=全件か空か）のため未対応。
- 2026-11-22 R4 残存（run_status の修正時、記録のみ）: Idle 化が 2〜3 経路で
  重複 broadcast される（状態自体は冪等）、tokio runtime 外の Drop では
  Busy が残る（生成経路は常に runtime 内のため通常は発生しない）。親が
  clear_prompt_task の戻り値で後続 Busy を保護する medium を直接修正。
- 2026-11-22 R4 残存（compaction 状態の修正時、記録のみ）: 回帰テストが
  loop_inner の呼び出しサイトを直接検証しておらず、既存の compaction 完了ログ
  に summary（メッセージ先頭最大500文字）が残る（今回の差分外）。親が
  trigger_compaction が None の失敗経路でも Compacting を終端化するよう修正。
- 2026-11-22 R4 残存（subagent 深さ復元の修正時、記録のみ）: 復元後の
  MAX_SUBAGENT_DEPTH ガード実効化の自動テストが欠落（コード追跡では
  ctx.extra と disabled_tools の両方で効くと評価）。
- 2026-11-22 cross-skill 集約（swarm168、2 担当・12 件、観点: 境界値 panic /
  状態不整合）: 親が high 1 件（compaction 状態固定）を read で事実確認。
  境界 panic 6 件は即座に coding 完了、state 不整合 5 件を高 1/中 3/低 2 で
  triage。R4 は境界 panic 6 件すべて指摘なし。
- 2026-11-22 R4 残存（client_ip XFF の修正時、記録のみ）: ログ非出力テストが
  ソース文字列の静的検査に依存（実 tracing subscriber での検証は未実施）。
  親が複数 XFF ヘッダ行の扱い（get_all の最後の行の最右 hop）を直接修正。
- 2026-11-22 R4 残存（limit クランプ通知の修正時、記録のみ）: 回帰テストが
  ハンドラ直呼びで、axum が (HeaderMap, Json) を合成する実 HTTP レスポンス
  経由の検証は未実施。親が x-limit-clamped / x-mcp-sync-warning を
  cors_layer の expose_headers へ追加する medium を直接修正。
- 2026-11-22 R4 残存（OAuth TTL の修正時、記録のみ）: 回収済み state の
  callback が FlowExpired ではなく NoPendingAuth になる（tombstone が必要）、
  再起動後にディスクのみ残ったフローには TTL が効かない（AuthEntry 側に
  発行時刻が必要）、回収失敗で新規 start_auth が全て失敗し得る。親が
  FLOW_TTL を OPENCODE_MCP_OAUTH_FLOW_TTL_SECS で外部化。
- 2026-11-22 R4 指摘（part 冪等化の修正時）: 親が重複分岐でも persist を再試行
  し、sanitize_part_id で Unicode Cf（RLO/ZWSP/BOM 等）と空白のみも除外。
- 2026-11-22 R4 残存（provider キーの修正時、記録のみ）: all.clone() による
  ペイロード約 2 倍は後方互換のための受容済みトレードオフ。
  /config/providers との組み立てロジック重複、回帰テストが純粋関数のみで
  ハンドラ経由の wire 未検証は今後のリファクタ課題。
- 2026-11-22 R4 指摘（SessionRow の修正時、記録のみ）: to_row/from_row は
  本番永続化経路で未使用（server/repository の status カラムが既に保持）。
  回帰 3 件はテスト専用パスのガード。親がテスト JSON リテラルの i32
  オーバーフロー（i64 サフィックス）を直接修正。
- 2026-11-22 R4 残存（strict env の修正時、記録のみ）: 既定警告は変数名を出す
  （値・パスなし、従来挙動）。連鎖 strict テストは inner 直呼びで実ロード経路
  未検証。16 段超の連鎖で未展開参照が残る場合の fail-closed は不完全（極めて稀）。
  親がコメント内 {env:VAR} の誤検出と README の連鎖明記を直接修正。
- 2026-11-22 R4 残存（DELETE 冪等性の修正時、記録のみ）: 500/403 でサーバが
  session_id / パスを本文に埋める場合、既存 error_detail の tracing ログ側では
  マスクされない（今回の差分外）。親が 404 のボディ読み捨て（Keep-Alive
  コネクションのプール復帰）を直接修正。
- 2026-11-22 R4 指摘（wellknown/真値の修正時）: README の
  OPENCODE_AUTO_SHARE が「終了時共有」と記載していたが実装は attach 時の
  セッション作成直後（ローカル run は非対象）。親が実挙動へ修正。
- 2026-11-22 R4 残存（空モデル ID の修正時、記録のみ）: 回帰テストが
  get_model_id 単体で、? 伝播の統合経路（execute/streaming）は未検証。

  StreamEvent::Error の生文字列が CLI stderr へ出る既存経路も本次差分外。
  親が明示指定の空 model_id も InvalidResponse にする medium を修正。
- 2026-11-22 R4 残存（provider リストの修正時、記録のみ）: ExplicitStringList の
  DerefMut が presence bit を迂回し得るが、現状の呼び出し箇所（as_slice().to_vec()
  / into() / merge）では発生していない。公開 API 契約としての明記は今後の課題。
  親が scope 外の型不一致 3 箇所（server/main/routes）を直接修正。
- 2026-11-22 R4 判断（error retryable/SSE の修正時）: 親が HttpTransport の
  SSE-in-POST 経路でもパース失敗を握りつぶさず ProtocolError を返すよう修正
  （SseTransport と同方針）。既存 code 経路の response_body は従来どおり。
- 2026-11-22 R4 残存（--project logLevel の修正時、記録のみ）: 回帰テストが
  startup_log_level の再計算のみで main の init_tracing への配線を検証していない。
  Commands::Attach { dir } にも同種の問題があるが担当外のため未対応。親が
  相対パス/symlink を canonicalize してキャッシュキーを統一する medium を修正。
- 2026-11-22 R4 残存（wellknown/tools の修正時、記録のみ）: wellknown の型不正
  に対する回帰テストが未追加（未知キーのみ検証）。親がトップレベル未知キーの
  サニタイズ、fetch 失敗の URL/生エラー除去、inject_auth_token の URL 除外を
  直接修正。
- 2026-11-22 R4 残存（usage/走査順の修正時、記録のみ）: ストリーミング経路の
  usage デコード失敗は依然無警告（本次は非ストリーミングのみ）。warn ヘルパーと
  テスト用 Subscriber が openai/responses で重複。親が usage:null の誤警告を
  直接修正（Value::Object のみデコード対象）。
- 2026-11-22 R4 残存（config 移行/文書の修正時、記録のみ）: 回帰テストが
  apply_post_load_transforms 単体のみで多層マージ経路を通っていない。
  親が mode 項目自身が mode を持つ場合の上書きと、README の
  $HOME/.opencode / $OPENCODE_CONFIG_DIR 追記を直接修正。
- 2026-11-22 R4 残存（MCP/Anthropic error の修正時、記録のみ）: 平文
  StreamEvent::Error は session 側の構造化エンベロープと非互換で、
  エンドツーエンドでは固定メッセージへ置換される（design decision:
  provider→session のエンベロープ共有が必要）。親が error ペイロード欠落時の
  空文字列・厳格デコード・SSE バッファ上限を直接修正。
- 2026-11-21 cross-skill 集約（swarm147、2 担当・18 件、観点: 設定/environment /
  エラー伝播と型境界）: 親が high 2 件（tools_changed フラグ消耗、
  Anthropic SSE error イベント消失）を read で事実確認、高 2 / 中 15 / 低 7
  を追記。rustxng MCP は禁止されたためローカルコードレビューのみ実施。
- 2026-11-21 R4 残存（LSP/一時ファイルの修正時、記録のみ）: reader の
  publishDiagnostics が close 後に diagnostics を復活し得る点、unregister
  テストが 1 クライアントのみの点は未対応。親が O_EXCL 予約・AppleScript
  エスケープ・通知成功后のマップ削除を直接修正。
- 2026-11-21 R4 残存（PTY 回収の修正時、記録のみ）: prune 回帰テストは
  resources: None の合成エントリのみで、実 JoinHandle/Sender/writer の強参照
  解放を直接検証していない（検証ギャップ）。親が child mutex poison 時に
  wait() をスキップして reaped が立つ medium を修正。
- 2026-11-21 R4 残存（リソース累積の修正時、記録のみ）: shutdown_all が
  clients/auth_bridges を別クリティカルセクションで排水するため並行 load_all
  の bridge が失われる可能性（本番呼び出しなし）。hook_system の古い hook も
  残存し得る。親が clear の writer_lock 削除が待機者を無視する medium を修正。
- 2026-11-21 R4 判断（リソース上限の修正時）: restart 経路でもログを破棄し、
  remove が close 失敗時にステータス/ログ更新をスキップする問題を修正。
  Disconnected ログは意図的に消去（再接続で stale 履歴を残さない方針）。
- 2026-11-21 cross-skill 集約（swarm140、2 担当・18 件、観点: HTTP API 契約 /
  リソース寿命）: 親が API high 3 件（compact URL / revert レスポンス型 /
  fork 引数 transports）を read で事実確認、高 3 / 中 15 / 低 4 を追記。
  TUI のユーザー操作（compact / undo / fork）が実際に失敗する明確なバグ。
- 2026-11-21 R4 残存（ビルトイン auth fail-closed の修正時、記録のみ）:
  fail-closed の実起動経路（new_with_storage_for_url）を通る統合テストが無く、
  ヘルパーのみの検証。CLI 経路は warn + 継続のまま（担当外・server と不一致）。
  PluginLoader::new() 失敗も warn + 継続。init_global が失敗ローダーを先に
  登録する点は前回の世代管理で可視化済み。親が clippy write_with_newline を修正。
- 2026-11-21 R4 残存（config --check の修正時、記録のみ）: 回帰テストが
  clap 解析と中核関数のみで main のディスパッチ分岐を通っていない。
  親が cwd 取得失敗を「設定不正」と別の固定文へ区別するよう修正。
- 2026-11-21 R4 判断（shutdown キュー終端化の修正時）: abort が
  PromptTaskCleanup::drop 経由で再 spawn する指摘に対し、親がキュー ID を
  abort 前に drain し shutting_down フラグで Drop / recover の再スケジュール
  を二段で停止。回収経路の非 redact ログは到達しなくなった。既知 flaky
  （readiness subscriber 競合）は --test-threads=1 で 2929 件 green を確認。
- 2026-11-21 事実確認（WorkerGuard フラッシュ）: server.rs の
  wait_for_os_shutdown が Ctrl-C / SIGTERM を捕捉し graceful shutdown 後に
  main が正常リターンするため `_log_guard` の Drop が走る。SHUTDOWN-09 は
  graceful shutdown 実装（c1bc2d0）で既に解消済み。
- 2026-11-21 誤検知却下（T-05 update_part）: GET /message が返す parts は
  `Vec<MessagePart>`（`SessionMessage.parts`）で、update_part が `MessagePart`
  を要求するのは GET と対称で正しい。`message_v2::Part` は別経路の型で、
  API 契約違反ではないため todo から削除。
- 2026-11-21 R4 判断（MCP 同期警告の修正時）: ボディへ sync_warning を追加
  すると TUI の HashMap<String, McpStatusInfo> deserialize が壊れるため、
  親が固定文言ヘッダ x-mcp-sync-warning 方式へ変更（キー衝突・部分同期の
  文言不一致も同時解消）。生エラー・パスはログ/wire の双方へ出さない。
- 2026-11-21 R4 残存（plugin/session の修正時、記録のみ）: 明示削除が
  ストレージ失敗時も deleted:true を返し部分残存を放置し得る（API 契約変更を
  伴うため記録のみ）。init_global_replace は本番未使用で先勝ちが仕様。
  親が世代採番をロック取得後へ移動し、Installed 分岐のログも guard drop 後へ修正。
- 2026-11-21 R4 残存（入れ子キー警告の修正時、記録のみ）: mcp 直下の未知
  キーを完全除外するため `mcp.srvrs` のような誤記が server id として扱われ
  下位警告に誤記名が残る。provider スキーマの known 集合（baseURL/apiKey）が
  実際の serde フィールド（base_url/api_key）と不一致で警告されない。
  親がユーザー定義名の `*` マスクと有効な false 値の誤警告を直接修正。
- 2026-11-21 R4 残存（設定エラーの修正時、記録のみ）: キー除去プローブが
  ユーザー定義キー（agent 名等）を field path として出し得る点、キー数に
  比例する探索コストの点は未対応（設計判断・未測定）。親が read / file-reference
  エラーのフルパス露出を固定文言化して解消。
- 2026-11-21 R4 残存（overflow/心拍テストの修正時、記録のみ）: plugin の
  1ms ポーリングと 100ms グレースが極端なスケジューラ遅延で競合し得る。
  bash の心拍停止は子孫終了の代理指標で、metadata 失敗が 0 と丸められる。
  親がチャンク容量 128 を STREAM_CHUNK_BUFFER 定数で単一情報源化。
- 2026-11-21 R4 残存（テスト信頼性の修正時、記録のみ）: config の env ロックが
  2 テストモジュールで分離しているが変数名が衝突しないため実害なし。
  親が unwatch 負の検証で in-flight の遅延イベントを誤検知する問題を修正。
- 2026-11-21 cross-skill 集約（swarm125、2 担当・13 件、観点: 型境界/所有権 /
  テスト信頼性）: 親が T-01 の二重エンコードを read で事実確認（create は
  `Json<T>`、update は `Json<String>` で保存され decode が CorruptData）。
  高 1 / 中 7 / 低 6 を追記。既知の known flaky と同一原因は除外。
- 2026-11-21 R4 残存（設定ロード失敗警告の修正時、記録のみ）: 初期化前バッファ
  経路は本番では到達不能（全呼び出しが TRACING_READY 後）でテスト専用。
  直接 emit と replay でログ field 構成が異なる点、同一 cwd 重複を排除しない
  点も low で記録のみ。
- 2026-11-21 R4 残存（provider 警告/frontmatter の修正時、記録のみ）: frontmatter
  に不正値が複数ある場合、失敗フィールドが `<unknown>` にフォールバックする
  （値・本文は出ず、単一不正時は正しく特定できるため必須修正ではない）。
- 2026-11-21 R4 残存（graceful/警告 replay の修正時、記録のみ）: final flush の
  回帰テストが呼出回数のみで生エラー非露出を実際には検証していない。
  親が TUI の早期 return 時に停止シーケンスが飛ぶ問題と signal feature
  コメントの矛盾を直接修正。
- 2026-11-21 cross-skill 集約（swarm120、2 担当・19 件、観点: シャットダウン /
  設定検証と案内）: 親が 4 件の root を read で事実確認（graceful shutdown 不在、
  TUI abort、final flush 不在、設定警告の初期化前発行）、高 5 / 中 17 / 低 3 を
  追記。既知の PluginLoader::shutdown_all 未呼び出しとは別の指摘に絞った。
- 2026-11-21 R4 残存（永続化/境界の修正時、記録のみ）: auth.json が非アトミック
  書き込みで chmod も事後実行（途中失敗・権限露出の懸念）。ログアウト失敗時に
  静的ヘッダー併用サーバーへ古い OAuth マネージャが注入され得る。
  親が remove_oauth の戻り値をディスク削除成否のみへ修正し、再起動相当の
  回帰テストを追加。
- 2026-11-21 cross-skill 集約（swarm116、2 担当・20 件、観点: 定数整合 /
  エラー経路と回復）: 親が 5 件の根拠を read で事実確認し、高 5 / 中 23 /
  低 5 を追記。特に models.dev の「サイズ超過と警告しつつ利用」は矛盾が
  明確。設計判断が必要な fail-open 系は speculation と明記。
- 2026-11-21 R4 判断（移行 fingerprint の修正時）: loader の JSON 存在ガードに
  より旧 TOML の再移行は設計上行われない。R2 の fingerprint 追跡は無効かつ
  余分な再ロードを誘発したため R5 で OnceLock へ復元。既存 JSON を上書き
  する再移行はユーザー設定破壊のため採用しない。再レビューは自動修正 2 回
  目として省略。
- 2026-11-21 R4 判断（完了ログ/variant の修正時）: 完了ログの path/query が
  TraceLayer 既定スパンから出る指摘は今回の差分外（既存挙動）のため却下。
  実行時 request_id のテスト欠如・源码ガード依存は記録のみ。Mutex の await
  跨ぎは OnceCell generation 分離で修正済み。
- 2026-11-21 R4 指摘（認証通知/設定反映の修正時）: README の表で環境変数行が
  restart_required に現れる誤解を与える旨を指摘され、親が「PATCH 対象外」
  列へ修正済み。
- 2026-11-21 R4 残存（readiness/TUI env の修正時、記録のみ）: ping reason の
  分類が sqlx Display のサブストリング依存で、実 sqlite の BUSY/CORRUPT を
  通す統合テストが無い。RestoreTuiEnv のテストはローカル helper のみで
  run_tui 実経路のガード配置は未検証。
- 2026-11-21 R4 残存（loader warn/redact の修正時、記録のみ）: 複数語の機微値
  （"secret: ab cd ef"）は値の終端判定が曖昧なため 1 語目のみマスク。
  camelCase と OAuth 系キーの suffix 正規化は対応済み。誤マスク（token /
  bearer の非機微文脈）と suffix リストの漏れ（auth / passwd 等）は未対応。
- 2026-11-21 R4 残存（observability/dogfood の修正時、記録のみ）: redact の
  キー一覧が完全一致のみで client_secret / access_token 等を漏らし得る。
  rotation は本番 HTTP 経路へ未配線のまま（NOTE 明記）。restart_required の
  mdnsDomain と README の表が非同期。clap の Models.refresh は残存。
  親が 401 の旧契約 `error: "unauthorized"` を互換分岐で復元。
- 2026-11-21 cross-skill 集約（swarm109、4 担当・32 件、観点: dogfood /
  テストギャップ / observability / 状態ライフサイクル）: 親が high 6 件
  （SCHEMA_VERSION 2 vs 3、ProviderError の相関 ID 欠落、永続化失敗の
  サイレント化、restart_required の log_level 漏れ、PLUGIN_LOADER の
  OnceLock 固定、USER_GUIDE の debug agent 等）を read で事実確認し、
  high 12 / 中 15 / 低 6 を追記。前回観点と重複しないよう既知対応を
  プロンプトに明示した。
- 2026-11-21 R4 残存（Markdown 表/wrap_spans の修正時、記録のみ）: 列幅算出は
  UnicodeWidthStr（書記素考慮）だが切り詰めは UnicodeWidthChar（文字単位）で、
  ZWJ 絵文字等で基準が一致しない懸念（実害未確認・低優先）。
- 2026-11-21 R4 残存（Plugin/Todo 型の修正時、記録のみ）: types 側の
  TodoInfo/TodoItem は実利用がなく session の TodoInfo は未集約。TodoStatus/
  Priority の serde 正式表現が snake_case へ変化（Deserialize alias は旧形式も
  受ける、Serialize 側の旧形式互換は無し）。いずれも実害なし。
- 2026-11-21 R4 残存（MCP progress/OAuth の修正時、記録のみ）: remove_auth が
  prepare slot をロック中に削除でき、logout と並行した再 prepare で二重登録
  され得る（低確率・設計判断）。親が R4 high（transport ID 取り違え）を
  request_lock 直列化で修正、さらに auth store の read-modify-write 競合を
  write_lock で解消、server 側テスト 5 箇所をフローキー対応へ更新。
- 2026-11-21 R4 残存（stream/フックの修正時、記録のみ）: shutdown 回帰テストは
  観測用 task のみで実 trigger の abort は未検証。SSE の [DONE] 後に Inner while を
  抜けても外側 loop は継続し、接続を維持する上流では task が残る（既存挙動）。
- 2026-11-21 R4 残存（plugin/tool/mcp の修正時、記録のみ）: plugin と mcp の
  redactor が分立しておりマスク対象に差がある（共通化は設計判断）。両 redactor
  は key=value 形式のみ対応し key: value / JSON 形式は未カバー（doc で対象を
  明記）。local-llm は library 依存が無いだけで opencode.jsonc の MCP サーバと
  しては有効で、doc を実態へ修正済み。
- 2026-11-21 実装メモ（設定階層/retryable の修正時）: R4 が指摘した
  HOME/.opencode と OPENCODE_CONFIG_DIR の設定階層消失を load_project 側の
  明示読み込みで吸収。storage は意図的に非公開のため Cargo.toml へ
  publish = false を明記（schema 定数は pub(crate)）。
- 2026-11-21 R4 残存（設定キャッシュ/protocol/hook の修正時、記録のみ）:
  config_for の read→load→write に TOCTOU があり、同一 cwd の並行呼び出しで
  load_config が重複実行され得る（結果の整合性は保たれる）。担当外ドキュメント
  （CHANGELOG/MAPPING/investigation-final-report）に McpProtocol::Auto / probe
  未実装の古い記述が残る。
- 2026-11-21 実装メモ（リソース/ドキュメントの修正時）: task 担当が
  executor.rs の子 ToolContext が extra 空で作り直される旨を指摘。親が
  AgentExecutor に subagent_depth を追加し、SubsessionState 経由で子へ +1
  伝播するよう配線（実再帰経路でも上限が効く）。永続化復元側は depth=0。
- 2026-11-21 R4 残存（storage/mcp の修正時、記録のみ）: user_version=3 なのに
  messages.metadata/usage 列が欠ける不整合 DB は自己修復されない（エッジケース）。
  起動時 tolerant 一覧のコメント（session 破損はスキップ）と message 側 fail-loud
  の二層方針が矛盾。互換ラッパ read_all_or_default / get は fail-open のまま
  （doc で明記、deprecated）。
- 2026-11-21 R4 残存（config/wire/glob の修正時、記録のみ）: SSE の
  todo.updated ペイロードは旧値のまま（TUI は GET /session/{id}/todo 経由のため
  今回の退化は解消）。AgentColor::Custom("primary") 等組み込み名と衝突する
  文字列は新 wire では Primary 等へ復元される（常時文字列化に内在する制約）。
- 2026-11-21 検証メモ（リソース境界/ドキュメントの修正時）: workspace 全体の
  cargo test が初回のみ `secure_auth_store_behaviour` で failed（MCP auth file の
  env 競合）となったが、単体再実行と workspace 再実行で pass（flaky）。
  investigation-final-report の status を Superseded へ変更（OKF status enum 外、
  バリデータ導入時に要確認）。remotelimit 担当が変更を返さなかったため親が直接実装。
- 2026-11-21 R4 残存（config/API/ADR の修正時、記録のみ）: 正規化ロジックが
  opencode-config と server 側でミラー状態（長期的には pub 関数を共有）、
  PATCH の restart_required は plugin/watcher 等を未列挙。
- 2026-11-20 cross-skill 集約（swarm93、4 担当・38 件、観点: リソース上限 /
  API 境界 / ADR 整合 / 設定の実効性）: high 10 / 中 16 / 低 12 を追記。親が
  high 4 件（timezone の merge 欠落・AgentError 2 定義・SessionOps の
  async_fn_in_trait・ADR-0002 の always 記述）を read で事実確認。前回観点
  （wire / レンダリング / エラー伝播 / 依存）とは重複しないよう既知対応を
  プロンプトに明示した。
- 2026-11-20 R4 残存（ログ/health の修正時）: 3 件とも次ラウンドで対応済み
  （liveness の認証除外・InputRepository::ping() による O(1) readiness・
  削除失敗の WARN と失敗数返却）。
- 2026-11-20 R4 残存（health/ping/logwarn の修正時、記録のみ）: /api 配下の
  liveness エイリアスは認証除外されない旨を README へ明記（ルート 3 パスのみ
  無認証）。無認証 liveness が CARGO_PKG_VERSION を公開すること、
  CLI 起動待ちテストが 1 回の TCP read に完全なリクエスト行を期待すること
  （仮説・再現根拠なし）は未対応。
- 2026-11-20 R4 残存（high 11 件の修正時）: SSE 経路の生エラー漏洩は
  safe_prompt_failure_client_info 経由で修正済み。decode_stream_error の
  message 非 redact、MCP OAuth 本線の fail-open、question のクリック判定、
  wrapped_row_count の単語境界、session 側 serde 属性は次ラウンドで対応済み。
  残存は messages テーブルに metadata/usage 列が無く DB 往復で失われる問題
  （v3 マイグレーション要）のみ。
- 2026-11-20 R4 残存（stream/OAuth/レンダ 4 件の修正時、記録のみ）: OAuth
  callback の保存確認が has_stored_tokens の互換ラッパのまま、response_body
  preview と encode 側 Other が非 redact、引用符付き credential が session 側
  redact 正規表現で伏せられない、相関 ID がボディ読取失敗時に 'unavailable'
  へ落ちる。いずれも low・多層防御の問題で実害は限定的。
- 2026-11-20 cross-skill 集約（swarm88、4 担当・36 件、観点: wire 形式 /
  レンダリング / エラー伝播 / 依存 feature）: high 11 / 中 25 を追記。親が
  high 4 件（audit.toml の stale ignore・LSP feature 未配線・Google の key=・
  SessionStatus の PascalCase）を read で事実確認。前回観点（並行 / テスト品質 /
  UX / 設定運用）とは重複しないよう既知対応をプロンプトに明示した。
- 2026-11-20 R4 残存（テスト品質 8 件の修正時、記録のみ）: constant_time_eq の
  戻り値検証では定数時間性（短絡の有無）を検出できないため、テスト名とコメントを
  検証内容に合わせて改名し、実装・レビューで担保する方針へ変更した。
  TUI の STATE_DIR_LOCK は home.rs / prompt.rs のヘルパのみが参加し、
  app.rs / app_context.rs / session.rs の AppContext::new() テストは並行時に
  一時 OPENCODE_STATE_DIR を observe し得る（Drop ガード化も未対応）。
- 2026-11-20 R4 残存（config/UX/並行の修正時、記録のみ）: 更新 API は
  `.opencode/` と継承祖先設定を書き込まず、実効 `.opencode/opencode.json` が
  あるとパッチが次回ロードでシャドーされる旨を docs へ明記した。
  SSE Drop abort の回帰テストは tokio AbortHandle に is_aborted() が無いため
  二重 abort が安全なことのみを検証（実装の Drop abort は維持）。
  R4 の「{file:...} 側が不完全」という指摘は実コードと逆で、不完全だったのは
  {env:...} 側だった（子が実コードを確認して {file:...} を修正）。
- 2026-11-20 R4 残存（config/storage の修正時、記録のみ）: atomic write が
  親ディレクトリを fsync しないため、クラッシュ時にディレクトリエントリが
  失われる可能性（プロセス中断に対しては atomic、電源断永続性は未保証）。
  jsonc 再シリアライズでコメント/trailing comma が失われるトレードオフは
  doc コメントへ明記済み。server.rs の auth_data_dir は OPENCODE_DATA_DIR の
  サブディレクトリ規約が DB と異なる（scope 外・既存挙動）。
- 2026-11-20 R4 残存（high 10 件の修正時、記録のみ）: stream_message の
  AbortHandle 登録が spawn 後で、極短命タスクでは終了済みハンドルが残り得る
  （AbortHandle::new_pair で先に登録する設計判断が必要）。
- 2026-11-20 cross-skill 集約（swarm83、4 担当・38 件、観点: 並行性 /
  テスト品質 / UX / 設定運用）: high 10 / 中 26 / 低 2 を追記。親が high 4 件
  （DISABLE_* の is_ok、stream の prompt_locks 未取得、plugin trigger の
  RwLock 保持、InternalError の生文字列）を read で事実確認。前回観点
  （TUI 内部 / provider retry・rate-limit / codemode・local-llm・plugin host /
  ADR 整合）とは重複しないよう既知対応をプロンプトに明示した。
- 2026-11-20 R4 指摘（CORS/Renovate の修正時、記録のみ）: LEGACY_CORS_SEED は
  process-global static のまま残存（起動時シード専用、ServerState 生成後に
  pub fn set_cors_whitelist を再呼び出しても既存インスタンスには反映されない旨を
  doc に明記済み）。CLI 側の直接呼び出し移行は scope 外。
  plugin init_global / fetch-proxy も process-global のまま。
- 2026-11-20 R4 指摘（permission Always/TLS の修正時、記録のみ）:
  PermissionRequest.always（再利用候補パターン）が動的 allow の記録に使われず
  patterns（具体値）のみが記録される。UI が always をどう提示するかはローカルに
  契約が無く未確認。安全側の機能劣化であり、設計契約の確定が必要。
- 2026-11-20 R4 指摘（rotation/LazyLock/corpus の修正時）: 2 件とも対応済み。
  rotate_provider_key の doc comment に「HTTP 経路へ未配線」を明記し、
  AGENTS.md のクレート数も 21 に追随。once_cell は現役依存として維持、
  lazy_static は未使用のため 2026-11-28 に workspace.dependencies から削除済み。
- 2026-11-20 R4 残存（auth/llm/codemode の修正時、記録のみ）: キーローテーション
  は API のみ提供で server.rs の 401/429 検知・反映は未配線、再起動でプール消滅。
  CodeMode の同期 ToolHost では壁時計の完全強制不可（async 化が必要）。
  local-llm の同期 stdout flush が select ループをブロックし得る。
  CodeMode の timeout チェックが単一式中では行われない。
- 2026-11-20 R4 残存（plugin/provider の修正時、記録のみ）: verify_script が
  load_all 開始時の一度のみで spawn 直前の TOCTOU を覆えていない。deno が
  ローカルに未インストールのため plugin-host.ts の deno check / smoke test 未実施。
  load_all が検証失敗時に spawn しない統合テストが不足（単体テストのみ）。
- 2026-11-20 R4 指摘（CLI/session/docs の修正時）: 4 件すべて対応済み。
  docs/opencode-config.md の 55-57 行目（timeout マッピング済み）と 72-73 行目
  （timeout 未マッピング）の内部矛盾は「timeout 側は触らない」指示で未修正。
- 2026-11-20 R4 残存（TUI/retry/plugin の修正時、記録のみ）: App::drop の
  JoinHandle::join が SSE 読み出しタイムアウト（120s）までブロックしうる
  （blocking reqwest のため設計判断）。TS 側で auth.callback が失敗すると
  pending フローが TTL 10 分まで残存（再試行意図なら正常）。terminal::restore が
  run() と Drop で二重呼び出し（crossterm は冪等と推定）。Retry-After のキー比較が
  provider 側は大小文字無視・session 側は小文字完全一致（本番は小文字化され実害なし）。
- 2026-11-20 R4 残存（観測性/整合性 9 件の修正時、記録のみ）: Snapshot::revert は
  1 ファイル失敗でも他を復元する部分適用状態で Err を返す（all-or-nothing 化は
  設計判断）。ToolCallEnd.input が未参照のため Delta を出さないプロバイダでは
  不正 JSON を取りこぼす可能性（confidence 0.4、Delta 専用が前提）。
  README の -D warnings 主張は共通ワークフロー v1 の既定値に依存し未検証。
  docs/architecture.md:110-119 の検証コマンドも CI と不整合（scope 外）。
- 2026-11-20 R4 残存（Bash/Web/CI 8 件の修正時、記録のみ）: process group kill が
  外部 `kill` バイナリ依存で、最小コンテナ等で失敗すると無音フォールバックする
  （nix 等の syscall ラッパ導入は設計判断）。schedule 実行の失敗通知運用は
  docs/security-audit.md が scope 外で未対応。MSRV 1.97 は依存マニフェストの
  要求値から確定したが、cargo +1.97 check の実検証は未実施（現行 1.100 で green）。
- 2026-11-20 R4 残存（中優先 6 件の修正時、記録のみ）: SlashCommandPopup の
  クリック対応は次イテレーションで対応済み。書記素境界は std のみの実用近似で
  UAX #29 の完全規則（GB9c 等）に非対応。
  plugin protocolVersion は欠落時既定値 1 を許容（互換維持）。local-llm の
  ollama CLI が cobra の `--` を解釈する前提は外部確認していない。
  local-llm の直列リクエスト処理・CM-HOST-TIMEOUT は未対応。
- 2026-11-20 R4 残存（ストリーム構造化エラーの修正時、記録のみ）:
  encode_stream_error の Other バリアントが ApiError(String) へ平坦化され、
  status_code とバリアント種別が失われる（現状は非リトライで結果一致だが、
  将来 source 由来を retryable へ拡張するとストリーム経路だけ乖離する）。
  型定義が opencode-provider crate にあるため enum 拡張ではなく JSON
  エンベロープ方式を採用（下位互換維持）。
- 2026-11-20 R4 残存（provider 残存 3 件の修正時、記録のみ）: ストリーミング経路の
  Retry-After 未到達は次イテレーションで対応済み。get_oauth_token は本番コール元が
  無く実質デッドコード（起動時の bootstrap 検知は機能）。refresh 自動更新は未実装。
- 2026-11-20 R4 残存（新観点 high 8 件の修正時、記録のみ）: ADR1-TOKEN は
  トークン配布経路の再定義が必要で仕様変更のため未実施。OAuth 期限検知ヘルパが
  本番リクエストパスへ未配線（expires 単位は epoch ms と仮定で未確認、
  refresh 自動更新も未配線）。本番 HTTP ヘッダを api_error_with_headers 経由で
  渡すアダプタ置換は未実施（受け口と session 側配線のみ完成）。
  models.rs のフォールバック取得だけ共通 Client に未接続。
  TUI の q/Tab/Paste は純粋関数テストのみで handle_event 統合テストが無い。
- 2026-11-20 cross-skill 集約（swarm68、4 担当・38 件、観点: TUI 内部 /
  provider 共通基盤 / codemode・local-llm・plugin host / ADR 整合）:
  high 9 / medium 18 / low 11 を `## 未着手` へ追記。親が high 8 件の根拠を
  read で確認済み。P-01 は「リトライが一切働かない」は誇張で、
  ApiErrorWithStatus バリアントは 429/5xx を既にリトライ可と判定しているが、
  OpenAI 等が ApiError(String) へ平坦化している点は事実。
  ADR1-TOKEN は設計判断（トークン配布経路の再定義）を含むため要検討。
  重複: 旧 discovery の TUI HTTP/cost 系・plugin 信頼境界・SSE バッファ・
  SSE テスト・Litert/M-55 は既往項目として統合した。
- 2026-11-20 R4 残存（中優先 6 件の修正時、記録のみ）: 401 の error フィールドが
  文字列→オブジェクトへ型変更（旧クライアントが error を文字列比較していた場合は
  error.type への移行が必要）、CORS 許可ヘッダの明示列挙（リスト外カスタムヘッダは
  プリフライト拒否）、GET /worktree の 200+[] → 400/502 への破壊的変更。
  auth_decision の定数時間比較・is_auth_enabled の起動時固定化・
  instructions の presence 永続化は次イテレーションで対応済み。
- 2026-11-20 R4 残存（high 11 件の修正時）: うち 5 件は次イテレーションで対応済み
  （WebFetch 5MB 逐次強制、MCP HTTP/SSE 上限＋bounded、bash 行長制限、
  CLI log_dir None、server の summary 復元）。残存は以下のみ:
  - SessionRow の二層方針・sessions.metadata 列はともに対応済み。
    R4 残存: message_repo.list_for_session は依然 fail-loud（既存設計意図で scope 外）、
    LIMIT 適用後に破損行をスキップするため極端な件数では正常行が欠落しうる（実用上は limit=100_000 で影響小）、
    user_version=1 かつ metadata 列ありの中間状態 DB は未 commit のため非該当だが
    PRAGMA ガードは未追加、破損 metadata の list_children は未検証、
    wellknown の MutexGuard await 跨ぎは current_thread ランタイムで安全。
- 2026-11-19 R6 cross-skill 集約（swarm61、7 担当・68 件）: high 11 / medium 34 /
  low 9 を `## 未着手` へ追記。重複・却下は以下:
  - 却下: docs/README.md:49 の PTY リンク（R1-TS05-04）は前回意図的に
    opencode-server.md へ変更済みで opencode-pty.md は stub 化している。
  - 既知: ADR-0008 の opencode-pty カバレッジ行（履歴スナップショット）、
    {file:...} 重複時のコメント判定（R1-AR01-05、メモ済み）、worktree list の
    unwrap_or_default（R1-AR07 は低として重複登録）、Litert スタブ（既知 L-09）、
    Bedrock 完全 eventstream デコーダ（既知 M-55 残存）、TUI /lsp /formatter の
    501 到達不能分岐（既知 501 終点）、@v1 タグピン（AGENTS.md 方針）、
    MCP discovery の URL 未検証（swarm57 で既知）、20ms flaky テストと
    SSE bind 失敗 pass（既知）。
  - 事実確認: 親が `/model` no-op、logging init 無音化、SessionRow fail-open、
    AgentRegistry 握り潰し、transport Content-Length、DNS rebinding、ログエスケープ、
    README:142 の 22-crate を read で確認済み。
  - プロファイル: 無制限（hy4-flash-free）、並列度 7、深度 1、全 7 件が正常完了。
- 2026-11-19 R4 残存（認証/設定 3 件、記録のみ）: `parse_no_auth` が CLI と server に
  複製（共有化は公開 API 追加の判断が必要）、wellknown の `is_safe_env_key` が
  BASH_ENV / NODE_OPTIONS / HTTP_PROXY 等を許容（許可リスト方式の検討課題）、
  `redact_token` が先頭 4 文字と長さを info ログへ出力（生成トークンは 43 文字で
  実害限定的）。TUI の実起動を伴う end-to-end 警告テストも未追加。
- 2026-11-19 R4 残存（設定/CI/ドキュメント 3 件、記録のみ）: CLI main.rs:1939 が
  `is_ok()` 判定で fail-open（server と挙動矛盾。認証強制自体は server 側が行うため
  バイパスは起きず誤通知のみ）、起動時警告が CLI と server で二重、
  警告文が `OPENCODE_NO_AUTH=1` ハードコード（true/yes も受け付けるため不一致）、
  README:158-163 の検証コマンドが CI ゲートと不整合、
  共通ワークフローの extra_gates 複数行実行は CI 初回ログで確認必要。
  履歴文書（cross-review-report-2026-11-17.md:22 の「22 crate」、
  adr-0008:118 の opencode-pty カバレッジ行）は履歴スナップショットとして保持。
- 2026-11-19 discovery（swarm57、観点: セキュリティ/CI/テスト）27 件。対応済み 3 件:
  PermissionEngine の deny 優先化、MCP OAuth ストアの 0600 atomic 化、
  plugin キャッシュ deps の再検証。残存（要 triage、優先度順）:
  - **high/medium**: plugin auth bridge の provider 名キー後勝ち上書き、
    provider/plugin OAuth callback の CSRF state 欠如、MCP discovery の URL 未検証
    （SSRF・平文 token_url）、OPENCODE_NO_AUTH の fail-open 判定（値を見ない）、
    plugin spawn 失敗の握りつぶし、McpToolRegistry full_name の名前空間衝突、
    Bearer 比較の定数時間化。
  - **medium（設定/CI/ドキュメント）**: opencode-pty 削除後のドキュメント未追随
    （22→21 crate、arch/README/MAPPING）、all-features ゲートが check のみ、
    attach -p/--password と run --thinking が no-op、CI master 固定と AGENTS.md の
    main drift、{file:...} コメント判定の誤判定、well-known キャッシュのトークン
    再注入漏れ、experimental.todo のサイレント破棄、MCP timeout ドキュメント stale。
  - **medium（テストギャップ）**: MCP transport のエラー/境界分岐、custom_fetch
    レジストリの poison/並行、TUI terminal init の部分初期化リーク、
    InputRepository::claim_pending の並行 CAS、Storage::new 接続失敗経路。
  - 既知残存: MCP OAuth ストアの read-modify-write 競合（Mutex 化）、
    汚染済み node_modules の purge、approved パスは hook を通さない（既存仕様）。
- 2026-11-19 discovery 新規候補（swarm51）: high 2 件（session の UTF-8 境界 panic、
  apply_patch の stale 破壊）は対応済み。残存（要 triage）:
  - **medium**: openrouter.rs の unwrap、glob/grep の symlink 権限すり抜け、
    worktree.rs の detached HEAD 除外、PermissionBroker/QuestionBroker の pending
    残留と false success は対応済み。残存は multiedit の逐次書き込み部分適用のみ。
  - **low**: すべて対応済み（PTY cursor、replace_all、metadata エラー、
    util の follow_links、SseLineBuffer の 16 MiB 上限、limit クランプ 5000、
    `parse_bool_arg` / `parse_usize_arg` の `crate::tool` 共通化）。
    R4 残存: 16 MiB 超の単一チャンクは extend_from_slice 前に一時確保される、
    上限ドロップ境界でマルチバイトが分断され lossy になる（いずれも病理的ケースで
    実害未計測）。`SessionFilter.limit` は list_filtered へ適用済み。
  - 2026-11-19 対応済み: `*** Update File:` と `@@` hunk のパース、`*** Move To:` の
    全文置換（Add-only hunk を Move に転用しない）を実装。宣言行数との突き合わせで
    カウント検証を強化（R4 の指摘を R5 で修正）。
  - 残存: truncate_bytes が prompt.rs/summary.rs に重複（DRY）、
    末尾改行が Update で失われる（既存仕様の可能性）、同一 path の複数 FilePatch
    が先の変更を上書き、new_start 整合性は debug! のみ。
    hunk 本体の接頭辞なし行がノイズとして無視される（正当行の取りこぼし可能性）、
    裸 `@@` 連続時に old_start を直前 hunk の末尾と仮定（隙間のある正しいパッチが
    拒否されうる）、`@@ -1 +1 @@` の行数省略形は本文から算出する寛容性を採用。
  - 2026-11-19 R4 残存: glob/grep を `follow_links(false)` にしたため正当 symlink
    配下のファイルが検索結果から消えた（権限モデルを変えず最小修正を優先）。
    同種の follow_links(true) が read.rs:327 / ls.rs:158 / skill.rs:161 /
    util/filesystem.rs:112 に残存（別タスク）。Broker の pending map は std Mutex
    化で Drop ガードを実装。API クライアントから見た配信失敗時の 404 は意図どおり。
- M-55 R4 の残存（2026-11-19、記録のみ）: 完全な eventstream フレームデコーダ
  （preamble length / prelude CRC / message CRC）は未実装で、既知 7 キーの JSON テキスト
  検索ヒューリスティックを維持。未知イベント（modelStreamErrorException 等）が
  サイレント破棄されエラー伝播しない、キー直前の `{` 起点がテキスト内 JSON で
  境界ずれしうる、既知キー無しストリームでバッファが無上限に伸びる可能性。
  try_unfold 状態遷移の直接テストも未追加。実フレーム検証は external 送信不可のため未実施。
- H-13 調査（2026-11-19、swarm-coding R2）: 推奨は**イベント駆動・差分同期**
  （server に since/version ベースの増分メッセージ API、SSE の message.updated を
  トリガに 2 秒の全件 get_messages を差分適用へ）。背景の「Tick 2 秒」は不正確で
  TICK_RATE_MS=16、2 秒は session 同期ゲート、5 秒は aux 同期ゲート。常時 501 の
  list_skills/lsp/formatter を 5 秒ごとにポーリングする無駄は副作用なしで除去可能。
  spawn_blocking は TUI に Tokio runtime が無く直接用いられない。未計測で体感は speculative。
- M-04 調査（2026-11-19、swarm-coding R2）: 推奨は**現状維持**。StreamError(e.to_string())
  20 箇所は reqwest::Error の source を失うが、既存バリアント流用は retry/表示意味論が
  変わり回帰。新規 StreamErrorWithSource を追加すると non_exhaustive でない enum の
  下流網羅 match を破壊しうる。InvalidArguments(serde_json) 14 箇所は source 利得が低い。
- M-11 R4 の残存（2026-11-19、記録のみ）: `add_sse` の OAuth 注入は実装済みだが
  `RemoteMcpConfig` に transport 選択肢が無く server `connect()` は `add_http` のみ。
  SSE リモートをサポートするなら transport 指定を追加して `add_sse` を選択する。
- M-11/P-04 R2 の残存（2026-11-19、記録のみ）:
  - MCP OAuth のストアは env グローバル free function ＋ static OnceLock マネージャで
    DI ポイントが無い。テストは env 書換＋static Mutex で直列化しており並列不安全。
    AuthStore trait 注入 or manager 単位パス保持は ServerState 移行とセットで判断。
  - discovery.rs は http_client() が private 固定で注入点なし、dev-dep 未整備。
    server 側 mcp_oauth.rs:1128-1241 に axum 実 HTTP モックがあるため DRY に注意。
  - provider_integration.rs の std::net モックは 1 接続 1 ショットで discovery の
    複数リクエスト/path 分岐にそのまま使えない。bind 失敗 SKIPPED は false green。
  - P-04 は「bootstrap 変換済み／transform 未配線／reasoning 破棄／provider 非対応」
    と定義を再設定。一括 transform 置換は wire 回帰リスクで見送り。
- L-16/18/19 R4 の残存（2026-11-19、記録のみ）:
  - リトライ上限到達時にキュー項目が pending/processing のまま残り、再起動時の
    reset_processing/resume まで同一セッションの後続キューがブロックされうる
    （retry_queued_prompts は session_id しか持たず queue_id を mark できない）。
  - `chat_stream(request).await` の確立中は abort/closed と競合していない（転送ループ
    の select! はアイドル中をカバー）。上流 HTTP の実停止効果は provider の Drop に
    依存し speculative。
  - attempt 伝播チェーンの統合テストが無い（算術テストのみ）。InputRepository を
    差し替えて連続失敗させ、上限で打ち切り・成功でリセットを検証する別タスク。
  - GitEvent::IndexChanged の doc を「`.git` 配下の任意の変更」へ修正済み。
- L-10〜17 R4 の残存（2026-11-19、記録のみ）:
  - `truncation.rs:16` に同種の `floor_char_boundary` が既に存在。grep_tool.rs と
    read.rs にもローカル実装を置いたため 3 重複。共通化は別タスク候補。
  - スキーマを `type:number` → `integer` に変更したため、浮動小数表記（2000.0）を
    送るクライアントは影響を受ける（整数リテラルは従来どおり）。
  - delete_message の 404 化、CORS の localhost port 省略許可はいずれも他ホストを
    緩めていない。DNS rebinding 対策（Host ヘッダ検証）は別途検討課題。
- M-61〜66 R4 の残存（2026-11-19、記録のみ）:
  - `Storage::new`（lib.rs:31）は `after_connect` を適用せず FK cascade が無効なまま
    （Database::new/in_memory は有効）。セッション単位 writer 直列化は実装済み。
  - FK 有効化により `InputRepository::enqueue` が未永続化セッションで失敗しうる
    （routes.rs:2491-2522 はメモリ上の存在しか確認していない）。
  - `remove()` は replace_for_session で全行再挿入するため生存行の created_at が更新される。
  - `MessageRepository::replace_for_session` の破損行チェックはトランザクション外で TOCTOU。
  - watcher は unwatch/stop が event_last_seen をクリアせず再 watch 直後イベントが抑制される。
    debounce キーが PathBuf のみで種別を区別せず Remove→Add が失われうる。
  - writer_locks レジストリはセッション終了後に削除せずセッション数分だけ増える。
- M-60/M-64/M-67 R4 の残存（2026-11-19、記録のみ）:
  - 既存ブランチが元リポジトリ/別 worktree でチェックアウト済みの場合、
    `git worktree add <path> <branch>` は git 側で拒否される（修正前も別エラーで
    失敗しており回帰ではない）。`WorktreeError` の区別化は別タスク。
  - edit の存在確認エラーを `map_err` + `?` で伝播したが、write.rs:104 は
    まだ `try_exists().unwrap_or(false)`（M-58 の同一弱点）。別タスク候補。
  - edit の Err 伝播テストは NUL パスに依存（Linux では決定的、他 OS で不安定なら
    注入可能な存在確認リファクタへ差し替え）。
- M-56〜59 R4 の low/info 指摘（2026-11-19、記録のみ）:
  - responses.rs の reqwest 経路で `flush()` 未呼び出し（改行なし末尾行は旧実装も
    実質未処理のため機能回帰ではない）、CRLF が LF へ正規化（フレーム解析は等価）。
  - find_files の broken symlink が list_files と分類不一致、不正 type は後方互換のため
    未指定扱い（`limit` の serde エラーとは方針差）。
  - write.rs の `try_exists` が Err を `unwrap_or(false)` で丸め、権限エラー時に
    既存ファイルを新規扱いする経路が残存。
  - custom fetch 経路（`CustomFetchChunkStream<Item=Result<String,_>>`）は生バイトを
    保持できず UTF-8 分断問題が残存（型変更が必要な別タスク）。
- H-26 R4 の low 指摘（2026-11-19、記録のみ）: `checkout_failure_is_missing_path`
  の分類関数単体テストのみで、`revert_with_ls_tree` を通した「他理由失敗時に
  ls-tree/削除を行わない」フローは未固定。checkout 実行を注入する fixture で
  ファイル残存を検証するテストが別タスク候補。
- M-11 R4 の low 指摘（2026-11-19、記録のみ）: 既存 reassemble 系テストは
  SseLineBuffer と各 `parse_*` を直接呼ぶだけで try_unfold の pending/exhausted
  キューイングを通さない。vertex/together/vercel/xai には UTF-8 途中分割/CRLF の
  再組立テストが無い（他 12 ファイルにはある）。共通 `bytes_stream` モック
  ハーネスの整備を推奨。
- M-05 の R4 誤検知（2026-11-19、親が grep で confirmed）: R4 は
  「TodoWriteTool の session_id 引数が他セッションの TODO を上書きできる」と
  指摘したが、tool/todo.rs:178 の `ctx.do_todo_update(new_todos)` は session_id を
  取らず ToolContext.session_id（正しいセッション）がコールバックへ渡る。
  input.session_id は ask_permission のみに使用。却下。
- M-05 調査結果（2026-11-19、swarm-coding R2）: 推奨は**最小配線を入れる**
  （現状維持は不可）。todowrite が成功を返すのに ToolContext の
  with_todo_update/with_todo_get が本番未注入で状態が消え、todoread は常に空、
  GET /session/{id}/todo も常に空配列（ServerState の TodoManager 保持は既に
  済みだが update() の本番呼び出し 0 件）。TUI の session_ctx.todos にも
  populate 経路が無く、server→TUI の todo イベントも未定義。
  最小配線は session/prompt.rs（コールバック注入）＋server/routes.rs（broadcast）
  ＋tui/app.rs・session_context.rs（イベント受信）の 4 ファイル・80〜150 行
  （見積りは speculative）。DB 永続化・CLI 実コマンド・TodoStatus 3 重定義は
  後回し。tool.rs 単独の global static は M-21 方針に反し却下。
- M-11 調査結果（2026-11-19、swarm-coding R2）: provider の統合テスト 8 件は
  registry / 純粋ビルダーのみで chat/chat_stream を一度も呼ばない。HTTP モックは
  新規依存不要で std::net::TcpListener + std::thread の 1 ショットが最小。
  推奨次の 1 件はAnthropic chat_stream の SSE 分割フレームテスト＋バッファ修正
  （base_url 注入が既存で本番変更なし、既知残存 H-19 を実 HTTP 境界で潰せる）。
  同一の per-chunk lines() パターンは 15 アダプタに重複。OAuth callback の E2E は
  ストア注入方針が未確定で後回し（discovery.rs の HTTP テストは別件として残す）。
- M-17 調査結果（2026-11-19、swarm-coding R2）: 推奨は「ファサード先行・段階的
  pub(crate) 化」。transform（session/prompt.rs の import 1 行）と registry
  （cli/main.rs の import 1 行）は即時縮小可能。bootstrap / skill は
  ファサードへ未再エクスポートの型があるため追加が必要。provider 実装 12 モジュール
  は意図的な公開 API として pub 維持（意図は speculative）。他ファイル変更を伴うため
  実装は別タスク。
- M-38 調査結果（2026-11-19、swarm-coding R2）: 推奨は「/stream の chat_stream().await
  を tx.closed() と tokio::select! で競わせる」（routes.rs 1 ファイル・5〜10 行・低
  リスク、既存 biased select と同パターン）。provider 側に上流キャンセルの既存 API は
  無く、CancellationToken 追加は 25 実装以上波及で高リスクのため非推奨。/prompt は
  fire-and-forget 契約上クライアント切断検知手段が無く対象外（明示 abort は既存）。
  reqwest future drop による上流停止効果は speculative。
- 子エージェントの誤記（2026-11-19、swarm-coding R4 が発見、親が grep で confirmed）:
  M-46 調査担当は「/prompt は StreamProcessor を駆動する」と報告したが、
  `StreamProcessor::new()` の参照は llm.rs:1873 のテストモジュールのみで本番配線 0 件。
  実際は `prompt_with_update_hook` → `prompt.rs::loop_inner` → `provider.chat_stream()`。
  MAPPING.md の誤記は R5 で修正済み。子のレポートは仮説として事実確認する好例。
- M-46 調査結果（2026-11-19、swarm-coding R2）: 推奨は「現状維持＋ドキュメント
  明記」。/stream と /prompt はレスポンス契約（SSE vs JSON＋broadcast）、
  system prompt、tools/権限、StreamProcessor、キャンセル、永続化、キューがすべて
  異なり、経路統合は破壊的変更（5〜7 ファイル、見積りは speculative）。
  M-38 で AbortHandle 保持が既に見送り済みで、H-10/H-11 未完領域への変更もリスク。
  最小 follow-up は MAPPING.md と stream_message の doc comment に
  「agent/tool なし・生 chat_stream・/prompt と品質/課金が異なる」と明記すること。
- P-01 調査結果（2026-11-19、swarm-coding R2）: 「サーバ↔クライアントの不一致」は
  存在せず（両者とも /api なし）、不一致は upstream の /api/... 契約との間にある
  （upstream 側はローカル間接引用のみで speculative）。推奨は routes.rs の router を
  api_routes() へ切り出し既存ルートを維持したまま `.nest("/api", ...)` を追加する
  A 案。クライアント変更は不要。follow-up: session_id_from_path() の /api 対応、
  "/" の web_index を /api 下に置くかの方針、upstream 126 パスの直接照合、
  todo.md:156-161 と docs/investigation-final-report.md の根拠行更新。
- M-47 の残存（2026-11-19、swarm-coding R4 が指摘、未修正）:
  - 2026-11-19 調査（swarm-coding R2）: 推奨方針は `opencode_permission::evaluate`
    に read かつ dotenv 保護対象（`.env` / `.env.*` / `*.env`、`.example` は除外）なら
    Ask を返す不変チェックを追加（ruleset.rs:79-91、約15-30行）。contains を使わない
    精密 matcher で過剰一致も同時解消し、explore の `read * = Allow` とユーザー
    wildcard allow による上書きも順序に依存せず防ぐ。**ただしユーザーが明示許可した
    .env を読めなくなる政策変更を伴うため、実施には判断が必要**。
    既存テスト agent.rs:1216-1218（secrets.env.local = Allow）の期待値更新が必要。
    target が `*` にフォールバックする経路（../.env 等）は残存。
  - ビルトイン `*.env.*` は contains 一致のため `src/app.env.mock` 等も Ask に該当し
    executor では PermissionDenied になる（過剰一致）。
  - `.env` 保護は default_ruleset のみで、explore エージェント（`read * = Allow`）や
    ユーザー設定の wildcard allow には上書きされる（全エージェントで保証されない）。
  - `wildcard_match` は `src/*.rs` のような中間 `*` をリテラル扱いし、絶対パスも
    `src/*` に一致しない。設定ガイドとテストで未カバー。
  - symlink による脱出は構文的な `..` 解決のみで未対応（新規ファイル作成時に
    canonicalize が失敗するため、祖先 canonicalize＋tail 結合のハイブリッド案）。
  - 文字列判定の FreeUsage 検出は誤検知の余地があり、旧「add credits」案内も弱化。
    構造化フィールド照合と専用エラー型導入が望ましい。
  - `docs/opencode-provider.md:37` が削除済み with_retry API を記載（低優先）。
- M-44/M-45/M-50 の残存（2026-11-19、swarm-coding R4 が指摘）:
  - 2026-11-19 対応済み: CLI 統計の placeholder を撤去し Cost unavailable 表示へ、
    固定値ハンドラ 5 件（list_commands / get_global_config / list_tool_ids /
    list_tools / get_doc）も 501 化済み。TUI 旧レスポンス型も削除。
  - 残存: 実コスト表示には TokenUsage への total_cost 追加と storage/session の
    書き込み経路変更が必要（スキーマ変更、別タスク）。
  - 新規 501 テストはハンドラ直接呼び出しで、router() を通す HTTP 層の検証は未実施。
  - summary/metadata の永続化はスキーマ変更を伴うため別タスク。
- M-43 の残存（2026-11-19、swarm-coding R4 が指摘、却下/未修正）:
  - Linux の PTY master は EOF が EIO（Err）として表面化することがあり、
    `Ok(0)=Exited / Err(_)=Error` の二分だと正常終了が error と報告され得る
    （confidence medium）。実 PTY での確認が必要なため推測に基づく分類変更は避けた。
  - `spawn_blocking` の `reader_handle.abort()` は実行中スレッドを停止できず、
    kill() が read() を解除するまで削除後も broadcast が続く（コメントは実態どおり修正済み）。
    完全停止には shutdown フラグ＋JoinHandle await が必要。
- H-19/H-21/H-22/H-23/H-25 の残存（2026-11-19、swarm-coding R2/R5 が申告、未修正）:
  - `anthropic.rs` は bytes chunk 単位で `lines()` を切るため SSE フレームが chunk を
    またぐと取りこぼす。今回は現状維持（従来と同等の空 TextDelta プレースホルダ）。
  - サブセッションの深さ上限は未実装。`SubsectionState` への depth 追加と
    ポリシー決定が必要なため提案のみ（禁止ツールの伝播は union で維持）。
  - OAuth `refresh_token()` のトークンリクエストにも RFC 8707 の resource を付与すべき
    （今回は start_auth / finish_auth のみ対応）。resource の永続化も未対応。
- `is_retryable` と `parse_api_call_error` の既存差異（2026-11-19、swarm-coding R4 が発見、
  却下）: openai 系 `ApiErrorWithStatus(404)` は is_retryable 側が非対象
  （429/500/502/503/504 のみ）とし parse 側が retryable=true とするが、
  `test_openai_retryable_404` が意図を固定しており本次差分以前から存在する設計差異のため
  H-16 では対応しない。ポリシー一元化は別タスク候補。
- H-24/H-15/M-54 の残存リスク（2026-11-19、swarm-coding R4/R5）:
  - DNS rebinding（WebFetch の検証時と実際の接続時で DNS 解決が別）は既知残存。
  - パス検証と書込みの間の TOCTOU（symlink 差し替え）は残存。R4 指摘は却下
    （検証時点の canonical パスを使う現設計で、完全対策には書込み直前の再検証が必要）。
  - apply_patch の Add の移送元は `is_external_path` を直接呼ぶため、新規ファイルが
    project_root 内でも external_directory が要求される（M-54 より前からの既存挙動、
    R5 スコープ外）。`is_move_target_external` と同じフォールバックを適用する候補。
- swarm review+discovery（2026-11-19）で採用見送った指摘:
  - `external_directory.rs:61-72` の prefix 比較は誤検知（絶対パスは H-02 で
    `Path::starts_with` のコンポーネント比較へ修正済み）。ただし相対パス `../` の
    無条件許可は残存しており、H-02 のフォローアップ候補。
  - `AgentSelectDialog::set_agents` の選択未リセット、`ThemeListDialog::new()` の
    Some(0) 初期化は現挙動をテストで固定済みで実害なし（各 R2 エージェントの記録）。
  - core `Bus` の未配線・削除判断（方針 A/B）は設計判断待ちのまま M-20 に記録済み。
  - `/api` prefix（P-01）、generate（P-02）、upstream parity（P-07）は既存 todo と重複。
  - performance / scale 系の指摘は測定根拠が無いため todo 化せず保留。
- 単一メッセージ応答のキー不一致（2026-11-18 発見 → 2026-11-19 親がコード追跡で解消）:
  `routes.rs:2264-2269` の `get_message` は `"sessionID"` / `"createdAt"` の手組み
  JSON を返すが、TUI が呼ぶのは `list_messages`（routes.rs:1094、server 側 MessageInfo
  の snake_case を Vec で返す）のみ。TUI の `get_messages` はこれを正しく受け取れる。
  双方向の wire format をテストで固定済み（server 2 件 / TUI 1 件）。実害なし。
- `PermissionType::from_permission_str`（2026-11-18、swarm-coding R2-C が発見、未修正）:
  `ExecuteCommand` / `NetworkRequest` に対応する arm が無く、これら 2 バリアントは
  直接構築でしか到達できない。サーバが `"execute_command"` 等を送る想定なら
  マッピング追加を検討（現挙動はテストで固定済み）。
- `AgentSelectDialog::set_agents`（2026-11-18、swarm-coding R2-C が発見、未修正）:
  選択インデックスをリセットしないため、新リストが現在選択より短いと
  `selected_agent()` が None になる。現挙動はテストで固定済み。ThemeListDialog::filter()
  のように 0 / None へクランプする修正は別タスク。
- `session_text.rs:69-73` の到達不能コード（2026-11-18、swarm-coding R2-C が発見、未修正）:
  `visible_count = if collapsible && collapsed { preview_lines } else { ... }` は同条件が
  48-56 行目で早期 return するため到達不能。動作影響なし。単純化は別タスク。
- `Router::default()` の history 空問題（2026-11-18、swarm-coding R4 発見 → R5 修正済み）:
  `#[derive(Default)]` を `impl Default for Router { Self::new() }` へ変更し、
  `default()` も `new()` と同じ history=[Home] を返すよう解消済み（回帰テスト 1 件追加）。
- serde wire format 不整合（2026-11-18、types-data-test-worker が発見、未修正）:
  `PartType` は `rename_all="camelCase"` がタグ値のみに効き内部フィールド（tool_call_id /
  is_error 等）は snake_case のまま。`SessionStatus` は sqlx rename のみで serde は
  PascalCase（"Active" 等）、`MessageRole` も PascalCase。上流仕様との照合が必要
  （M-02 の共有型整理と関連）。現状はテストで固定済み。
- グローバルTODO: `~/.config/opencode/todo.md`（複数プロジェクト横断のタスク用）。
- クロスレビュー方法: 5 回 × 4 観点 = 20 レビュア（read-only）＋第 6 回で重複排除とコード照合（6 バリデータ）。95 件 → 66
  グループ（High 14 / Medium 38 / Low 14）、false-positive／unconfirmed 0 件、「要確認」6 件。
- 妥当性検証で修正した主張: executor の Ask→Deny 変換（M-01）、`session/todo.rs:186`
  のテスト呼び出し（M-05）、`external_directory.rs:39` からの `is_within_project` 呼び出し（H-02）、
  plugin-host.ts の実パスは `host/`（H-03）。
- 秘密情報は値を記録しない。`.env:1` の PAT は未追跡・履歴なしで、有効性と漏洩の有無は未確認。
- 詳細な根拠・検証ログ: `docs/cross-review-report-2026-11-17.md`。
- 残タスク調査の詳細: `docs/investigation-final-report.md`（延べ 10 エージェント、
  重複吸収後に P-01〜P-08 を追加）。cross-review の H/M/L と重複する項目
  （experimental placeholder・MCP list_changed・未配線コード・LiteRT・CI ゲート・
  ドキュメント数値）は既存項目を優先し、P-* は新規発見のみを記録した。
- M-21 調査（2026-11-18、static-auditor）: ServerState 外 static 10 種を洗い出し。
  P0 は CONFIG_STATE と TUI キュー群の state 化（CONFIG_STATE は後始動インスタンスが
  設定を上書きする共有バグ）、P1 は SESSION_RUN_STATUS/PROMPT_LOCKS・PTY_MANAGER・
  TODO_MANAGER（M-20 と連携）、MODEL_VARIANT_LOOKUP は不変キャッシュで移行不要。
- ベースライン検証（2026-11-17）: `cargo check --all-targets` /
  `cargo clippy --workspace --all-targets -- -D warnings` /
  `cargo test --workspace --all-targets` すべて exit 0。レビューエージェントはコードを変更していない。

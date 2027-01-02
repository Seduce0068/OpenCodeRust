---
type: Reference
title: "公式 OpenCode と Rust 実装のマッピング"
description: "upstream packages と OpenCodeRust crate の対応、欠落領域、命名差を記録する。"
status: Current
tags:
  - mapping
  - compatibility
  - roadmap
verified:
  by: dsh
  at: "2026-11-19T07:33:31+09:00"
updated: "2027-01-02T19:27:08+09:00"
---

## 文書の位置付け

upstream checkout (`github.com/anomalyco/opencode` @ `941e71d`、2026-08-10)
に対する 2026-10-18 時点の対応調査である。掲載した対応と欠落は checkout の
path で確認した事実に基づく。Rust 側の実装状況は workspace とテストにより
2026-11-16 および 2026-11-19 時点で再確認した。旧版の初期計画
(specs/ 前提) は git 履歴を参照。フェーズ計画は [ALIGNMENT.md](ALIGNMENT.md)。

## upstream の構造前提

upstream は v1 monolith (`packages/opencode/src/*`) と v2 engine
(`packages/core/src/*`) の二層で、`packages/` は 32 ディレクトリ
(baseline `941e71d` 時点)。Rust 側の crate 分割は v1 の subsystem 構成と
概ね 1:1 で対応する。

2026-11-16 に `dev` の `packages/` を確認したところ 34 ディレクトリで、
`ai` / `app` / `data` / `desktop` / `identity` などが追加されている。
これらとの対応調査は未実施。

## 対応 (高確度)

| upstream | Rust 側 |
| --- | --- |
| `opencode/src/{session,tool,agent,...}` | 同名 `opencode-*` crate |
| `packages/cli` | `opencode-cli` |
| `packages/server` | `opencode-server` |
| `packages/tui` | `opencode-tui` (別実装: ratatui) |
| `packages/llm` | `opencode-provider` |
| `packages/schema` | `opencode-types` |
| `packages/plugin` | `opencode-plugin` |
| `packages/core` (v2 engine) | `opencode-core` ほか (責務別) |

v1 `opencode/src` の subsystem (`agent`、`session`、`tool`、`permission`、
`lsp`、`mcp`、`storage`、`config`、`command`) は同名 crate に存在する。`pty` は
独立 crate を廃止し、`opencode-server` の `PtyManager` に統合済み。

## 欠落・未分化の領域

未実装または対応層が未分化の主な領域 (重要性順):

1. `codemode` — parser基盤、対応構文検査、値境界、実行制限、同期評価器、
   stdlib (Date/Map/Set含む)、同期tool境界、期限監視、実行API
   (`opencode-codemode`)。非同期実行と host呼び出しを中断する timeout は
   未実装。RegExp (`fancy-regex` による lookaround 対応)、URL /
   URLSearchParams、`String.normalize` は実装済み
   (2026-11-16 時点、commit `bf8c62a` ほか)。
2. `protocol` / `client` / `httpapi-codegen` — 権威 HTTP 契約と生成
   client 層が未分化 (Rust は `opencode-server` の routes が唯一の面)。
   upstream の「`groups/` 36 ファイル、HTTP パス 126 種」は
   `.cache/investigation/round3-upstream.md:25,150` の間接引用のみである
   (`docs/investigation-final-report.md` は数値の出典ではない)。参照先 git object は
   ローカルに無く直接照合は `external_required` (未検証)。ローカルの
   `.route()` 呼び出しは 109 件 (`crates/opencode-server/src/routes.rs` 実測) だが、
   upstream の HTTP パス数とは同一指標ではないため比較しない。
3. `sdk` / `sdk-next` — JS SDK がない。
4. `function` (cloud sync) と v1 `opencode/src/sync` — 同期基盤がない。
5. `http-recorder` — HTTP/WS リプレイによるテスト基盤がない。
6. `opencode/src/acp` — Rust は外部 ACP ブリッジ起動のみ (HTTP fallback)。
7. v2 `core` の policy / location / integration / credential /
   observability 層 — 対応 crate がない。
8. `/experimental/*` (analyze / generate / refactor / test) — Rust サーバーでは
   未実装であり、2026-11-18 以降は 501 Not Implemented を返す
   (`opencode-server` の routes)。以前の `"accepted"` placeholder レスポンスは廃止。
   区別: `/experimental/generate` はハンドラが登録されているが未実装応答の 501
   (`routes.rs:6900, 6992-6993`)。未登録サブパス
   `/experimental/generate/{text,image,decisions}` 等は fallback
   (`routes.rs:198-205, 279`) が 404 を返す。
   どちらも実処理を提供するハンドラ実装ではない (parity ではない)。
9. LiteRT-LM プロバイダ — ネイティブ FFI が未リンクで推論不可。2026-11-18 以降は
   `bootstrap.rs` が `litert` を登録せず、`LITERT_MODEL_PATH` / `LITERT_BACKEND`
   は無視される（feature gate なし、FFI 実装後に再有効化が必要）。

## 設定スキーマの追随状況 (2026-11-15)

現行の公式グローバル設定は `providers` (複数形)、`permissions` のルール配列、
`mcp.servers` を持つ形式へ移行している。Rust 側の対応状況:

| 項目 | 状態 |
| --- | --- |
| `permissions` ルール配列 | マッピング済み (`permission` へ変換して権限エンジンへ渡す。旧配列も受理) |
| `providers` (複数形) | マッピング済み (`provider` へ正規化) |
| `mcp.servers` | マッピング済み (config 層で `mcp` 直下へ展開) |
| `mcp.timeout` (グローバル既定) | 受理済み (`McpConfig::timeout`) |
| `websearch` / `shell` | 未マッピング (未知キーとして無視) |

`snapshots` は `Config.snapshots` (`Option<bool>`) として受理する。legacy 名の
`snapshot` も serde alias で受理し、書き出しは upstream ネイティブの
`snapshots` へ揃える。per-step snapshot metadata の生成側は配線済み (#66)。
`summary::compute_diff` / revert が読む metadata を生成する。

`providers` は `package` / `settings` / `headers` / `compatibility` を
`provider` の `npm` / `base_url` / `api_key` / `options` へ変換する。
`providers.*.models.*` の `limit` (context / output) と `capabilities`
(tools / reasoning / attachment / modalities) も runtime へ反映する。

`mcp.servers` は `disabled` → `enabled` 反転、`command` (string / argv)、
`headers` / `environment` / `cwd` / `oauth: false` を変換する。remote は
streamable HTTP で接続し、config の `headers` を送信する。401 は
`needs_auth`、その他は `failed` として扱う。local は Content-Length framing
で stdio 接続する。`timeout` (integer ms、または
`{startup, catalog, execution}` ms) は startup / catalog / execution の
各操作タイムアウトへ反映する。既定は公式仕様どおり startup 30s /
catalog 30s / execution 12h で、グローバル `mcp.timeout` を既定とし
server の `timeout` がキー単位で上書きする。
SSE transport、OAuth の token exchange、MCP オプションの `codemode` /
`pool` は未実装。`protocol` は parse され、`revision()` の返す値が
`initialize` の `protocolVersion` として MCP クライアントへ渡る
(`opencode-server/src/routes.rs` → `opencode-mcp` の `with_protocol_version`)。
`McpProtocol::Auto` は `"2026-07-28"` で `initialize` を試し、サーバーが
protocol version の拒否を返した場合に `"2025-11-25"` へフォールバックする
(`opencode-mcp/src/client.rs`、PR #23。回帰テストは PR #24)。
明示指定時はその revision のみを使う。クライアントは `initialize` 応答の
`protocolVersion` を参照せず、再 negotiation も行わない。
`notifications/tools/list_changed` を受信すると tools を再ロードし
`mcp.tools.changed` を発行する。`notifications/resources/list_changed` は
resource キャッシュを無効化し、次回参照時に `resources/list` を再取得する
(#53, #59)。`notifications/prompts/list_changed` も prompt キャッシュを
無効化し、次回参照時に `prompts/list` を再取得する (#69)。
capability は `tools.listChanged` のみを宣言する。
未マッピングのキーも parse を失敗させない。

### upstream 新規キーとキー名ズレ (2026-11-18, P-06)

調査元は `.cache/investigation/round5-audit.md` が特定した upstream checkout
`<upstream-checkout-path>` (branch `permission-path-match`、
HEAD `9c7bc2f42f`、2026-10-31) の `packages/schema/src/config.ts`。
MAPPING baseline (`941e71d`) とは異なる checkout である点に注意。

| upstream キー | upstream 型 | Rust 側の状況 |
| --- | --- | --- |
| `timezone` (`:55`) | `String?` | 追加済み (`Option<String>`) |
| `policies` (`:61`) | `ConfigPolicy.Info[]` | 受理済み (`Config.policies`) |
| `worktree` (`:109`) | `ConfigWorktree.Info` | 受理済み (`Config.worktree`) |
| `update` (`:39`) | 3 リテラル | 未対応 (`autoupdate` 不一致) |
| `commands` (`:94`) | `Record<String, Cmd.Info>` | 未対応 (alias せず) |
| `plugins` (`:106`) | string / object[] | 未対応 (`plugin: ExplicitStringList`) |

`update` / `commands` / `plugins` は未知キーとして warn のうえ破棄される。
object 要素は `{package: String, options?: Record<String, unknown>}`、
`update` の 3 リテラルは `disable` / `notify` / `auto` である。

追加コミットは `timezone` が `4585c316c3` (2026-10-28)、`policies` が
`f576da508d` (2026-10-13)、`worktree` が `c30285c148` (2026-09-04) で、
いずれも MAPPING baseline より後 (git log で確認)。

`timezone` は upstream の記述が "IANA time zone for schedules" で型・意味が
自明なため、`Config.timezone: Option<String>` として追加し
`known_config_keys()` にも登録した。runtime 消費箇所は現時点で 0 件。

`policies` は同 checkout でトップレベルへ昇格しており、要素は
`{action, resource, effect}` と legacy `integration.use` 接頭辞の正規化
(PR #54 / #58) を伴う。Rust の `permissions` (tool permission rules) とは
意味が異なるため流用しない。
`worktree` は `{directory: String}` (非空・trim) のみ。両者は 2026-12-24 に
`Config.policies` / `Config.worktree` として受理済み (PR #54 / #51)。
`integration.use` の legacy resource 接頭辞 (`mcp:` / `skill:` / `plugin:`) は
デコード時に正規化済み (#58)。runtime の適用は未配線である。

alias を見送った理由:

- `update`: Rust の `autoupdate` は `bool` または `String` の untagged enum
  (`AutoUpdateMode`)。upstream の 3 リテラルをそのまま受けると `disable` も
  `notify` も `Notify(String)` として解釈され意味が変わる。
- `plugins`: upstream は string または `{package, options}` オブジェクトの
  配列。Rust の `plugin` は `ExplicitStringList`
  (`crates/opencode-config/src/schema.rs:175-181, 132-140`) で serde 形状は
  文字列配列互換だが、object 要素は parse が失敗し、
  「起動を止めない」互換方針に反するため alias を見送る。
- `commands`: 型は近いが upstream の `subagent` 等を落とすため、ここでは
  alias を追加せず現状を明記するのみとする。

Runtime Proof: `schema.rs` の
`parses_timezone_and_discards_unmapped_upstream_keys` により、上記 6 キーを
含む JSON が parse 成功し、`timezone` のみ保持されて他は破棄されることを
確認済み。loader は `validate_config_value` が未知キー名のみ warn し、値は
ログに出さない (`crates/opencode-config/src/loader.rs:1103-1115`)。
未知キー判定は `unknown_config_keys` (`:1249-1258`) が担う。

### 未配線の設定フィールド (2026-11-18)

`Config` (`crates/opencode-config/src/schema.rs`) の下記フィールドは
serde による parse、`known_config_keys()` での既知キー扱い、`DeepMerge`
でのマージには参加する。しかし 2026-11-18 時点で、これらを読み取る
runtime 消費箇所は schema.rs 外に 0 件である (grep による事実確認)。
設定ファイルに記述しても起動は失敗しないが、挙動には反映されない。

例外: `keybinds` は 2026-12-24 時点で TUI 配線済み。`run_tui()`
(`opencode-tui/src/lib.rs`) が cwd の設定を読み、`App::new_with_config`
→ `AppContext::new_with_config` → `apply_ui_config`
(`opencode-tui/src/context/app_context.rs`) → `KeybindRegistry::apply_config`
へ反映する (PR #21)。そのため以下の未配線リストからは除外する。

- `snapshots` (`Option<bool>`、legacy `snapshot` alias) — runtime 参照 0 件。
- `autoupdate` (`AutoUpdateMode`) — schema.rs 外の参照 0 件。
- `enterprise` (`EnterpriseConfig`) — schema.rs 外の参照 0 件。
- `experimental` (`ExperimentalConfig`) — schema.rs 外の参照 0 件。
- `username` (`Option<String>`) — 2026-11-23 再確認。loader が `USER` /
  `USERNAME` から既定値を注入する
  (`crates/opencode-config/src/loader.rs:2410-2411`)。`DeepMerge` にも
  参加するが、schema.rs 外の runtime 消費箇所は 0 件 (grep による事実確認)。
  環境由来の値は設定ファイルへ書き戻されない
  (`loader.rs:2710-2713`、username 永続化を避ける既存の挙動)。
- `command` (`CommandConfig`) とサブフィールド `subtask` (`Option<bool>`)
   — 2026-11-24 再確認。`Config.command` は loader
   (`crates/opencode-config/src/loader.rs:1459`、`:1638`) で parse され、
   `CommandConfig.subtask` (`crates/opencode-config/src/schema.rs:950-963`)
  は `DeepMerge` に参加する。2026-12-24 時点で `GET /command` が
  `Config.command` を読み、`{name, description?}` を返す (PR #49)。
  ただし `subtask` を含む他サブフィールドの runtime 消費箇所は 0 件で、
  `subtask` 単独の配線は意味を持たない
   (R4: `POST /{id}/command` のキュー投入と CLI の `CommandRegistry` は
   別経路で動作するため「command 機能全体が未実装」ではない)。前出の
   「upstream 新規キーとキー名ズレ」節の表で `commands` が
   「未対応 (alias せず)」とある点と整合する。
- `formatter` (`FormatterConfig`) — 2026-11-24 再確認。`Config.formatter`
  は `Option<FormatterConfig>` で、`FormatterConfig` は `Disabled(bool)` と
  `Enabled(HashMap<String, FormatterEntry>)` の enum
  (`crates/opencode-config/src/schema.rs:1736-1739`) として定義される
  (フィールド定義は `:254`、FormatterEntry は `:1741`)。
  `known_config_keys()` (`:332`) と nested schema (`:685`) に登録済みで、
  `DeepMerge` (`:2507` の FormatterEntry、`:2520` の FormatterConfig) にも
  参加する。Config.formatter フィールドの runtime 消費箇所は 0 件
  (grep による事実確認。TUI/CLI が `/formatter` API を呼ぶことはあるが、
  設定フィールドの消費ではない)。server の `/formatter` エンドポイントは
  `not_implemented("formatter status")` で 501 を返す
  (`crates/opencode-server/src/routes.rs:7353-7354`)。
- 本節の Config フィールドとは別に、`StreamProcessor` の
  `with_compaction_config` (`opencode-session` の `llm.rs`) も 2026-11-23
  再確認で本番未配線である。`StreamProcessor::new` の呼び出しは `llm.rs` の
  テストモジュールのみで本番配線は 0 件 (grep による事実確認)。本番の
  compaction 判定は `SessionPrompt` 側 (`should_compact` /
  `prune_after_loop`) が担い、設定は `SessionPrompt::with_compaction_config`
  経由で反映される (`routes.rs` で配線済み)。配線そのものは本タスクの
  scope 外のため、ここでは現状を明記するのみとする。

`ExperimentalConfig` のサブフィールド 6 件も同様に未配線である:
`disable_paste_summary`、`batch_tool`、`open_telemetry` (alias
`openTelemetry`)、`primary_tools`、`continue_loop_on_deny`、`mcp_timeout`。
いずれも schema.rs の定義と `DeepMerge` 実装以外に参照がない。

混同注意: セッション／revert の `snapshot` (`Option<String>` の git
snapshot ハッシュ)、provider 側の `enable_experimental` /
`experimental_over_200k`、MCP の `mcp.timeout`、URL の `username`
(`crates/opencode-codemode/src/interpreter.rs:5899`) は別フィールドであり、
上記 config キーの消費箇所ではない。URL の `username` はユーザー名取得であり、
本設定キー (`Config.username`) とは無関係。

配線そのものは本タスクの scope 外のため、ここでは現状を明記するのみとする。

## 命名差

- upstream `core` = v2 engine 全体、Rust `opencode-core` = bus / fs /
  git / id / repository。同名だが責務が異なる。
- 共有型は upstream `schema` ↔ Rust `opencode-types`。
- Rust 独自の crate 名: `opencode-grep`、`opencode-watcher`、
  `opencode-command` (upstream は `core/src` の module)。
- `opencode-local-llm` は upstream に対応物がない (Ollama 用 stdio MCP)。
- バイナリ名は `opencoderust` (upstream は `opencode`)。

## 直近に実装した HTTP ルート (2026-12-24)

2026-12-23〜24 の PR で、501 を返していた下記ルートを実装した。

- `POST /session/{id}/unrevert` (#44): revert マーカーの snapshot を復元し、マーカーを解除する。
- `GET /tool/ids` / `GET /tool` (#45): default tool registry の ID / schema を返す。
- `GET /skill` (#46): プロジェクトルート配下の skill を `{name, description}` で返す。
- `GET /command` (#49): `Config.command` を `{name, description?}` で返す。
- `GET /vcs` (#55): `{ provider, branch: { current?, default? } }` を返す。
- `GET /vcs/branch` (#61): local / remote ref を名前順で返す。
- `GET /formatter` (#74): `{ name, enabled, extensions }` の配列を返す。
- `GET /lsp` (#71): `{ language, active }` の配列を返す。

引き続き 501 を返す主なルート: `/doc`、`/resource`、
`/dispose`、`/experimental/*`、`/global/config`、session 配下の
`/shell` / `/init` / `/summarize` など。

## /session/{id}/stream の位置付け (2026-11-19, M-46)

`opencode-server` には `POST /session/{id}/stream` と
`POST /session/{id}/prompt` の 2 つの応答経路がある。外観は似るが契約と
内部実装は異なり、互いに置き換えられない。以下は `routes.rs` の
`stream_message` と `session_prompt` / `spawn_prompt_execution` を
2026-11-19 に確認した結果である。

### /stream はエージェント・ツールなしの生 chat_stream

`stream_message` は `SendMessageRequest` (`content` / `model` / `variant` /
`stream`) を受け取り、`opencode_provider::ChatRequest` を `system: None`、
`tools: None` で構築して `provider.chat_stream()` を直接呼ぶ。agent も
`StreamProcessor` も介在せず、プロバイダーの生のストリームを SSE へ中継する
だけである。ユーザーメッセージと assistant プレースホルダの追加、完了時の
テキスト／tool_call の反映と永続化は行うが、ツール実行・権限確認・
question 応答・agent system prompt の注入は行わない。

### /prompt との主な差異

`session_prompt` は JSON を返し、実行は `spawn_prompt_execution` が
バックグラウンドで行う。主な差異は次のとおり。

| 観点 | /stream | /prompt |
| --- | --- | --- |
| 応答契約 | SSE | JSON + broadcast |
| system prompt | なし | provider + agent + env |
| ツール / 権限 | なし | registry + broker |
| エージェント | なし | 既定 `build` + AgentParams |
| 実行系 | 直接 `chat_stream` | `SessionPrompt` + hook |
| キャンセル | 切断検知のみ | abort + キュー |
| 永続化 | 完了時に反映 | 完了時 + queue 遷移 |

補足:

- 応答契約: `/stream` は `message_start` / `message_delta` / `message_end`
  に加え tool_call / usage / error の SSE を返す。`/prompt` は JSON 応答の
  後、update_hook から `session.updated` (`source: prompt.stream`) と
  完了時の同イベント (`source: prompt.final`) を broadcast する。
- 実行系: `/prompt` は `SessionPrompt::prompt_with_update_hook` が `loop_inner`
  を駆動し `provider.chat_stream()` を直接消費する。retry / compaction /
  abort は `loop_inner` 内で処理され、`llm.rs` の `StreamProcessor` は
  本番配線されていない (参照はテストモジュールのみ)。`/stream` は
  `loop_inner` を通さない。
- キャンセル: `/stream` はクライアント切断を `tx.closed()` で検知して
  生成を止めるが、`/prompt/abort` には登録しない。`/prompt` は
  `/prompt/abort` が AbortHandle を保持し、durable input のキューも処理する。
- 永続化: `/prompt` は `sessions.update` と queue 状態遷移
  (`mark_as_promoted` / `mark_as_failed`) まで行う。

この差は実装上の細部ではなく応答品質と課金に直結する。`/stream` には
system prompt とツール定義が渡らないため応答品質が `/prompt` と異なり、
トークン消費と請求額も一致しない。両者を同じ経路として扱わないこと。

### 新規利用の案内

新規クライアントは `POST /session/{id}/prompt` と
`GET /event` (`global_event_stream` / `event_stream`) の組み合わせを使う。
`/stream` は生の `chat_stream` が要る既存利用向けの経路で、エージェント機能を
期待する用途には適さない。経路統合は破壊的変更 (5〜7 ファイル、見積りは
speculative) になるため M-46 では見送り、現状維持と本節での明記を選んだ。
M-38 で AbortHandle 保持が見送り済みである点も変更リスクの一因である。

## 2026-12-22 上流スナップショット実測 (`dev` `e3ebfe8d` / `v2.6.6`)

`gh api` で `anomalyco/opencode` を直接参照し、P-06 (2026-10-31, `9c7bc2f42f`) との差分および P-06 表で未記載だった既存キーを記録する。

- 最新リリース: `v2.6.6` (2026-12-20T07:28:46Z)
- `dev` HEAD: `e3ebfe8d80900824b38407fdc07a90cf8782a247` (2026-12-22T05:41:56Z)
- `packages/` (31 ディレクトリ):
  `ai`, `ai-rs`, `cli`, `cli-rs`, `client`, `codemode`, `core`, `data`, `desktop`,
  `effect-drizzle-sqlite`, `http-recorder`, `httpapi-codegen`, `identity`, `latex`,
  `locale`, `merman`, `nav-menus`, `plugin`, `plugin-browser`, `plugins`,
  `process-daemon`, `protocol`, `schema`, `script`, `sdk`, `server`, `simulation`,
  `theme`, `tui`, `ui`, `util`
  (過去の本文にある 32 / 34 件などの記述は別時点・別 commit 基準の記録)
- `packages/protocol/src/groups/` (直下 43 エントリ: `.ts` 42 件 + `experimental/` ディレクトリ;
  配下の `experimental/browser-tunnel.ts` を含め `.ts` 総数 43 ファイル):
  従来のローカル記録 (36 ファイル・直接照合は `external_required`) を上流直接確認で更新し、
  `automation.ts`, `blob.ts`, `flag.ts`, `job.ts`, `machine.ts`, `push.ts`,
  `reference.ts`, `space.ts`, `usage.ts`, `worktree.ts` などが確認された。
- `packages/schema/src/config.ts` のトップレベルキー (P-06 `9c7bc2f42f` との比較):

| upstream キー | 区分 | upstream 型 | 備考 |
| --- | --- | --- | --- |
| `automations` | P-06 以降の新規追加 | `Boolean?` | timer / cron / MCP push 駆動の自動化 (既定 `true`) |
| `identities` | P-06 以降の新規追加 | `Record<String, ConfigIdentity.Info>?` | IdP トークン取得定義 |
| `media` | P-06 時点で既存・表未記載 | `ConfigMedia.Info?` | メディア処理設定 |
| `tool_output` | P-06 時点で既存・表未記載 | `ConfigToolOutput.Info?` | ツール出力の truncation 閾値 |
| `references` | P-06 時点で既存・表未記載 | `ConfigReference.Info?` | 外部コンテキスト用のローカルディレクトリ / Git リポ |
| `warming` | P-06 時点で既存・表未記載 | `ConfigWarming.Warming?` | 直近アクティブセッションの warm 維持 (既定 `false`) |

上記 6 キーの Rust `Config` スキーマ受理（`known_config_keys` / `NESTED_SCHEMAS` / `Config::merge` 配線）は完了済み（PR #25〜#31: `automations` #25、`tool_output` #26/#27、`warming` #28、`media` #29、`references` #30、`identities` #31、`ConfigLoader` のレイヤーマージ・round-trip 回帰テスト #36）。`tool_output` はサーバー実行経路（`opencode-server` → `SessionPrompt` → `ToolContext` → `ReadTool` / `BashTool`）への runtime 配線まで完了済み（PR #33〜#35, #37）。`media` は `media.image.max_base64_bytes` を `WebFetchTool` と `ReadTool` の画像 data URL 展開へ配線済み（PR #40, #41）で、`auto_resize` / `max_width` / `max_height` は未実施。`snapshots` は upstream ネイティブ名で受理済み（PR #43、legacy `snapshot` alias）。残り 4 キー（`automations` / `warming` / `references` / `identities`）の runtime 動作の配線は未実施。
なお `Config.keybinds` の TUI 配線は PR #21 (`feat/wire-config-keybinds`) で完了済み。

## 更新手順

upstream を更新したら、本表の commit 記録を更新し、対応と欠落の状態を
checkout の path で再確認する。

## Non-goal (明示)

次は OpenCodeRust の現時点の対象外 (Non-goal) とする。
欠落の記録とは別に、実装・parity 対象に含めない境界を明示する。

<!-- markdownlint-disable MD013 -->
| 領域 | 扱い | 根拠 / メモ |
| --- | --- | --- |
| Desktop GUI | Non-goal | upstream `packages/desktop` 等は存在するが、本リポジトリは CLI / TUI / server / core crate を対象とし Desktop GUI parity は追わない。 |
| automations | Non-goal | `automations` は upstream schema キーとして確認済み (2026-12-22 実測メモ)。Rust 側は schema 受理のみで runtime 動作配線なし。自動化機能の parity は対象外。 |
| enterprise | Non-goal | `Config.enterprise` は parse/merge されるが runtime 消費箇所は 0 件 (本書「未配線の設定フィールド」参照)。enterprise 機能は対象外。 |
| experimental 4ルート (`/experimental/analyze`, `/experimental/generate`, `/experimental/refactor`, `/experimental/test`) | Non-goal | Rust server では実処理未実装。`/experimental/generate` は登録済みで 501、未登録サブパスは 404 (`crates/opencode-server/src/routes.rs`)。実 handler parity は対象外。 |
<!-- markdownlint-enable MD013 -->

## 実機ベンチマーク結果 (2027-01-02 実測)

以下はローカル実機で実際に計測した値のみを記載する。
未計測項目は捏造しない。

### 計測環境

- 計測日: 2027-01-02 (ローカル実測)
- Git HEAD: `7cc1f89` (`master`, `origin/master`)
- OS: Linux 7.0.0-56-generic x86_64 GNU/Linux
- CPU: AMD Ryzen 5 3600 6-Core Processor
- RAM: 62Gi
- rustc: `rustc 1.101.0 (4fe83d837 2026-12-22)`
- cargo: `cargo 1.101.0 (6b5fa4792 2026-12-16)`
- `CARGO_TARGET_DIR=/tmp/cargo-target` (既存キャッシュあり)

### 実測値

<!-- markdownlint-disable MD013 -->
| 項目 | コマンド (要旨) | 結果 (実測) |
| --- | --- | --- |
| config crate 単体テスト | `cargo test -p opencode-config --lib` | exit 0 / 250 passed, 0 failed / test 0.06s / wall 5.68s |
| server crate check | `cargo check -p opencode-server` | exit 0 / wall 14.26s |
| server crate 単体テスト | `cargo test -p opencode-server --lib` | exit 0 / 392 passed, 0 failed / test 2.09s / wall 45.14s |
<!-- markdownlint-enable MD013 -->

### 未計測 / 注記

- release ビルドサイズ、起動時間、メモリ常駐量、
  上流 TS 実装との比較ベンチは未計測。
- wall time はキャッシュ済み `CARGO_TARGET_DIR` を使った
  ローカル計測値であり、クリーンビルド時間ではない。
- CI 環境・他マシンでの再現値は未計測。

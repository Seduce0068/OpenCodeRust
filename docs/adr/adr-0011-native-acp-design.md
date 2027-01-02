---
type: ADR
title: ネイティブ ACP (G-11) 設計と段階的移行方針
description: 現行の外部 ACP bridge + HTTP fallback を維持しつつ、ネイティブ ACP 実装の境界・非目標・段階移行・セキュリティ制約を定義する設計記録。
status: proposed
tags:
  - acp
  - cli
  - protocol
  - architecture
generated:
  by: agent
  at: "2027-01-02T20:10:00+09:00"
reviewed:
  by: agent
  at: "2027-01-02T20:10:00+09:00"
---

## ADR-0011: ネイティブ ACP (G-11) 設計と段階的移行方針

### Status

Proposed (design record). 本 ADR は設計判断のたたき台であり、実装着手・
parity 達成・安全性達成を主張しない。G-11 は `external_required` であり、
外部 bridge の入手性/挙動確認と実装承認が前提になる。

### Context

- 上流調査記録では `opencode/src/acp` に service / turn があると報告される
  (`docs/parity-gap-priorities.md` G-11 / `.cache/investigation/round3-upstream.md:85`
  の間接記録。上流 git object は本 checkout に無く直接照合は未実施)。
- 現行 OpenCodeRust には ACP 専用 crate (`crates/opencode-acp/`) は存在しない。
  ACP 対応は CLI の `acp` サブコマンドに局所化されている。
- 現行実装 (`crates/opencode-cli/src/main.rs`):
  - `run_acp_command` は `build_acp_network_args` で HTTP server 用引数を構成し、
    まず `try_run_external_acp_bridge` で外部 stdio bridge を試行する。
  - `OPENCODE_ACP_BRIDGE_BIN` が設定されていればその実行ファイルを使う。
    未設定時は既知の runtime/command 候補を探索する（実装の候補リストに依存）。
  - 外部 bridge が見つからない/起動できない場合は警告を出し、
    `run_http_server("acp", runtime)` へフォールバックする。
  - `OPENCODE_ACP_BRIDGE_ACTIVE=1` の再入防止ガードがある。
- MAPPING は「`opencode/src/acp` — Rust は外部 ACP ブリッジ起動のみ
  (HTTP fallback)」と記録している (`MAPPING.md`)。
- したがって現状は「ACP クライアント/エディタ統合の入口」はあるが、
  上流の native ACP service/turn 相当のプロトコル実装・状態機械は未実装である。

### Decision

1. **現行 bridge + HTTP fallback を当面の互換入口として維持する。**
   既存の `opencode acp` CLI 挙動を壊さず、外部 bridge が使える環境ではそれを使う。
2. **ネイティブ ACP は別 crate/モジュール境界で段階導入する。**
   候補境界は `crates/opencode-acp/`（プロトコル/turn/service）+
   CLI 配線（`opencode-cli`）+ 必要最小限の server/session 接続。
   CLI は起動/設定/transport 選択のみを持ち、ACP 状態機械は CLI に増やさない。
3. **native 実装は opt-in で導入する。**
   外部 bridge が明示指定されている場合は既存優先を維持し、native は
   明示フラグ/設定が有効な場合のみ選択可能にする（既定値は互換優先）。
4. **未対応 capability/メソッドは黙って成功扱いにしない。**
   明示的な unsupported/error 応答とログ（秘密値・トークン・ローカル絶対パスを含めない）
   を返す。
5. **上流 parity 主張は外部照合後に限る。**
   本 ADR はローカルコードと間接調査記録に基づく設計。上流 service/turn の
   実契約は外部確認が必要。

### 現行コードベースとの整合性

- `opencode-cli` は既に `acp` サブコマンドと HTTP fallback 経路を持つため、
  native ACP 導入は CLI 入口を再利用できる。
- `opencode-server` は HTTP API / event stream の既存面を持つ。native ACP の
  turn 実行は、可能な限り既存 session/prompt/tool/permission フローへ接続し、
  独自の並列実行経路を増やさない。
- `opencode-core` / `opencode-session` / `opencode-tool` / `opencode-permission`
  の既存境界を越える場合は、その理由と責務を ADR 追記または後続 ADR で明記する。
- `MAPPING.md` / `docs/parity-gap-priorities.md` の現状記述（外部 bridge のみ）
  と矛盾しないよう、実装完了までは「未実装/段階移行中」と記録する。

### 既存アーキテクチャとの境界

- **CLI (`opencode-cli`)**: フラグ解析、transport 選択（external bridge / native / HTTP fallback）、
  プロセス起動・終了コード伝播。プロトコル状態機械は持たない。
- **ACP adapter (`opencode-acp`, 新設時)**: ACP メッセージの decode/encode、
  capability 交渉、turn ライフサイクル、キャンセル/エラー変換。
- **Session/Server 層**: prompt 実行・tool 呼び出し・permission/question・event 配信。
  ACP adapter はこの既存 API を利用する「クライアント/フロント境界」とする。
- **外部 bridge**: black-box プロセス。入出力は stdio/プロセス契約に限定し、
  Rust 側は認証情報をログしない。

### 非目標

- 上流 ACP の全 capability を初期段階で網羅すること。
- 外部 bridge の内部仕様を推測して互換性を断定すること。
- HTTP API の既存ルート/契約を ACP 導入のために破壊変更すること。
- ACP 経由で permission/question の安全境界を緩めること。
- npm/pip 等の外部インストールを自動実行して bridge を取得すること。

### 段階的移行計画

1. **Phase 0 (調査・設計固定)**: 上流 ACP 契約（service/turn/capability/transport）を
   直接照合できる資料を取得し、本 ADR を更新。未確認項目を external_required のまま残す。
2. **Phase 1 (骨格)**: `opencode-acp` crate（または同等モジュール）に protocol 型、
   codec、最小 turn state machine、unsupported 明示エラーを追加。既定は無効。
3. **Phase 2 (CLI 配線)**: `opencode acp` に native/bridge/http の選択ロジックを
   明示化。外部 bridge 指定時は既存挙動を優先。fallback 理由は固定イベント名で警告。
4. **Phase 3 (session 統合)**: 既存 session/prompt/tool/permission/question と接続。
   キャンセル・timeout・中断時の状態遷移をテストで固定。
5. **Phase 4 (既定切替検討)**: 実運用/CI/互換性確認後にのみ既定を見直す。
   ロールバックは feature flag / bridge 優先へ戻すだけで可能にする。

各 Phase は小さい PR に分割し、PR 本文に Author-Harness を明記する。
未確認のまま parity 達成は宣言しない。

### セキュリティ / 権限制約

- **認証情報の非露出**: bridge パス引数、環境変数値、トークン、セッション内容を
  ログ/エラー本文に出さない（固定メッセージ + redaction）。
- **プロセス起動制約**: 外部 bridge は明示設定または既知候補に限定し、
  任意シェル文字列評価をしない。引数は配列で渡す。
- **再入/暴走防止**: `OPENCODE_ACP_BRIDGE_ACTIVE` 相当の再入防止を維持し、
  子プロセス起動ループを防ぐ。
- **権限境界の維持**: ACP 経由でも tool permission / question / external_directory /
  doom_loop 等の既存安全ゲートをバイパスしない。
- **未対応の明示化**: 未実装 capability は silent ignore せず unsupported を返す。
- **ネットワーク/ローカル公開**: HTTP fallback 時は既存 server の認証/CORS/hostname
  制約（ADR-0001）に従う。bind 先拡大は明示設定時のみ。
- **サプライチェーン**: bridge 取得の自動 npm/pip install は行わない。
  必要な導入手順はドキュメント化し、実行はユーザー承認済み環境に限る。

### Consequences

- 既存の外部 bridge 利用者は現行挙動を維持できる。
- native ACP は設計・実装・検証コストが高いが、外部 bridge 不在環境の
  挙動を Rust 側で観測可能にできる。
- 未対応 capability を明示エラーにするため、クライアント側は分岐実装が必要。
- 上流契約の直接照合がない間は、互換性ギャップが残る可能性がある。

### Links

- [Parity gap priorities (G-11)](../parity-gap-priorities.md)
- [MAPPING](../../MAPPING.md)
- [ADR-0001: HTTP認証必須化とCORS強化](adr-0001-auth-cors.md)
- [ADR-0009: API 互換性の方針](adr-0009-api-compatibility.md)
- CLI ACP 実装: `crates/opencode-cli/src/main.rs` (`run_acp_command`, `try_run_external_acp_bridge`)

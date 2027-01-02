---
type: ADR
title: 非同期 Code Mode (G-02) 設計と段階的移行方針
description: 現行同期インタプリタを維持したまま、非同期実行を導入する場合の境界・非目標・段階移行・セキュリティ制約を定義する設計記録。
status: proposed
tags:
  - codemode
  - async
  - architecture
  - security
generated:
  by: agent
  at: "2027-01-02T20:10:00+09:00"
reviewed:
  by: agent
  at: "2027-01-02T20:10:00+09:00"
---

## ADR-0012: 非同期 Code Mode (G-02) 設計と段階的移行方針

### Status

Proposed (design record). 本 ADR は G-02 (`needs_approval`) の設計案であり、
実装着手・upstream parity 達成を主張しない。現時点の実装判断は
[ADR-0006](adr-0006-codemode-async-deferred.md)（同期維持）を優先する。
非同期化を実施する場合は、本 ADR を承認済みへ更新し、ADR-0006 を
Deprecated として本 ADR にリンクする。

### Context

- `opencode-codemode` は同期再帰評価器である。`ToolHost::invoke` /
  `execute_code` / `Interpreter::run` / `execute` は同期。
  根拠: `crates/opencode-codemode/src/tools.rs`、`crates/opencode-codemode/src/interpreter.rs`
  （ADR-0006 記録: 13,837 行規模）。
- `ExecutionLimits::timeout_ms` は wall-clock deadline を文・block 境界で確認するが、
  同期 host 呼び出しの途中では中断できない (`limits.rs` / ADR-0006)。
- upstream は 2026-11-16 調査時点で job queue + Promise reaction 基盤へ進展したと
  報告されたが、当該報告は間接記録であり本 checkout に上流ソースは無い
  (`docs/investigation-final-report.md` / ADR-0006)。ファイル名・行番号は未直接照合。
- 現行の制約は `docs/opencode-codemode.md` と ADR-0006 に記録済み。
- G-02 は parity-gap で `needs_approval`。理由は非同期化の設計判断と
  upstream 前提の確認が未完了であるため。

### Decision

1. **既定は同期実装を維持する。**
   非同期化は「必要性・上流契約・安全境界」が確認できた段階でのみ着手する。
2. **非同期化は job-queue / reaction モデルを第一候補として設計する。**
   ADR-0006 の代替案 1（評価器全面 async 化）は大規模改修かつマイクロタスク順序/
   unhandled rejection 診断の再現が難しいため、第一候補にしない。
3. **host 境界は async 化しても単一の権限付き呼び出し口を維持する。**
   tool 呼び出しは明示的な scheduler/queue を通し、直接 JS から任意ホスト機能へ
   到達させない。
4. **同期 host 呼び出し中断は「協調的キャンセル」を設計単位とする。**
   OS スレッド強制終了や無秩序な abort は行わない。中断不能呼び出しは明示的に
   timeout/unsupported 制約として返す。
5. **段階移行中は feature flag / runtime mode で旧同期経路へ戻せるようにする。**

### 現行コードベースとの整合性

- `opencode-codemode` は parser / 構文検査 / value 境界 / limits / stdlib / 同期評価器
  を既に持つ。非同期化は評価器の実行制御層に閉じ、parser/value/stdlib の既存契約は
  可能な限り再利用する。
- `execute_code` 呼び出し元は 2026-11-16 時点で codemode crate 内テストと parity corpus
  に限定される（ADR-0006 記録）。ただし現行呼び出し元は着手時に再確認し、
  API 波及が増えている場合は移行計画を更新する。
- `opencode-session` / `opencode-tool` は tool 実行と permission を担う。
  async Code Mode を導入しても tool permission・question・doom loop・output budget の
  判定は既存レイヤーを経由させ、Code Mode 側で迂回しない。
- `docs/opencode-codemode.md` の「未実装」記述と矛盾しないよう、
  実装前は設計 ADR としてのみ記録し、実装完了時に doc を更新する。

### 既存アーキテクチャとの境界

- **Parser / support / value (`opencode-codemode`)**: 構文受理・データ境界・直列化は維持。
  async 対応で変えるのは評価器の実行状態機械。
- **Interpreter runtime (`opencode-codemode`)**: job queue、Promise reaction、
  microtask 相当の drain 順序、await 再開点を管理する。同期評価器の public API は
  移行期間ラップ可能にする。
- **ToolHost 境界**: 現行 `ToolHost::invoke`（同期）を直接広範置換するのではなく、
  async adapter を設ける。host 呼び出しの並行数・timeout・キャンセルをここで集中管理する。
- **Session/Tool/Permission**: Code Mode から見える tool 名・権限・引数/結果の
  data boundary は既存契約を維持する。
- **Server/CLI**: 非同期化に伴う API 形状変更は原則不要。必要な場合は別 ADR で扱う。

### 非目標

- 初期段階で JS 完全互換イベントループを目指すこと。
- 既存の同期テスト資産を捨てて全面書き換えること。
- host 呼び出しを無制限並列にすること。
- OS スレッド強制 kill による timeout 実装。
- sandbox 外のファイル/ネットワーク/プロセス権限を Code Mode から拡張すること。
- 上流未確認の runtime ファイル名・行番号をローカル事実として断定すること。

### 段階的移行計画

1. **Phase 0 (前提確認)**: 上流 CodeMode async 契約を直接照合可能なソースで確認。
   現行 `execute_code` 呼び出し元と波及範囲を再棚卸し。ADR-0006 の前提差分を更新。
2. **Phase 1 (内部実行モデル)**: 同期 API を保ったまま内部に scheduler/job queue を導入。
   Promise state/reaction を明示オブジェクト化し、既存同期ケースは同じ結果になることを固定。
3. **Phase 2 (async host adapter)**: `ToolHost` に async adapter 層を追加。
   既存同期 host はブロッキング adapter で接続。tool 呼び出しの同時実行は 1（直列）から開始。
4. **Phase 3 (await/Promise semantics)**: `await` / thenable / Promise combinator を
   queue ベースへ移行。microtask 順序・reject/throw 伝播・unhandled rejection 診断をテスト化。
5. **Phase 4 (timeout/cancel)**: 文・block 境界 timeout に加え、host 呼び出し境界での
   協調的キャンセルを導入。中断不能ケースは明示エラーにする。
6. **Phase 5 (opt-in 有効化)**: feature flag / config で有効化。回帰・性能・デッドロック
   監視を満たした後に既定化を検討。問題時は同期経路へ戻す。

各 Phase は独立 PR とし、`CARGO_TARGET_DIR=/tmp/cargo-target` で fmt/clippy/test を確認する。
Phase 5 以外で既定挙動を変えない。

### セキュリティ / 権限制約

- **最小権限 host**: Code Mode が呼べるのは明示公開された tool のみ。
  host 内部 API・認証情報・任意ファイル/ネットワーク機能を直接公開しない。
- **tool 権限の継承**: permission 判定は既存 permission/session 層で実施。
  async 化で permission check を省略しない。
- **同時実行制限**: 初期は tool 呼び出し直列（concurrency=1）。並列化は
  race/deadlock/権限監査を経て別判断。
- **timeout/cancel の安全性**: 強制スレッド停止は使わない。中断は checkpoint で行い、
  中断不能 host 呼び出しは明示的に失敗/警告する。
- **資源制限**: 既存 `ExecutionLimits`（timeout/tool calls/output bytes）を維持し、
  async 化で緩めない。必要なら queue 長・reaction 数の上限を追加する。
- **データ境界**: tool 引数/戻り値/例外は既存 data boundary を通す。
  関数/Promise/host object の漏洩を禁止する。
- **観測可能性**: ログには tool 名・件数・状態遷移など最小情報のみ。
  prompt/secret/token/ローカル絶対パスは出さない。
- **再現性**: Promise 解決順序・timeout・cancel のテストを固定し、
  非決定挙動を暗黙にしない。

### Consequences

- 既存同期挙動は維持され、現行ユーザー影響を最小化できる。
- async 導入時は評価器の複雑性が増すが、job queue により順序制御を明示できる。
- host async 化は API 波及を伴うため、adapter と feature flag が必要。
- 上流直接照合が未了のため、設計は実装前に再検証が必要。

### Links

- [ADR-0006: CodeMode の非同期実行保留と段階的移植方針](adr-0006-codemode-async-deferred.md)
- [Parity gap priorities (G-02)](../parity-gap-priorities.md)
- [opencode-codemode モジュール設計](../opencode-codemode.md)
- [MAPPING](../../MAPPING.md)
- [調査最終報告 (F-23b)](../investigation-final-report.md)

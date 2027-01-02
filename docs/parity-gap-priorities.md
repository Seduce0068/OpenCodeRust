---
type: Reference
title: "parity ギャップ暫定優先度表 (G-01〜G-12)"
description: "G-01〜G-12 の確認済み事実・未確認事項・推奨アクションを分離した暫定優先度表。"
tags:
  - parity
  - priority
  - gap
  - upstream
generated:
  by: agent
  at: "2026-11-28T17:15:02+09:00"
reviewed:
  by: "agent (self-review)"
  at: "2026-11-28T17:15:02+09:00"
updated: "2027-01-02T19:27:08+09:00"
status: draft
---

## 目的と範囲

本表は `.cache/investigation/round3-upstream.md` に記録された G-01〜G-12 を、
ローカルで確認できる事実と外部確認が必要な事項に分けて整理した暫定表である。
優先度は確定値ではなく、追加調査と設計判断の手掛かりとして付けた。
parity の達成や数値の突き合わせは主張しない。

## 分類の定義

優先度は 高 / 中 / 低 / 未定 の暫定値である。区分は次のとおり。

| 区分 | 意味 |
| --- | --- |
| 吸収済み | 既存タスクに包含し、新 Job を作らない |
| 合意待ち | 外部送信やユーザー承認が必要 (G-07) |
| external_required | 外部 checkout / npm registry / lockfile の確認が必要 |
| needs_approval | 設計判断・既存方針の変更が必要 |

## 暫定優先度表

(a) はローカルで確認済みの事実、(b) は未確認事項、(c) は推奨次のアクション。
「確認済み」はローカルキャッシュまたはローカルコードの記録のみを指す。

| ID | 優先度 | 区分 | (a) 確認済み | (b) 未確認 | (c) 次のアクション |
| --- | --- | --- | --- | --- | --- |
| G-01 | 高 | 吸収済み | handler・schema 記録 | 上流 object | P-02 へ吸収 |
| G-02 | 高 | needs_approval | 同期評価器 | 非同期戦略 | F-23b（調査項目）へ吸収 |
| G-03 | 高 | external_required | /api alias 実装 | 126 パス照合 | P-01 へ吸収 |
| G-04 | 中 | needs_approval | schedule group | handler 詳細 | F-17（調査項目） |
| G-05 | 中 | needs_approval | artifact group | 詳細・設計 | P-07 設計判断 |
| G-06 | 中 | needs_approval | 一時 PTY のみ | handoff 設計 | P-07 設計判断 |
| G-07 | 未定 | 合意待ち | voice group | 音声外部送信 | 承認まで保留 |
| G-08 | 低 | needs_approval | 5 group 定義 | 詳細・設計 | P-07 設計判断 |
| G-09 | 中 | needs_approval | core 対応なし | 39 ドメイン | P-07 設計判断 |
| G-10 | 中 | needs_approval | crate なし | 秘密マスク条件 | F-19 条件付き |
| G-11 | 低 | external_required | 外部 bridge | bridge 入手性 | P-07 外部確認 |
| G-12 | 低 | external_required | package.json なし | npm 版・lockfile | P-07 外部確認 |

## 既存タスクへの吸収 (二重 Job 回避)

- G-01: P-02 (`/experimental/generate`) へ吸収。現状維持 (501) と
  未登録サブパス 404 の区別は ADR-0009 と MAPPING.md に記録済み。
- G-02: F-23b (調査レポート上の項目。ADR-0006 の前提ファイル名修正)
  へ吸収。F-23b は todo.md のタスクではないため、新規 Job は作らない。
  非同期化の戦略変更は design 判断として別途合意が必要。
- G-03: P-01 (上流 126 パスの直接照合) へ吸収。`/api` エイリアスは
  ADR-0009 のとおり実装済みで、残るは上流 object 取得後の照合のみ。
- G-05 / G-06 / G-08 / G-09 / G-11 / G-12 は P-07 の対象として
  todo.md に記録済み。G-04 は調査レポート上の F-17 (設計判断)、
  G-07 は合意待ち、G-10 は F-19 (条件付き) として別扱いとする。
  本表は優先度の整理のみ行い、新たな Job は作成しない。

## 数値の出典と取り扱い

- 126 パス / 36 ファイル / 6,443 commits / packages 32→36 は
  `.cache/investigation/round3-upstream.md:19-20,25,150` の間接引用。
- `docs/investigation-final-report.md` は個別パス事例の記録であり、
  これらの数値の出典ではない (`status: Superseded`)。
- 参照先の上流 git object はローカルに無く、直接照合は
  external_required である。
- ローカルの `.route()` 呼び出しは 109 件 (routes.rs 実測) だが、
  上流の「HTTP パス 126 種」とは定義も計測対象も異なるため比較しない。
- 109 件をもって parity 達成とは言えない。

## 項目別の内訳

### G-01 experimental generate

- (a) 上流に handler と schema があるローカル記録。Rust は
  `/experimental/generate` が 501、未登録サブパスが 404。
  根拠: `.cache/investigation/round3-upstream.md:75`、
  `crates/opencode-server/src/routes.rs:6900, 6992-6993`、
  ルータ経由テスト `:10970, 11001`。
- (b) 上流 git object がローカルに無く直接照合不可。実 handler の
  詳細と Rust 側の相当型の有無も未確認 (external_required)。
- (c) P-02 へ吸収し、新 Job を作らない。照合は P-01 の後続。

### G-02 codemode 非同期基盤

- (a) 上流の runner/promises/interpreter への再構成と、Rust 側が
  同期評価器であることはローカル記録で確認済み。ADR-0006 の前提
  ファイル名は本 checkout の全 ref に存在しない。
  根拠: `.cache/investigation/round3-upstream.md:76`、
  `crates/opencode-codemode/src/tools.rs:4-10, 121`、
  `crates/opencode-codemode/src/interpreter.rs:1`。
- (b) ADR-0006 が参照した当時の外部状態と、非同期化の設計判断は
  未確認 (needs_approval)。
- (c) F-23b（調査レポート上の項目）の前提修正として扱い、
  戦略変更は合意後に検討。todo.md への新規起票は行わない。

### G-03 /api prefix

- (a) ローカルに `/api` エイリアス実装と session id 抽出の回帰が
  ある。根拠: `docs/adr/adr-0009-api-compatibility.md:27-40`、
  `.cache/investigation/round3-upstream.md:77`。
- (b) 上流 126 パス一覧との直接照合は未実施 (external_required)。
- (c) P-01 へ吸収。上流 object 取得後に照合する。

### G-04 schedule CRUD

- (a) 上流 protocol に schedule group の定義があるローカル記録。
  Rust routes に対応 route なし。
  根拠: `.cache/investigation/round3-upstream.md:78`。
- (b) handler の実装詳細と優先度の設計判断は未確認。
- (c) P-07 で設計判断を行い、上流取得後に handler を確認。

### G-05 artifacts

- (a) 上流に artifact / experimental group の定義がある記録。
  Rust は resource 一覧のみ。根拠: `.cache/investigation/round3-upstream.md:79`。
- (b) provider 一覧や view の詳細は未確認。
- (c) P-07 で設計判断を行う。

### G-06 persistent PTY

- (a) 上流に persistent-pty group の定義がある記録。Rust の `/pty` は
  一時 PTY のみ。根拠: `.cache/investigation/round3-upstream.md:80`。
- (b) 再接続・handoff の設計と既存 PtyManager との統合は未確認。
- (c) P-07 で設計判断を行う (needs_approval)。

### G-07 voice (合意待ち)

- (a) 上流 protocol に voice group の定義があるローカル記録。
  根拠: `.cache/investigation/round3-upstream.md:81`。
- (b) 音声データの外部送信を伴うため、利用可否はユーザー承認待ち。
  既存調査では F-22 として却下済み
  (`docs/investigation-final-report.md:203-205`)。
- (c) 承認がない限り実装・外部送信を行わない。他項目と分離して扱う。

### G-08 websearch / rpc / migration / form / media

- (a) 上流に 5 group の定義がある記録。Rust routes に該当なし。
  根拠: `.cache/investigation/round3-upstream.md:82`。
- (b) 各 handler の詳細と scope の設計判断は未確認。
- (c) P-07 で低優先として設計判断を行う。

### G-09 v2 core 層

- (a) 上流 core に credential / integration / location がある記録。
  Rust の opencode-core は bus / fs / git / id / repository に限定。
  根拠: `.cache/investigation/round3-upstream.md:83`、`MAPPING.md:258-259`。
- (b) 39 ドメインのうち実際の対応範囲と段階計画は未確認。
- (c) P-07 で設計判断を行い、credential / integration から検討。

### G-10 http-recorder replay

- (a) 上流に cassette / replay の記録があるが、Rust に対応 crate なし。
  根拠: `.cache/investigation/round3-upstream.md:84`。
- (b) 秘密情報マスキングとローカル限定の条件が未確定
  (`docs/investigation-final-report.md:179-182`)。
- (c) F-19 の条件付き採用として設計判断を行う (needs_approval)。

### G-11 native ACP

- (a) 上流 cli/acp に service / turn がある記録。Rust は外部
  bridge 起動と HTTP fallback のみ。
  根拠: `.cache/investigation/round3-upstream.md:85`。
- (b) 外部 bridge の入手性とランタイム挙動は未確認
  (external_required)。
- (c) P-07 で外部確認を行い、bridge 取得後に設計判断。

### G-12 JS SDK

- (a) 上流 sdk に index / contracts がある記録。Rust リポジトリに
  `package.json` なし。根拠: `.cache/investigation/round3-upstream.md:86`。
- (b) npm registry の版・保守状況、lockfile / integrity は未確認
  (external_required)。
- (c) P-07 で外部確認を行い、G-03 の後に順序付ける。

## 2026-12-22 上流直接確認メモ

`anomalyco/opencode` (`v2.6.6` / `dev` `e3ebfe8d80900824b38407fdc07a90cf8782a247`) を
`gh api` で直接参照し、`packages/` が 31 ディレクトリ (`script` を含む)、
`packages/protocol/src/groups/` が直下 43 エントリ (`.ts` 42 件 +
`experimental/` ディレクトリ; 配下の `experimental/browser-tunnel.ts` を含め `.ts` 総数 43 ファイル)、
`packages/schema/src/config.ts` では P-06 (`9c7bc2f42f`) 以降の新規追加 2 キー
(`automations`, `identities`) と、P-06 時点で既存だが表に未記載だった 4 キー
(`media`, `tool_output`, `references`, `warming`) を確認した。
上記 6 キーは Rust `Config` スキーマ受理済み（PR #25〜#31、runtime 動作配線は未実施）。詳細は `MAPPING.md` の「2026-12-22 上流スナップショット実測」を参照。
`G-01`〜`G-12` の個別 HTTP パス照合と handler 実装詳細の精査は引き続き残作業。

## 検証の限界

- G-01〜G-12 各節は 2026-11-28 時点のローカルキャッシュと既存ドキュメントを根拠とする。
  2026-12-22 時点の `gh api` 直接確認は上記メモの範囲のみであり、npm registry の確認は行っていない。
- 実際の markdownlint / OKF validator は親が実施する。
  本作成時点では形式は提案の段階である。
- `.env` と秘密情報は読んでいない。音声データの外部送信も行っていない。

## Non-goal (明示)

次は OpenCodeRust の現時点の対象外 (Non-goal) として扱う。
parity の欠落として追跡しても、ここでは実装対象に含めない。

<!-- markdownlint-disable MD013 -->
| 領域 | 扱い | 根拠 / メモ |
| --- | --- | --- |
| Desktop GUI | Non-goal | 本リポジトリは CLI / TUI / server / core crate を対象とする。Desktop GUI の parity は追わない。 |
| automations | Non-goal | upstream schema には `automations` キーが確認されているが (2026-12-22 `gh api` 実測メモ)、Rust 側は runtime 動作配線なし。自動化機能の parity は対象外。 |
| enterprise | Non-goal | `Config.enterprise` は parse/merge されるが runtime 消費箇所は 0 件 (MAPPING.md 記載の未配線項目)。enterprise 機能は対象外。 |
| experimental 4ルート (`/experimental/analyze`, `/experimental/generate`, `/experimental/refactor`, `/experimental/test`) | Non-goal | server では実処理未実装。`/experimental/generate` は登録済みだが 501、未登録サブパスは 404 (`crates/opencode-server/src/routes.rs` 記録)。実 handler parity は対象外。 |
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

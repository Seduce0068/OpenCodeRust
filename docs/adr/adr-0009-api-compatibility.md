---
type: ADR
title: API 互換性の方針 (既存ルート維持と /api エイリアス)
description: 既存 prefix なしルートを維持したまま /api 配下へ nest する互換口と未実装応答の区別を記録する。
status: approved
tags:
  - api
  - compatibility
  - routing
generated:
  by: agent
  at: "2026-11-28T14:23:00+09:00"
reviewed:
  by: agent
  at: "2026-11-28T14:23:00+09:00"
---

## ADR-0009: API 互換性の方針 (既存ルート維持と /api エイリアス)

### Status

Accepted (self-reviewed). 2026-11-28 にローカルのコードと既存調査記録のみを
根拠として作成した。上流リポジトリとの直接照合は行っていない。

### Context

- `router()` は `api_routes()` を 2 回呼び、片方を `/api` に nest して
  マージする。既存の prefix なしルート、wire format、ハンドラは変更しない
  (`crates/opencode-server/src/routes.rs:226-241`)。
- `session_id_from_path()` は `/api/session/` を優先しつつ `/session/` も
  受け付け、トレース用の session id を抽出する
  (`crates/opencode-server/src/server.rs:1987-1993`、テスト `:2712-2724`)。
- upstream の HTTP パス 126 種と `packages/protocol/src/groups/` 36 ファイル
  という情報は、`.cache/investigation/round3-upstream.md:25,150` の間接引用
  のみである。`docs/investigation-final-report.md` は個別パス事例の記録で、
  これらの数値の出典ではない。参照先の git object はローカルに無く、
  直接照合は `external_required` である。
- ローカルの `crates/opencode-server/src/routes.rs` の `.route()` 呼び出しは
  109 件 (grep による実測) だが、上流の「HTTP パス 126 種」とは定義も計測対象も
  異なるため比較しない。109 件をもって parity 達成とは言えない。
- `/experimental/generate` は `experimental_routes()` に登録されたハンドラが
  501 を返す (`routes.rs:6823-6827, 6915-6916`、テスト `:9491-9496`)。一方、
  `/experimental/generate/{text,image,decisions}` 等のサブパスは登録が無く、
  fallback (`routes.rs:198-205, 279`) が 404 を返す。どちらも実処理を行う
  ハンドラ実装ではない。

### Decision

- 既存の prefix なしルートを維持したまま、同じ `api_routes()` を `/api` 配下へ
  nest する互換口を提供する (`routes.rs:234`)。クライアントは両方の URL を
  使えるが、応答契約は共通のままである。
- `/api/session/...` からも session id を取り出し、既存の `/session/...` と
  同じトレース挙動を維持する。
- 未実装エンドポイントは「登録済みハンドラの 501」と「未登録サブパスの 404」を
  区別して記録する。501 は `experimental_not_implemented` (`routes.rs:6898-6908`)、
  404 は `not_found_fallback` (`routes.rs:198-205`) の JSON envelope による。
- 上流との parity は達成していない。上流の path 一覧との直接照合が無い限り、
  parity 達成を主張しない。
- 上流 126 パスとローカル 109 件は同一指標ではないため、数値の突き合わせを
  もって互換性を論証しない。

### Alternatives

1. prefix なしルートを `/api` へ置き換える: 既存クライアントを壊すため不採用。
2. `/api` エイリアスを追加せず既存 URL のみ維持する: 上流契約に合わせた
   クライアント接続の互換口が無いため不採用。
3. upstream の generate handler (text / image / decisions) を実装する: 本 ADR は
   互換口と応答の区別を記録するもので、実装は scope 外のため不採用。
4. 109 件と 126 種を同指標として比較し parity を主張する: 定義が異なるため
   不採用。
5. 既存ルート維持 + `/api` nest (採用)。

### Consequences

- `/health` と `/api/health` などは同じハンドラへ到達し、status と body が
  一致する (テスト `routes.rs:10384-10408`)。`/api` 配下にも同じ fallback が
  効く (テスト `routes.rs:10446-10449`)。
- 未登録パスはリクエスト path や token 値を含まない固定 JSON の 404 を返し、
  登録済み未実装ハンドラは固定 JSON の 501 を返す
  (`routes.rs:198-205, 6898-6908`)。
- 上流 126 パス / 36 group ファイルの直接照合は未実施のままである。
  照合には上流 git object への access が必要 (`external_required`)。
- 本 ADR はコード上の登録と fallback に基づく記録である。
  `/experimental/generate/{text,image,decisions}` の実リクエストによる
  ステータス確認は本作成時点では未検証として扱う。

### Links

- [ADR-0007: 公開APIドキュメント (missing_docs) の一括対応保留](adr-0007-missing-docs-deferred.md)
- [MAPPING.md](../../MAPPING.md)
- [routes.rs](../../crates/opencode-server/src/routes.rs)
- [server.rs](../../crates/opencode-server/src/server.rs)
- Round 3 調査記録: `.cache/investigation/round3-upstream.md` はローカル未追跡 (gitignore) のためリンクしない。
- [最終調査レポート](../investigation-final-report.md)

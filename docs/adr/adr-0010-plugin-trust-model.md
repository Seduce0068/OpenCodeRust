---
type: ADR
title: プラグイン信頼モデル
description: プラグインの信頼主体・境界ごとの検証責任・例外手続きと残課題を記録する。
status: approved
tags:
  - plugin
  - security
  - trust-model
generated:
  by: agent
  at: "2026-11-28T16:03:47+09:00"
reviewed:
  by: agent
  at: "2026-11-28T16:03:47+09:00"
---

## ADR-0010: プラグイン信頼モデル

### Status

Accepted (self-reviewed). 2026-11-28 にローカルの実コードのみを根拠に
作成した。上流仕様との照合、実運用での検証、第三者レビューは未実施である。
本 ADR は現状の記録と手続きの提案であり、安全性や parity の達成を
主張するものではない。

### Context

#### 信頼主体

- **ユーザー / 設定管理者**: `plugin` 設定で spec を与え、外部送信・
  課金・破壊的操作の最終的な承認を行う主体。
- **npm パッケージ作者 / レジストリ**: `pkg@version` の配布物を提供する。
  名前と固定版は検証されるが、配布内容の完全性は固定されていない。
- **`file://` プラグイン作者**: ローカルの TypeScript を直接渡す主体。
- **Rust ローダ (`PluginLoader`)**: キャッシュ書き込み、依存の再検証、
  install 実行、起動前検証、サブプロセス生成を担う
  (`loader.rs:82-119, 423-468`)。
- **ホストスクリプト (`plugin-host.ts`)**: import 検証、フック呼び出し、
  `$` ヘルパ、`auth.fetch` 中継を担う
  (`plugin-host.ts:526-539, 578-639, 864-911`)。
- **JS ランタイム (bun / deno / node)**: プラグインを実行するサブプロセス。
- **共有キャッシュ (`~/.cache/opencode`)**: 実行間で他者が書き換えうる領域。
  検証を通過するまでは信頼しない。

#### 境界と既存の検証

- 設定 → ローダ: `parse_npm_spec` は `Result` 化され、未指定 / `*` /
  dist-tag / range を install 前に拒否し、npm 名を検証し、scoped 名を
  保持する (`loader.rs:728-748`、拒否ケース `:1096-1141`)。
- キャッシュ → install: キャッシュ依存も `parse_npm_spec` で再検証し、
  不正な形式はドロップする (`loader.rs:750-809, 423-442`)。
- ローダ → キャッシュ: `write_script_atomic` は symlink 拒否、
  `create_new`、Unix での `0600`、atomic rename を行う
  (`loader.rs:568-633`)。
- install: `install_args()` は `install --ignore-scripts` を返す
  (`runtime.rs:45-50`)。lockfile / integrity の完全固定は無い。
- 起動前: `trusted_scripts` の SHA-256 を `verify_script` が symlink /
  通常ファイル / hash で確認し、不一致なら起動を中断する
  (`loader.rs:89-91, 169-181, 530-531, 639-655`)。
- ホスト → import: `validatePluginImportPath` は bare / scoped /
  `pkg@version` / `file://` のみ許可し、`..` とパーセントエンコード
  traversal を拒否し、URL 正規化後の `url.href` を import する
  (`plugin-host.ts:578-639`)。
- プラグイン → シェル: `$` ヘルパは値を shell quote するが、Bun 非利用時は
  `bash -lc` で任意のコマンドを実行する
  (`plugin-host.ts:323-388, 538`)。許可リストは無い。
- プラグイン → HTTP: `auth.fetch` と stream は `customFetch` へ
  `url` / `method` / `headers` / `body` をそのまま渡す
  (`plugin-host.ts:864-911`)。Rust 側も `has_custom_fetch()` のみ確認し、
  URL / ヘッダを検証しない (`auth.rs:168-193, 272-277`)。
- ランタイム権限: Deno は `run --allow-all` で起動する
  (`runtime.rs:23-32`、固定値テスト `:87-94`)。
  `deno install --ignore-scripts` の対応は外部仕様未確認のため断定しない。

### Decision

- 信頼は「設定 → ローダ → キャッシュ → ホスト → import」の各境界で
  検証する。境界を越えた値は再検証し、失敗時は起動または読み込みを
  失敗させる (fail closed)。
- npm spec は固定版のみを許可する。scoped 名は `@scope/pkg` を保持し、
  bare import は共有 `node_modules/` に対して解決する。
- キャッシュは信頼しない。依存は再検証し、埋め込みスクリプトは
  起動直前に hash とファイル種別を確認する。
- プラグインへ渡す `$` と `auth.fetch` は「制限の無い能力」として扱い、
  信頼境界の内側ではなく外力として記録する。ゲート実装ではない。

#### 例外手続き

新しい spec / import 形式 / Deno 権限を認める場合は、以下を経る。
承認前は現状の拒否挙動を維持する。

1. 提案者は対象形式・権限・影響範囲・長所短所を本 ADR への変更案として
   示し、該当する拒否 / 検証コードとテストを特定する。
2. レビューは技術的正確性とセキュリティの観点で行い、拒否ケースの
   回帰テストと既存境界の非回帰を確認する。第三者レビューが無い場合は
   `self-reviewed` と明記する。
3. ユーザー / 設定管理者の明示的な合意を得る。合意なく実装を
   「許可済み」と扱わない。
4. 外部送信・課金・破壊的操作を伴う変更は、ADK の自動承認や暗黙の同意に
   委ねず「承認待ち」として扱う。対象・スコープ・取り消し方法を
   ユーザーへ提示し、明示承認後にのみ実行する。
5. 本 ADR を更新し、承認日と根拠を記録する。未承認の項目は
   Consequences の残課題に残す。

### Alternatives

1. すべての spec / import を無条件に許可する: 境界が失われるため不採用。
2. キャッシュを信頼し起動前検証を省略する: 共有キャッシュの改ざんを
   許すため不採用。
3. Deno を最小権限で起動する: 望ましいが本 ADR では決定せず、
   例外手続きの対象として残す (現状は `--allow-all`)。
4. 現状の検証と明示的な残課題の記録を維持する: 採用。

### Consequences

- 固定版 spec により再 install 時の暗黙の最新版解決は起きない。
  ただしレジストリが同じ版の内容を差し替える可能性は排除されない。
- `file://` 指定はローカルファイルを import できる。ホストは traversal
  を拒否するが、指定先の内容そのものは検証しない。
- 残課題 (いずれも未対応であり、実装済みではない):
  - lockfile / integrity による完全固定が未導入。
  - パッケージ名 / import 形式の完全な許可リストが未導入。
  - `auth.fetch` の URL / ヘッダ検証が未実装
    (`plugin-host.ts:864-911`, `auth.rs:168-193`)。
  - `$` ヘルパは `bash -lc` による任意コマンド実行を許す
    (`plugin-host.ts:323-388`)。
  - Deno は `--allow-all` で起動する (`runtime.rs:27, 91`)。
  - 「承認待ち」手続きは本 ADR の設計であり、コード上のゲートではない。
  - `deno install --ignore-scripts` の対応は外部仕様未確認。
- 上記の残課題があるため、本 ADR は現状の安全性を保証しない。

### Links

- [ADR-0002: ツール実行権限フローの配線](adr-0002-permission-flow.md)
- [ADR-0007: 公開APIドキュメントの一括対応保留](adr-0007-missing-docs-deferred.md)
- [ADR-0009: API 互換性の方針](adr-0009-api-compatibility.md)
- [loader.rs](../../crates/opencode-plugin/src/subprocess/loader.rs)
- [auth.rs](../../crates/opencode-plugin/src/subprocess/auth.rs)
- [runtime.rs](../../crates/opencode-plugin/src/subprocess/runtime.rs)
- [plugin-host.ts](../../crates/opencode-plugin/host/plugin-host.ts)
- [server.rs](../../crates/opencode-server/src/server.rs)

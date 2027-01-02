---
type: Index
description: Architecture、crate reference、ADR をまとめる文書索引。
tags: [documentation, index, adr]
---

# OpenCodeRust documentation index

This documentation set describes the current **OpenCodeRust** codebase
(version `0.1.0`).

## Quick links

- Project overview: [README](../README.md)
- Project architecture: [Architecture](architecture.md)
- Compatibility mapping: [MAPPING](../MAPPING.md)
- Changelog: [CHANGELOG](../CHANGELOG.md)
- Runner design resolution: [DESIGN_RUNNER](../DESIGN_RUNNER.md)
- User guide: [User guide](../USER_GUIDE.md)
- CLI: [CLI](opencode-cli.md)
- TUI: [TUI](opencode-tui.md)
- Server: [Server](opencode-server.md)

## Architecture Decision Records (ADR)

- [ADR-0000: Rust再実装プロジェクト憲章](adr/20260115-rust-reimplementation-charter.md)
- [ADR-0001: HTTP認証必須化とCORS強化](adr/adr-0001-auth-cors.md)
- [ADR-0002: ツール実行権限フロー](adr/adr-0002-permission-flow.md)
- [ADR-0003: プロンプト経路へのツール・システムプロンプト注入](adr/adr-0003-prompt-injection.md)
- [ADR-0004: Durable session input queue](adr/adr-0004-durable-session-input-queue.md)
- [ADR-0005: 質問フロー（question tool / question.prompt）の配線](adr/adr-0005-question-flow.md)
- [ADR-0006: CodeMode の非同期実行保留と段階的移植方針](adr/adr-0006-codemode-async-deferred.md)
- [ADR-0007: 公開APIドキュメント (missing_docs) の一括対応保留](adr/adr-0007-missing-docs-deferred.md)
- [ADR-0008: テストカバレッジの現状と段階的改善方針](adr/adr-0008-coverage-baseline.md)
  – クレート別表は当時のスナップショット、現在値は 49.19%
- [ADR-0009: API 互換性の方針](adr/adr-0009-api-compatibility.md)
- [ADR-0010: プラグイン信頼モデル](adr/adr-0010-plugin-trust-model.md)
- [ADR-0011: ネイティブ ACP (G-11) 設計と段階的移行方針](adr/adr-0011-native-acp-design.md)
- [ADR-0012: 非同期 Code Mode (G-02) 設計と段階的移行方針](adr/adr-0012-async-codemode-design.md)

## Analysis

- [Parity gap priorities](parity-gap-priorities.md) – ローカル調査に基づく暫定優先度と未確認事項。

## Module documentation

- [Agent](opencode-agent.md) – Registration, execution, and messages
- [CLI](opencode-cli.md) – `opencoderust` command and subcommands
- [Command](opencode-command.md) – Slash commands and rendering
- [CodeMode](opencode-codemode.md) – Confined interpreter and execution API
- [Config](opencode-config.md) – Configuration loading and merging
- [Core](opencode-core.md) – Event bus and ID infrastructure
- [Grep](opencode-grep.md) – Code and text search
- [LSP](opencode-lsp.md) – LSP client and registry
- [Local LLM](opencode-local-llm.md) – Ollama-backed stdio MCP server
- [MCP](opencode-mcp.md) – Client, OAuth, and transport layer
- [Permission](opencode-permission.md) – Rules and decision engine
- [PTY](opencode-server.md) – Pseudo-terminal sessions in Server
- [PTY (retired crate)](opencode-pty.md) – Retired crate notice and current location
- [Plugin](opencode-plugin.md) – Hooks and TypeScript subprocess bridge
- [Provider](opencode-provider.md) – Multi-provider model adapters
- [Server](opencode-server.md) – HTTP routes and event stream
- [Session](opencode-session.md) – Lifecycle and message flow
- [Storage](opencode-storage.md) – SQLite storage and repositories
- [Tool](opencode-tool.md) – Built-in tools and registry
- [TUI](opencode-tui.md) – Terminal UI architecture and interaction
- [Types](opencode-types.md) – Shared data types
- [Util](opencode-util.md) – Filesystem, logging, and utilities
- [Watcher](opencode-watcher.md) – Filesystem watcher
- [Security audit](security-audit.md) – cargo-audit runbook and triage
- [Termux build](TERMUX_BUILD.md) – Android build notes

## Reports

Historical review snapshots. Both are marked `status: Superseded` and do not describe
the current state.

- [Cross-review report (2026-11-17)](cross-review-report-2026-11-17.md)
  – `status: Superseded`
- [Investigation final report](investigation-final-report.md)
  – `status: Superseded`

## Code and documentation conventions

- The executable name is `opencoderust`.
- Source code and `--help` output are the behaviour sources of truth.
- Project structure is documented in [Architecture](architecture.md).
- Compatibility plans are in [ALIGNMENT](../ALIGNMENT.md) and [MAPPING](../MAPPING.md).

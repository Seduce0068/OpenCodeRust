---
type: Reference
title: opencode-cli
description: "`opencoderust` CLI の入口、コマンド、実行モードを説明する。"
tags: [cli, commands, crate]
generated:
  by: agent
  at: "2026-11-28T23:16:04+09:00"
---

## opencode-cli

`opencode-cli` provides the workspace’s unified executable entrypoint
(binary name: `opencoderust`).

## Command scope

- Start TUI
- Start or attach to server
- Run single tasks (`run`)
- Invoke session, model, MCP, debug, and other subcommands

This file is the single source of truth for the `tui` and `run` option
lists; `USER_GUIDE.md` links here instead of duplicating them.

## Top-level subcommands

As of `opencoderust --help` (2026-11-28):

- `tui`
- `attach`
- `run`
- `serve`
- `web`
- `acp`
- `models`
- `session`
- `stats`
- `db`
- `config`
- `auth`
- `agent`
- `debug`
- `mcp`
- `export`
- `import`
- `github`
- `pr`
- `upgrade`
- `uninstall`
- `generate`
- `version`

## Common options

Flags follow `crates/opencode-cli/src/main.rs`: `Commands::Tui` at
lines 1222-1249 and `Commands::Run` at lines 1262-1303.

### `opencoderust tui`

- `[PROJECT]` – optional project path
- `-m, --model <MODEL>`
- `-c, --continue`
- `-s, --session <SESSION>`
- `--fork`
- `--prompt <PROMPT>`
- `--agent <AGENT>` (effective default: `build`)
- `--port <PORT>`
- `--hostname <HOSTNAME>`
- `--mdns [<MDNS>]` (possible values: `true`, `false`)
- `--mdns-domain <MDNS_DOMAIN>`
- `--cors <CORS>` (repeatable)

### `opencoderust run`

- `MESSAGE...` – task text (trailing var arg)
- `--command <COMMAND>`
- `-c, --continue` – requires `--attach`
- `-s, --session <SESSION>` – requires `--attach`
- `--fork` – requires `--attach`
- `--share` – requires `--attach`
- `-m, --model <MODEL>`
- `--agent <AGENT>` (effective default: `build`)
- `-f, --file <FILE>` (repeatable)
- `--format <FORMAT>` (default: `default`; values: `default`, `json`)
- `--title <TITLE>`
- `--attach <ATTACH>` – attach to a running server (URL)
- `--dir <DIR>`
- `--port <PORT>` (`run` has no `--hostname`)
- `--variant <VARIANT>`
- `--thinking`

## Source entrypoint

- `crates/opencode-cli/src/main.rs`

## Development notes

- After changing subcommand behaviour, update `--help` and then the docs
- Prefer consistent naming between CLI args and server/config fields

## Validation

```bash
cargo check -p opencode-cli
./target/debug/opencoderust --help
```

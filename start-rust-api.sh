#!/usr/bin/env bash
# Start only the RustingOpenCode API server.
# Run in a separate terminal to see API logs. Then run start-web-app.sh in another terminal.

set -euo pipefail
cd "$(dirname "$0")"

RUST_PORT="${RUST_PORT:-4096}"
TARGET_DIR="${CARGO_TARGET_DIR:-./target}"

echo "Building opencode-cli (ensures /path returns worktree for E2E)..."
cargo build -p opencode-cli

echo "Starting Rust API server on http://127.0.0.1:${RUST_PORT}"
echo "Logs below. Use Ctrl+C to stop."
echo "---"
exec "${TARGET_DIR}/debug/opencoderust" serve --port "$RUST_PORT" --hostname 127.0.0.1

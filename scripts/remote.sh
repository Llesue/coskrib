#!/usr/bin/env bash
# Sync this project to a build host and run a command there.
#
# Usage:
#   WRITER_BUILD_HOST=build-box ./scripts/remote.sh 'cargo test'
#   ./scripts/remote.sh 'cd web && bun install && bun run build'   # with .build-host
#
# Environment:
#   WRITER_BUILD_HOST  SSH host alias (falls back to .build-host)
#   WRITER_BUILD_DIR   remote workspace (default: writer-build under remote $HOME)
#
# Rust (cargo/rustc), Bun and Node (for optional Playwright QA) are expected on
# the remote host. Local build artifacts, node_modules and data are never synced.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
HOST="${WRITER_BUILD_HOST:-}"
if [[ -z "$HOST" && -f "$ROOT/.build-host" ]]; then
  HOST="$(tr -d '[:space:]' < "$ROOT/.build-host")"
fi
if [[ -z "$HOST" ]]; then
  echo "set WRITER_BUILD_HOST or create .build-host containing the SSH host alias" >&2
  exit 2
fi
REMOTE_DIR="${WRITER_BUILD_DIR:-writer-build}"

if [[ $# -eq 0 ]]; then
  echo "usage: $0 '<remote command>'" >&2
  exit 2
fi

rsync -az --delete \
  --exclude target \
  --exclude bin \
  --exclude node_modules \
  --exclude web/node_modules \
  --exclude web/dist \
  --exclude android/.gradle \
  --exclude android/build \
  --exclude android/app/build \
  --exclude android/local.properties \
  --exclude data \
  --exclude .git \
  --exclude .build-host \
  --exclude screenshots \
  --exclude test-results \
  --exclude playwright-report \
  "$ROOT/" "$HOST:$REMOTE_DIR/"

REMOTE_CMD="$*"
ssh "$HOST" "export PATH=\"\$HOME/.cargo/bin:\$HOME/.bun/bin:\$HOME/.nvm/versions/node/v24.15.0/bin:\$HOME/.local/bin:\$PATH\"; cd '$REMOTE_DIR' && $REMOTE_CMD"

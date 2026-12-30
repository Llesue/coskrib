#!/usr/bin/env bash
# Writer restore: validate a backup archive and replace DATA_DIR contents.
#
# Usage:
#   scripts/restore.sh [--force] [--data-dir DIR] ARCHIVE
#   DATA_DIR=/var/lib/writer scripts/restore.sh writer-backup-20260101T000000Z.tar.gz
#
# Environment:
#   DATA_DIR           target data directory (default: /var/lib/writer)
#   BACKUP_PASSPHRASE  optional passphrase for non-interactive .gpg decryption
#                      (otherwise gpg prompts through its normal pinentry/TTY)
#
# Notes:
#   - Stop the Writer service before restoring.
#   - Accepts plain .tar.gz or encrypted .tar.gz.gpg / .tar.gz.age archives.
#   - Extracts and validates (path traversal check + SQLite integrity_check) in
#     a temporary directory on the same filesystem before touching DATA_DIR.
#   - If DATA_DIR is non-empty, --force is required; the previous directory is
#     kept as DATA_DIR.pre-restore.<timestamp> for rollback.
#   - Existing DATA_DIR permissions/ownership are preserved when possible.
set -Eeuo pipefail

usage() {
  sed -n '2,/^set -Eeuo/p' "$0" | sed '$d' | sed 's/^# \{0,1\}//'
}

DATA_DIR="${DATA_DIR:-/var/lib/writer}"
FORCE=0
ARCHIVE=""

while [[ $# -gt 0 ]]; do
  case "$1" in
    -h|--help)
      usage
      exit 0
      ;;
    -f|--force)
      FORCE=1
      shift
      ;;
    --data-dir)
      [[ $# -ge 2 ]] || { echo "error: $1 requires a directory" >&2; exit 2; }
      DATA_DIR="$2"
      shift 2
      ;;
    -*)
      echo "error: unknown option: $1" >&2
      usage >&2
      exit 2
      ;;
    *)
      [[ -z "$ARCHIVE" ]] || { echo "error: multiple archives given" >&2; exit 2; }
      ARCHIVE="$1"
      shift
      ;;
  esac
done

if [[ -z "$ARCHIVE" ]]; then
  usage >&2
  exit 2
fi
if [[ ! -f "$ARCHIVE" ]]; then
  echo "error: archive not found: $ARCHIVE" >&2
  exit 1
fi

if ! command -v tar >/dev/null 2>&1; then
  echo "error: tar is required" >&2
  exit 1
fi

umask 077
PARENT="$(dirname "$DATA_DIR")"
mkdir -p "$PARENT"
PARENT="$(cd "$PARENT" && pwd)"
DATA_DIR="$PARENT/$(basename "$DATA_DIR")"

TMP="$(mktemp -d "$PARENT/.writer-restore.XXXXXX")"
cleanup() {
  rm -rf "$TMP"
}
trap cleanup EXIT INT TERM

case "$ARCHIVE" in
  *.gpg)
    if ! command -v gpg >/dev/null 2>&1; then
      echo "error: gpg is required to decrypt $ARCHIVE" >&2
      exit 1
    fi
    if [[ -n "${BACKUP_PASSPHRASE:-}" ]]; then
      printf '%s' "$BACKUP_PASSPHRASE" | gpg --batch --yes --quiet \
        --pinentry-mode loopback --passphrase-fd 0 \
        --decrypt --output "$TMP/archive.tar.gz" "$ARCHIVE"
    else
      gpg --quiet --decrypt --output "$TMP/archive.tar.gz" "$ARCHIVE"
    fi
    ;;
  *.age)
    if ! command -v age >/dev/null 2>&1; then
      echo "error: age is required to decrypt $ARCHIVE" >&2
      exit 1
    fi
    age -d -o "$TMP/archive.tar.gz" "$ARCHIVE"
    ;;
  *)
    cp "$ARCHIVE" "$TMP/archive.tar.gz"
    ;;
esac

# Reject absolute paths and parent-directory traversal before extracting.
LISTING="$(tar -tzf "$TMP/archive.tar.gz")"
if grep -Eq '(^/|(^|/)\.\.(/|$))' <<< "$LISTING"; then
  echo "error: archive contains unsafe paths; refusing to restore" >&2
  exit 1
fi

mkdir -m 0750 "$TMP/data"
tar -xzpf "$TMP/archive.tar.gz" -C "$TMP/data"

if [[ ! -f "$TMP/data/writer.db" ]]; then
  echo "error: archive does not contain writer.db at its root; refusing to restore" >&2
  exit 1
fi
if [[ ! -d "$TMP/data/uploads" ]]; then
  echo "warning: archive has no uploads/ directory; creating an empty one" >&2
  mkdir -m 0750 "$TMP/data/uploads"
fi
if [[ ! -d "$TMP/data/.cache" ]]; then
  mkdir -m 0750 "$TMP/data/.cache"
fi

if command -v sqlite3 >/dev/null 2>&1; then
  INTEGRITY="$(sqlite3 "$TMP/data/writer.db" "PRAGMA integrity_check;")"
  if [[ "$INTEGRITY" != "ok" ]]; then
    echo "error: restored database failed integrity_check: $INTEGRITY" >&2
    exit 1
  fi
else
  echo "warning: sqlite3 CLI not found; skipping SQLite integrity_check" >&2
fi

OLD_MODE=""
OLD_OWNER=""
if [[ -d "$DATA_DIR" ]]; then
  OLD_MODE="$(stat -c '%a' "$DATA_DIR" 2>/dev/null || true)"
  OLD_OWNER="$(stat -c '%u:%g' "$DATA_DIR" 2>/dev/null || true)"
  if [[ -n "$(ls -A "$DATA_DIR" 2>/dev/null || true)" && "$FORCE" != "1" ]]; then
    echo "error: $DATA_DIR is not empty; stop Writer and re-run with --force to replace it." >&2
    exit 2
  fi
fi

# Preserve the target directory's original mode/ownership where possible.
if [[ -n "$OLD_MODE" ]]; then
  chmod "$OLD_MODE" "$TMP/data" 2>/dev/null || true
fi
if [[ -n "$OLD_OWNER" && "$(id -u)" == "0" ]]; then
  chown -R "$OLD_OWNER" "$TMP/data" 2>/dev/null || true
fi

if [[ -e "$DATA_DIR" ]]; then
  if [[ -n "$(ls -A "$DATA_DIR" 2>/dev/null || true)" ]]; then
    OLD_DIR="${DATA_DIR}.pre-restore.$(date -u +%Y%m%dT%H%M%SZ)"
    mv "$DATA_DIR" "$OLD_DIR"
    echo "previous data directory kept at: $OLD_DIR"
  else
    rmdir "$DATA_DIR"
  fi
fi

mv "$TMP/data" "$DATA_DIR"
echo "restore complete: $DATA_DIR"
echo "start or restart the Writer service to use the restored data."

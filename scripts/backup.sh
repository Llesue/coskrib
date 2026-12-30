#!/usr/bin/env bash
# Writer backup: consistent SQLite online backup + uploads, optional encryption.
#
# Usage:
#   scripts/backup.sh [--output DIR] [--data-dir DIR] [--no-encrypt]
#   DATA_DIR=/var/lib/writer BACKUP_DIR=/var/backups/writer scripts/backup.sh
#
# Environment:
#   DATA_DIR           data directory containing writer.db and uploads/
#                      (default: /var/lib/writer)
#   BACKUP_DIR         where timestamped archives are written
#                      (default: ./backups; positional argument also accepted)
#   BACKUP_PASSPHRASE  if set, encrypt the archive with gpg (preferred) or age
#   TMPDIR             scratch space for the temporary staging directory
#
# Notes:
#   - Uses `sqlite3 ".backup"` so the database is copied consistently while the
#     server is running (including WAL mode). Do not copy writer.db by hand.
#   - gpg symmetric encryption is non-interactive (AES256, passphrase via fd).
#     age passphrase mode (`age -p`) requires an interactive TTY; for
#     unattended age backups use BACKUP_PASSPHRASE unset + your own recipient
#     wrapper, or install gpg.
set -Eeuo pipefail

usage() {
  sed -n '2,/^set -Eeuo/p' "$0" | sed '$d' | sed 's/^# \{0,1\}//'
}

DATA_DIR="${DATA_DIR:-/var/lib/writer}"
BACKUP_DIR="${BACKUP_DIR:-./backups}"
ENCRYPT=1

while [[ $# -gt 0 ]]; do
  case "$1" in
    -h|--help)
      usage
      exit 0
      ;;
    -o|--output)
      [[ $# -ge 2 ]] || { echo "error: $1 requires a directory" >&2; exit 2; }
      BACKUP_DIR="$2"
      shift 2
      ;;
    --data-dir)
      [[ $# -ge 2 ]] || { echo "error: $1 requires a directory" >&2; exit 2; }
      DATA_DIR="$2"
      shift 2
      ;;
    --no-encrypt)
      ENCRYPT=0
      shift
      ;;
    -*)
      echo "error: unknown option: $1" >&2
      usage >&2
      exit 2
      ;;
    *)
      BACKUP_DIR="$1"
      shift
      ;;
  esac
done

DB="$DATA_DIR/writer.db"
UPLOADS="$DATA_DIR/uploads"

if [[ ! -f "$DB" ]]; then
  echo "error: database not found: $DB (set DATA_DIR)" >&2
  exit 1
fi

if ! command -v sqlite3 >/dev/null 2>&1; then
  echo "error: sqlite3 CLI is required for a consistent online backup." >&2
  echo "       Install it (e.g. apt-get install sqlite3) or use the Docker image," >&2
  echo "       which ships sqlite3 and this script as /usr/local/bin/writer-backup." >&2
  exit 1
fi

umask 077
mkdir -p "$BACKUP_DIR"
BACKUP_DIR="$(cd "$BACKUP_DIR" && pwd)"

STAMP="$(date -u +%Y%m%dT%H%M%SZ)"
TMP="$(mktemp -d "${TMPDIR:-/tmp}/writer-backup.XXXXXX")"
cleanup() {
  rm -rf "$TMP"
}
trap cleanup EXIT INT TERM

case "$TMP" in
  *\'*)
    echo "error: TMPDIR must not contain single quotes" >&2
    exit 1
    ;;
esac

# Consistent online copy of the live SQLite database (WAL safe).
sqlite3 "$DB" ".timeout 5000" ".backup '$TMP/writer.db'"

# Verify the copy before archiving.
INTEGRITY="$(sqlite3 "$TMP/writer.db" "PRAGMA integrity_check;")"
if [[ "$INTEGRITY" != "ok" ]]; then
  echo "error: backup database failed integrity_check: $INTEGRITY" >&2
  exit 1
fi

mkdir -p "$TMP/stage/uploads" "$TMP/stage/.cache"
mv "$TMP/writer.db" "$TMP/stage/writer.db"
if [[ -d "$UPLOADS" ]]; then
  cp -a "$UPLOADS/." "$TMP/stage/uploads/"
fi
if [[ -d "$DATA_DIR/.cache" ]]; then
  cp -a "$DATA_DIR/.cache/." "$TMP/stage/.cache/"
fi

{
  echo "format=writer-backup-v1"
  echo "created_at=$(date -u +%Y-%m-%dT%H:%M:%SZ)"
  echo "db_integrity=ok"
} > "$TMP/stage/BACKUP_INFO"

tar -C "$TMP/stage" -czf "$TMP/archive.tar.gz" writer.db uploads .cache BACKUP_INFO

PLAIN_OUT="$BACKUP_DIR/writer-backup-$STAMP.tar.gz"
OUT="$PLAIN_OUT"

if [[ "$ENCRYPT" == "1" && -n "${BACKUP_PASSPHRASE:-}" ]]; then
  if command -v gpg >/dev/null 2>&1; then
    OUT="$PLAIN_OUT.gpg"
    printf '%s' "$BACKUP_PASSPHRASE" | gpg --batch --yes --quiet \
      --pinentry-mode loopback --passphrase-fd 0 \
      --symmetric --cipher-algo AES256 --s2k-digest-algo SHA512 \
      --output "$TMP/out" "$TMP/archive.tar.gz"
  elif command -v age >/dev/null 2>&1; then
    OUT="$PLAIN_OUT.age"
    if [[ ! -t 0 ]]; then
      echo "error: BACKUP_PASSPHRASE with age requires an interactive TTY (age -p)." >&2
      echo "       Install gpg for non-interactive passphrase backups, or unset BACKUP_PASSPHRASE." >&2
      exit 1
    fi
    age -p -o "$TMP/out" "$TMP/archive.tar.gz"
  else
    echo "error: BACKUP_PASSPHRASE is set but neither gpg nor age is installed." >&2
    exit 1
  fi
else
  cp "$TMP/archive.tar.gz" "$TMP/out"
fi

mv "$TMP/out" "$OUT"
chmod 600 "$OUT"

echo "backup created: $OUT"
echo "size: $(wc -c < "$OUT" | tr -d ' ') bytes"

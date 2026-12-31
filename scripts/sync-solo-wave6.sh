#!/bin/sh
set -eu

# WAL-consistent online sync of Solo Wave-6 SQLite DB and optional status sidecar from Cosmo.
# Never touches legacy solo-bayes.sqlite or solo-bayes-status.json.

COSMO_HOST="${COSMO_HOST:-cosmo}"
LOCAL_DATA_DIR="${LLLAB_SOLO_DATA_DIR:-${XDG_DATA_HOME:-$HOME/.local/share}/lablife}"
REMOTE_DATA_DIR_OVERRIDE="${COSMO_SOLO_DATA_DIR:-}"
DB_STEM="${SOLO_BAYES_DB_STEM:-}"

for tool in ssh mktemp; do
  if ! command -v "$tool" >/dev/null 2>&1; then
    printf 'error: required command `%s` not found on PATH.\n' "$tool" >&2
    exit 1
  fi
done

if [ -z "$DB_STEM" ]; then
  DB_STEM="$(
    ssh -o BatchMode=yes -o ConnectTimeout=5 -- "$COSMO_HOST" sh -s -- "$REMOTE_DATA_DIR_OVERRIDE" <<'REMOTE_DETECT_EOF'
set -eu
DATA_DIR="${1:-${XDG_DATA_HOME:-$HOME/.local/share}/lablife}"
if [ -f "$DATA_DIR/solo-bayes-wave65.sqlite" ]; then
  printf 'solo-bayes-wave65\n'
else
  printf 'solo-bayes-wave6\n'
fi
REMOTE_DETECT_EOF
  )"
fi

DB_NAME="${DB_STEM}.sqlite"
STATUS_NAME="${DB_STEM}-status.json"

mkdir -p "$LOCAL_DATA_DIR"

LOCAL_TMP_DB=""
LOCAL_TMP_STATUS=""
cleanup() {
  if [ -n "$LOCAL_TMP_DB" ] && [ -e "$LOCAL_TMP_DB" ]; then
    rm -f "$LOCAL_TMP_DB"
  fi
  if [ -n "$LOCAL_TMP_STATUS" ] && [ -e "$LOCAL_TMP_STATUS" ]; then
    rm -f "$LOCAL_TMP_STATUS"
  fi
}
trap cleanup EXIT INT TERM

validate_json_file() {
  json_path="$1"
  if command -v python3 >/dev/null 2>&1; then
    python3 -m json.tool "$json_path" >/dev/null
  elif command -v jq >/dev/null 2>&1; then
    jq empty "$json_path" >/dev/null
  elif command -v node >/dev/null 2>&1; then
    node -e "JSON.parse(require('fs').readFileSync(process.argv[1],'utf8'))" "$json_path"
  else
    [ -s "$json_path" ]
  fi
}

LOCAL_TMP_DB="$(mktemp "$LOCAL_DATA_DIR/.${DB_NAME}.XXXXXX")"
printf 'Backing up %s from %s (WAL-safe online snapshot)...\n' "$DB_NAME" "$COSMO_HOST" >&2

# Stream a verified non-WAL SQLite backup over stdout so the remote trap always removes its temp dir.
ssh -o BatchMode=yes -o ConnectTimeout=5 -- "$COSMO_HOST" sh -s -- "$DB_NAME" "$REMOTE_DATA_DIR_OVERRIDE" > "$LOCAL_TMP_DB" <<'REMOTE_DB_EOF'
set -eu
DB_NAME="$1"
DATA_DIR="${2:-${XDG_DATA_HOME:-$HOME/.local/share}/lablife}"
SRC="$DATA_DIR/$DB_NAME"

if [ ! -f "$SRC" ]; then
  printf 'error: remote database not found: %s\n' "$SRC" >&2
  exit 1
fi

TMP_DIR="$(mktemp -d "${TMPDIR:-/tmp}/solo-wave6-backup.XXXXXX")"
TMP_DB="$TMP_DIR/$DB_NAME"
cleanup_remote() {
  rm -rf "$TMP_DIR"
}
trap cleanup_remote EXIT INT TERM

if command -v sqlite3 >/dev/null 2>&1; then
  sqlite3 "$SRC" ".timeout 15000" ".backup '$TMP_DB'" >&2
  sqlite3 "$TMP_DB" "PRAGMA journal_mode=DELETE;" >/dev/null
  CHECK="$(sqlite3 "$TMP_DB" "PRAGMA quick_check;")"
  if [ "$CHECK" != "ok" ]; then
    printf 'error: sqlite3 quick_check failed: %s\n' "$CHECK" >&2
    exit 1
  fi
elif command -v python3 >/dev/null 2>&1; then
  python3 - "$SRC" "$TMP_DB" <<'PY_EOF'
import sqlite3, sys
src_path, dst_path = sys.argv[1], sys.argv[2]
src = sqlite3.connect(src_path, timeout=15.0)
dst = sqlite3.connect(dst_path)
try:
    src.backup(dst)
    dst.execute("PRAGMA journal_mode=DELETE;")
    row = dst.execute("PRAGMA quick_check;").fetchone()
    if not row or row[0] != "ok":
        sys.stderr.write(f"error: python sqlite3 quick_check failed: {row}\n")
        sys.exit(1)
    dst.commit()
finally:
    dst.close()
    src.close()
PY_EOF
else
  printf 'error: neither sqlite3 nor python3 is installed on remote host.\n' >&2
  exit 1
fi

cat "$TMP_DB"
REMOTE_DB_EOF

if [ ! -s "$LOCAL_TMP_DB" ]; then
  printf 'error: received empty backup for %s; aborting without modifying local file.\n' "$DB_NAME" >&2
  exit 1
fi

# Backup copy uses journal_mode=DELETE, so clear any stale local WAL/SHM before atomic swap.
rm -f "$LOCAL_DATA_DIR/${DB_NAME}-wal" "$LOCAL_DATA_DIR/${DB_NAME}-shm"
mv -f "$LOCAL_TMP_DB" "$LOCAL_DATA_DIR/$DB_NAME"
LOCAL_TMP_DB=""
rm -f "$LOCAL_DATA_DIR/${DB_NAME}-wal" "$LOCAL_DATA_DIR/${DB_NAME}-shm"
printf 'Synced %s -> %s/%s\n' "$DB_NAME" "$LOCAL_DATA_DIR" "$DB_NAME" >&2

LOCAL_TMP_STATUS="$(mktemp "$LOCAL_DATA_DIR/.${STATUS_NAME}.XXXXXX")"
STATUS_RC=0
ssh -o BatchMode=yes -o ConnectTimeout=5 -- "$COSMO_HOST" sh -s -- "$STATUS_NAME" "$REMOTE_DATA_DIR_OVERRIDE" > "$LOCAL_TMP_STATUS" <<'REMOTE_STATUS_EOF' || STATUS_RC=$?
set -eu
STATUS_NAME="$1"
DATA_DIR="${2:-${XDG_DATA_HOME:-$HOME/.local/share}/lablife}"
SRC="$DATA_DIR/$STATUS_NAME"
if [ ! -f "$SRC" ]; then
  exit 3
fi
cat "$SRC"
REMOTE_STATUS_EOF

if [ "$STATUS_RC" -eq 0 ]; then
  if ! validate_json_file "$LOCAL_TMP_STATUS"; then
    printf 'error: synced %s failed JSON validation; aborting sidecar swap.\n' "$STATUS_NAME" >&2
    exit 1
  fi
  mv -f "$LOCAL_TMP_STATUS" "$LOCAL_DATA_DIR/$STATUS_NAME"
  LOCAL_TMP_STATUS=""
  printf 'Synced %s -> %s/%s\n' "$STATUS_NAME" "$LOCAL_DATA_DIR" "$STATUS_NAME" >&2
elif [ "$STATUS_RC" -eq 3 ]; then
  printf 'Note: %s not yet present on %s; skipped.\n' "$STATUS_NAME" "$COSMO_HOST" >&2
else
  printf 'error: failed fetching %s from %s (exit %d).\n' "$STATUS_NAME" "$COSMO_HOST" "$STATUS_RC" >&2
  exit "$STATUS_RC"
fi

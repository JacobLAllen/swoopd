#!/bin/sh
# Runs inside the swoopd-backup container.
#
# Usage:
#   swoopd-backup          make a snapshot and back it up off-site
#   swoopd-backup init     create the restic repository (run once)
#
# A fixed staging path keeps restore paths predictable. It lives under
# /data/tmp and is removed on exit. Swoopd's own backup cleanup only removes
# names that start with backup- or import-, so it leaves this folder alone.
set -eu
umask 077

DATA_DIR="${DATA_DIR:-/data}"
DB_PATH="$DATA_DIR/swoopd.db"
SNAPSHOT_DIR="$DATA_DIR/tmp/swoopd-snapshot"
SNAPSHOT_DB="$SNAPSHOT_DIR/swoopd.db"
LOCK_FILE="$DATA_DIR/tmp/swoopd-backup.lock"
RESTIC_HOST="swoopd"
KEEP_DAILY="${BACKUP_KEEP_DAILY:-7}"
KEEP_WEEKLY="${BACKUP_KEEP_WEEKLY:-4}"
KEEP_MONTHLY="${BACKUP_KEEP_MONTHLY:-6}"

export RESTIC_CACHE_DIR="${RESTIC_CACHE_DIR:-/tmp/restic-cache}"
export HOME="${HOME:-/tmp}"

log() {
  printf '%s [swoopd-backup] %s\n' "$(date -u +%Y-%m-%dT%H:%M:%SZ)" "$*"
}

fail() {
  printf '%s [swoopd-backup] error: %s\n' "$(date -u +%Y-%m-%dT%H:%M:%SZ)" "$*" >&2
  exit 1
}

usage() {
  echo "Usage: swoopd-backup [init]" >&2
}

need_restic_config() {
  if [ -z "${RESTIC_REPOSITORY:-}" ]; then
    fail "RESTIC_REPOSITORY is not set. Add the backup values to .env (see .env.production.example)."
  fi
  if [ -z "${RESTIC_PASSWORD:-}" ]; then
    fail "RESTIC_PASSWORD is not set. Add the backup values to .env (see .env.production.example)."
  fi
}

case "${1:-backup}" in
  init)
    [ "$#" -le 1 ] || { usage; exit 2; }
    need_restic_config
    log "Initializing restic repository"
    exec restic init
    ;;
  backup)
    [ "$#" -eq 0 ] || { usage; exit 2; }
    ;;
  -h|--help)
    usage
    exit 0
    ;;
  *)
    usage
    exit 2
    ;;
esac

need_restic_config
[ -f "$DB_PATH" ] || fail "database not found at $DB_PATH (start Swoopd once first)"

for count in "$KEEP_DAILY" "$KEEP_WEEKLY" "$KEEP_MONTHLY"; do
  case "$count" in
    ''|*[!0-9]*) fail "BACKUP_KEEP_DAILY, BACKUP_KEEP_WEEKLY, and BACKUP_KEEP_MONTHLY must be whole numbers" ;;
  esac
done

mkdir -p "$DATA_DIR/tmp"
exec 9>"$LOCK_FILE"
if ! flock -n 9; then
  fail "another backup is already running"
fi

cleanup() {
  rm -rf "$SNAPSHOT_DIR"
}
trap cleanup EXIT
trap 'exit 130' INT
trap 'exit 143' TERM HUP

rm -rf "$SNAPSHOT_DIR"
mkdir -m 700 "$SNAPSHOT_DIR"

log "Making a consistent database snapshot with VACUUM INTO"
# VACUUM INTO reads one transaction, so the copy is complete even while
# Swoopd is writing to the live database in WAL mode.
sqlite3 "$DB_PATH" <<EOF
.timeout 30000
VACUUM INTO '$SNAPSHOT_DB';
EOF
chmod 600 "$SNAPSHOT_DB"

CHECK="$(sqlite3 "$SNAPSHOT_DB" 'PRAGMA integrity_check;')"
if [ "$CHECK" != "ok" ]; then
  fail "database snapshot failed integrity_check: $CHECK"
fi
log "Database snapshot passed integrity_check"

set -- --host "$RESTIC_HOST" --tag swoopd "$SNAPSHOT_DB"
if [ -d "$DATA_DIR/uploads" ]; then
  set -- "$@" "$DATA_DIR/uploads"
fi
if [ -d "$DATA_DIR/thumbs" ]; then
  set -- "$@" "$DATA_DIR/thumbs"
fi
if [ -f "$DATA_DIR/secret.key" ]; then
  set -- "$@" "$DATA_DIR/secret.key"
else
  log "secret.key not found; sessions rely on APP_SECRET from the environment"
fi

log "Copying the snapshot, uploads, thumbnails, and secret to restic"
restic backup "$@"

log "Applying retention (${KEEP_DAILY} daily, ${KEEP_WEEKLY} weekly, ${KEEP_MONTHLY} monthly)"
restic forget \
  --host "$RESTIC_HOST" \
  --tag swoopd \
  --keep-daily "$KEEP_DAILY" \
  --keep-weekly "$KEEP_WEEKLY" \
  --keep-monthly "$KEEP_MONTHLY" \
  --prune

log "Backup finished"

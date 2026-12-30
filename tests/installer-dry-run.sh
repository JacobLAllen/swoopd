#!/usr/bin/env bash
# Dry-run test for scripts/vps-install.sh with fake test answers.
#
# Usage:
#   bash tests/installer-dry-run.sh
#
# Runs the VPS installer with --dry-run --prompt-stdin twice: once for a new
# install with backups enabled, and once for an update of an existing install.
# It checks the planned actions, the preview .env file, and that the installer
# changes nothing outside its temporary folders. All answers are fake test
# values. Needs bash, tar, and the usual core tools.

set -euo pipefail

SRC="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
INSTALLER="$SRC/scripts/vps-install.sh"

say() { printf '\n===== %s =====\n' "$*"; }
pass() { printf 'PASS: %s\n' "$*"; }
fail() { printf 'FAIL: %s\n' "$*" >&2; exit 1; }

[ -f "$INSTALLER" ] || fail "missing $INSTALLER"
for tool in bash tar mktemp stat grep; do
  command -v "$tool" >/dev/null 2>&1 || fail "$tool is required"
done

# Git Bash on Windows does not store Unix file modes, so skip mode checks there.
IS_WINDOWS=0
case "$(uname -s 2>/dev/null || true)" in
  MINGW*|MSYS*|CYGWIN*) IS_WINDOWS=1 ;;
esac

expect_private() { # file, description
  if [ "$IS_WINDOWS" = 1 ]; then
    return 0
  fi
  local mode
  mode="$(stat -c '%a' "$1")"
  if [ "$mode" != "600" ]; then
    fail "$2 is not private (mode $mode, expected 600)"
  fi
}

WORK="$(mktemp -d "${TMPDIR:-/tmp}/swoopd-installer-test.XXXXXX")"
trap 'rm -rf "$WORK"' EXIT
RUN_TMP="$WORK/tmp"
OUT="$WORK/out"
mkdir -p "$RUN_TMP" "$OUT"

if command -v git >/dev/null 2>&1 && [ -d "$SRC/.git" ]; then
  REPO_STATUS_BEFORE="$(git -C "$SRC" status --porcelain 2>/dev/null || true)"
else
  REPO_STATUS_BEFORE=""
fi

run_install() { # log file, installer arguments... (answers on standard input)
  local log=$1 rc=0
  shift
  TMPDIR="$RUN_TMP" bash "$INSTALLER" "$@" >"$log" 2>&1 || rc=$?
  if [ "$rc" -ne 0 ]; then
    printf 'FAIL: installer exited with code %s. Output:\n' "$rc" >&2
    cat "$log" >&2
    exit 1
  fi
}

expect_log() { # log file, expected text
  if ! grep -qF -- "$2" "$1"; then
    printf 'FAIL: output is missing: %s\n' "$2" >&2
    printf -- '--- output ---\n' >&2
    cat "$1" >&2
    exit 1
  fi
}

expect_file() { # file, expected line
  if ! grep -qFx -- "$2" "$1"; then
    printf 'FAIL: %s is missing the line: %s\n' "$1" "$2" >&2
    cat "$1" >&2
    exit 1
  fi
}

say "New install: dry run with test answers and backups enabled"
NEW_DIR="$WORK/new-install"
run_install "$OUT/fresh.log" --dry-run --prompt-stdin --dir "$NEW_DIR" <<'EOF'
files.example.com
Swoopd CI
admin
Correct-Horse-9-Battery
Correct-Horse-9-Battery
n
help@files.example.com
y
smtps://smtp.example.com:465
smtp-user
TestSmtpPass789
swoopd@files.example.com
y
s3:s3.us-west-004.backblazeb2.com/swoopd-backups
TestBackupPass123
TestBackupPass123
TestKeyId123
TestSecretKey456
us-west-004
y
EOF
cat "$OUT/fresh.log"

expect_log "$OUT/fresh.log" "Web address:     https://files.example.com"
expect_log "$OUT/fresh.log" "Install folder:  $NEW_DIR"
expect_log "$OUT/fresh.log" "Admin username:  admin"
expect_log "$OUT/fresh.log" "Open sign-up:    off"
expect_log "$OUT/fresh.log" "Contact email:   help@files.example.com"
expect_log "$OUT/fresh.log" "Outbound email:  yes (SMTP)"
expect_log "$OUT/fresh.log" "Nightly backups: yes"
expect_log "$OUT/fresh.log" "cd $NEW_DIR && docker compose --profile https up -d --build"
expect_log "$OUT/fresh.log" "POST http://127.0.0.1:3000/api/setup (admin 'admin', open sign-up: false)"
expect_log "$OUT/fresh.log" "curl https://files.example.com/api/healthcheck"
expect_log "$OUT/fresh.log" "cd $NEW_DIR && ./scripts/backup.sh init"
expect_log "$OUT/fresh.log" "cd $NEW_DIR && ./scripts/backup.sh"
expect_log "$OUT/fresh.log" "Write /etc/cron.d/swoopd-backup (daily at 03:15 server time)"
expect_log "$OUT/fresh.log" "Dry run complete. Nothing on this server was changed."
[ ! -e "$NEW_DIR" ] || fail "the dry run created the install folder $NEW_DIR"

PREVIEW_DIR="$RUN_TMP/swoopd-dry-run"
PREVIEW_ENV="$PREVIEW_DIR/.env"
[ -f "$PREVIEW_ENV" ] || fail "the dry run did not write the preview .env file"
expect_log "$OUT/fresh.log" "Wrote preview $PREVIEW_ENV"
expect_file "$PREVIEW_ENV" "SWOOPD_DOMAIN='files.example.com'"
expect_file "$PREVIEW_ENV" "PUBLIC_URL='https://files.example.com'"
expect_file "$PREVIEW_ENV" "RESTIC_REPOSITORY='s3:s3.us-west-004.backblazeb2.com/swoopd-backups'"
expect_file "$PREVIEW_ENV" "RESTIC_PASSWORD='TestBackupPass123'"
expect_file "$PREVIEW_ENV" "AWS_ACCESS_KEY_ID='TestKeyId123'"
expect_file "$PREVIEW_ENV" "AWS_SECRET_ACCESS_KEY='TestSecretKey456'"
expect_file "$PREVIEW_ENV" "AWS_DEFAULT_REGION='us-west-004'"
expect_file "$PREVIEW_ENV" "SMTP_URL='smtps://smtp.example.com:465'"
expect_file "$PREVIEW_ENV" "SMTP_USERNAME='smtp-user'"
expect_file "$PREVIEW_ENV" "SMTP_PASSWORD='TestSmtpPass789'"
expect_file "$PREVIEW_ENV" "MAIL_FROM='swoopd@files.example.com'"
expect_private "$PREVIEW_ENV" "the preview .env file"
if grep -qF 'Correct-Horse-9-Battery' "$OUT/fresh.log" ||
  grep -qF 'TestBackupPass123' "$OUT/fresh.log" ||
  grep -qF 'TestSecretKey456' "$OUT/fresh.log" ||
  grep -qF 'TestSmtpPass789' "$OUT/fresh.log"; then
  fail "the dry-run output showed a secret answer"
fi
pass "new-install dry run planned the steps and wrote a private preview .env"

say "Existing install: dry run of the update path"
EXISTING_DIR="$WORK/existing"
mkdir -p "$EXISTING_DIR"
cat > "$EXISTING_DIR/.env" <<'EOF'
SWOOPD_DOMAIN='files.example.com'
PUBLIC_URL='https://files.example.com'
RESTIC_REPOSITORY='s3:s3.us-west-004.backblazeb2.com/swoopd-backups'
RESTIC_PASSWORD='TestBackupPass123'
EOF
chmod 600 "$EXISTING_DIR/.env"
cp "$EXISTING_DIR/.env" "$OUT/existing.env.before"
printf 'keep me\n' > "$EXISTING_DIR/marker.txt"

run_install "$OUT/update.log" --dry-run --prompt-stdin --dir "$EXISTING_DIR" <<'EOF'
y
y
EOF
cat "$OUT/update.log"

expect_log "$OUT/update.log" "Found an existing Swoopd install in $EXISTING_DIR (https://files.example.com)."
expect_log "$OUT/update.log" "Mode:            update the existing install (keep .env and data)"
expect_log "$OUT/update.log" "Backing up data before the update"
expect_log "$OUT/update.log" "cd $EXISTING_DIR && ./scripts/backup.sh"
expect_log "$OUT/update.log" "Keeping the existing configuration"
expect_log "$OUT/update.log" "$EXISTING_DIR/.env stays as it is."
expect_log "$OUT/update.log" "cd $EXISTING_DIR && docker compose --profile backup build backup"
expect_log "$OUT/update.log" "Keep the existing admin account"
expect_log "$OUT/update.log" "Dry run complete. Nothing on this server was changed."
cmp -s "$OUT/existing.env.before" "$EXISTING_DIR/.env" || fail "the update dry run changed the existing .env file"
expect_private "$EXISTING_DIR/.env" "the existing .env file"
[ -f "$EXISTING_DIR/marker.txt" ] || fail "the update dry run removed an existing file"
[ ! -e "$EXISTING_DIR/docker-compose.yml" ] || fail "the update dry run copied files into the install folder"
[ ! -e "$PREVIEW_ENV" ] || fail "the update dry run wrote a preview .env file"
pass "update dry run kept the existing install and files untouched"

if command -v git >/dev/null 2>&1 && [ -d "$SRC/.git" ]; then
  REPO_STATUS_AFTER="$(git -C "$SRC" status --porcelain 2>/dev/null || true)"
  [ "$REPO_STATUS_BEFORE" = "$REPO_STATUS_AFTER" ] || fail "the dry runs changed files in the repository"
  pass "repository files are unchanged"
fi

say "ALL INSTALLER DRY-RUN TESTS PASSED"

#!/usr/bin/env bash
# Swoopd one-command VPS installer.
#
# Run on a fresh Ubuntu or Debian server as root:
#   curl -fsSL https://raw.githubusercontent.com/JacobLAllen/swoopd/main/scripts/vps-install.sh -o /tmp/swoopd-install.sh
#   sudo bash /tmp/swoopd-install.sh
#
# Or from a checkout of the Swoopd folder:
#   sudo bash scripts/vps-install.sh
#
# The installer asks for the information it needs, installs Docker when it is
# missing, downloads the Swoopd files from GitHub (unless it runs from a
# checkout), writes .env, starts Swoopd behind Caddy with automatic HTTPS,
# creates the admin account, and can set up nightly off-site backups.
#
# Environment variables:
#   SWOOPD_REPO=owner/repo    GitHub repository to download (default: JacobLAllen/swoopd)
#   SWOOPD_REF=main           Branch, tag, or commit to download (default: main)
#   SWOOPD_ARCHIVE_URL=URL    Download the source from this .tar.gz URL instead
#   SWOOPD_SOURCE_DIR=DIR     Use Swoopd files from this local folder

set -Eeuo pipefail

DEFAULT_REPO="JacobLAllen/swoopd"
DEFAULT_REF="main"
DEFAULT_DIR="/opt/swoopd"
SERVICE_PORT=3000
MIN_FREE_KB=5242880
COMMON_PASSWORDS="1234567890 123456789012 123456789abc abc1234567 password password1 password12 password123 password1234 passw0rd p@ssw0rd p@ssword1 qwertyuiop qwerty1234 qwerty12345 1q2w3e4r5t letmein123 welcome123 welcome1234 admin12345 administrator iloveyou123 football123 baseball123 monkey1234 dragon1234 sunshine12 princess12 trustno123 changeme123 changeme1234 secret1234 swoopd1234 swoopdadmin mysecret123 correcthorse"

REPO="${SWOOPD_REPO:-$DEFAULT_REPO}"
REF="${SWOOPD_REF:-$DEFAULT_REF}"
ARCHIVE_URL="${SWOOPD_ARCHIVE_URL:-}"
SOURCE_DIR="${SWOOPD_SOURCE_DIR:-}"
TARGET_DIR="$DEFAULT_DIR"
DRY_RUN=0
PROMPT_STDIN=0

TMP_DIR=""
STAGE_DIR=""
SRC_DIR=""
EXISTING=0
DOMAIN=""
PUBLIC_URL=""
INSTANCE_NAME="Swoopd"
ADMIN_USER=""
ADMIN_PASS=""
REGISTRATION="false"
ADMIN_CREATED=0
DO_BACKUPS=0
BACKUPS_SCHEDULED=0
BACKUP_REPO=""
BACKUP_PASS=""
BACKUP_PASS_GENERATED=0
AWS_KEY_ID=""
AWS_SECRET=""
AWS_REGION=""
CONTACT_EMAIL=""
DO_EMAIL=0
SMTP_URL=""
SMTP_USERNAME=""
SMTP_PASSWORD=""
MAIL_FROM=""

if [ -t 1 ]; then
  C_STEP=$'\033[1;36m'
  C_WARN=$'\033[1;33m'
  C_ERR=$'\033[1;31m'
  C_OFF=$'\033[0m'
else
  C_STEP=""
  C_WARN=""
  C_ERR=""
  C_OFF=""
fi

say() { printf '%s\n' "$*"; }
step() { printf '\n%s==> %s%s\n' "$C_STEP" "$*" "$C_OFF"; }
warn() { printf '%sWarning:%s %s\n' "$C_WARN" "$C_OFF" "$*" >&2; }
die() { printf '%sError:%s %s\n' "$C_ERR" "$C_OFF" "$*" >&2; exit 1; }

# Print planned actions in a dry run and return 0. Return 1 in a real run, so
# callers can write: dry_note "..." && return 0
dry_note() {
  [ "$DRY_RUN" = 1 ] || return 1
  local line
  for line in "$@"; do
    say "[dry-run] $line"
  done
}

# Show a step title and planned actions in a dry run, then return 0.
dry_step() {
  local title=$1
  shift
  [ "$DRY_RUN" = 1 ] || return 1
  step "$title"
  dry_note "$@"
}

usage() {
  cat <<'EOF'
Swoopd VPS installer

Runs on a fresh Ubuntu or Debian server as root. It asks for the settings it
needs, installs Docker when missing, downloads Swoopd (unless it runs from a
checkout), writes .env, starts Swoopd behind Caddy with HTTPS, creates the
admin account, and can set up nightly off-site backups.

Usage: vps-install.sh [options]

Options:
  --dir DIR          Install folder (default /opt/swoopd)
  --repo OWNER/REPO  GitHub repository to download (default JacobLAllen/swoopd)
  --ref REF          Branch, tag, or commit to download (default main)
  --dry-run          Ask the questions and show the steps; change nothing on the server
  --prompt-stdin     Read answers from standard input (for automated tests)
  -h, --help         Show this help

Environment:
  SWOOPD_REPO, SWOOPD_REF   Same as --repo and --ref
  SWOOPD_ARCHIVE_URL        Download the source from this .tar.gz URL instead
  SWOOPD_SOURCE_DIR         Use Swoopd files from this local folder

From GitHub (save the script first so the installer can ask questions):
  curl -fsSL https://raw.githubusercontent.com/JacobLAllen/swoopd/main/scripts/vps-install.sh -o /tmp/swoopd-install.sh
  sudo bash /tmp/swoopd-install.sh
EOF
}

parse_args() {
  while [ $# -gt 0 ]; do
    case "$1" in
      --dir)
        [ $# -ge 2 ] || die "--dir needs a folder."
        TARGET_DIR="$2"
        shift 2
        ;;
      --repo)
        [ $# -ge 2 ] || die "--repo needs OWNER/REPO."
        REPO="$2"
        shift 2
        ;;
      --ref)
        [ $# -ge 2 ] || die "--ref needs a branch, tag, or commit."
        REF="$2"
        shift 2
        ;;
      --dry-run)
        DRY_RUN=1
        shift
        ;;
      --prompt-stdin)
        PROMPT_STDIN=1
        shift
        ;;
      -h|--help)
        usage
        exit 0
        ;;
      *)
        die "Unknown option: $1 (try --help)"
        ;;
    esac
  done

  TARGET_DIR="${TARGET_DIR%/}"
  [ -n "$TARGET_DIR" ] || die "The install folder cannot be empty."
  case "$TARGET_DIR" in
    /*) ;;
    *) die "The install folder must be an absolute path, for example /opt/swoopd." ;;
  esac
  [ "$TARGET_DIR" != "/" ] || die "The install folder cannot be /."
  case "$TARGET_DIR" in
    *[[:space:]]*|*"'"*|*\\*) die "The install folder cannot contain spaces, single quotes, or backslashes." ;;
  esac
}

cleanup() {
  if [ -n "${TMP_DIR:-}" ] && [ -d "$TMP_DIR" ]; then
    rm -rf "$TMP_DIR"
  fi
}

on_error() {
  local code=$? line=${1:-?}
  printf '\n%sError:%s the installer stopped at line %s (exit code %s).\n' "$C_ERR" "$C_OFF" "$line" "$code" >&2
}

init_workdir() {
  TMP_DIR=$(mktemp -d "${TMPDIR:-/tmp}/swoopd-install.XXXXXX")
  trap cleanup EXIT
  trap 'on_error "$LINENO"' ERR
}

# ---------------------------------------------------------------- prompts --

# Read one answer from the terminal, or from standard input when --prompt-stdin
# is used. Prompts read /dev/tty so "curl ... | sudo bash" still works.
prompt_read() { # variable name, secret flag (0 or 1)
  local __var=$1 __secret=$2 __value=""
  if [ "$PROMPT_STDIN" = 1 ]; then
    if [ "$__secret" = 1 ]; then
      IFS= read -rs __value || die "Input ended before all questions were answered."
    else
      IFS= read -r __value || die "Input ended before all questions were answered."
    fi
  else
    if [ "$__secret" = 1 ]; then
      IFS= read -rs __value </dev/tty || die "Input closed. Install cancelled."
    else
      IFS= read -r __value </dev/tty || die "Input closed. Install cancelled."
    fi
  fi
  printf -v "$__var" '%s' "$__value"
}

ask() { # prompt, default
  local prompt=$1 default=${2-} value=""
  if [ -n "$default" ]; then
    printf '%s [%s]: ' "$prompt" "$default"
  else
    printf '%s: ' "$prompt"
  fi
  prompt_read value 0
  if [ -z "$value" ]; then
    value=$default
  fi
  REPLY=$value
}

ask_secret() { # prompt
  local prompt=$1 value=""
  printf '%s: ' "$prompt"
  prompt_read value 1
  printf '\n'
  REPLY=$value
}

# Ask until the answer passes a validator. The secret flag hides input like
# prompt_read. The transform changes the answer before the check: "trim"
# removes outer spaces, "lower" lowercases it.
ask_valid() { # variable name, secret flag (0 or 1), prompt, default, transform, validator, error message
  local __var=$1 __secret=$2 __prompt=$3 __default=$4 __transform=$5 __validator=$6 __message=$7 __value
  while true; do
    if [ "$__secret" = 1 ]; then
      ask_secret "$__prompt"
    else
      ask "$__prompt" "$__default"
    fi
    if [ "$__transform" = lower ]; then
      __value=${REPLY,,}
    else
      __value=$(trim "$REPLY")
    fi
    if "$__validator" "$__value"; then
      printf -v "$__var" '%s' "$__value"
      return 0
    fi
    say "$__message"
  done
}

ask_yes_no() { # prompt, default answer (y or n)
  local prompt=$1 default=${2:-n} hint answer
  if [ "$default" = "y" ]; then
    hint="[Y/n]"
  else
    hint="[y/N]"
  fi
  while true; do
    printf '%s %s: ' "$prompt" "$hint"
    prompt_read answer 0
    answer=${answer:-$default}
    case "${answer,,}" in
      y|yes) return 0 ;;
      n|no) return 1 ;;
      *) say "Please answer y or n." ;;
    esac
  done
}

# ------------------------------------------------------------- validation --

trim() {
  local value=$1
  value="${value#"${value%%[![:space:]]*}"}"
  value="${value%"${value##*[![:space:]]}"}"
  printf '%s' "$value"
}

valid_domain() {
  local domain=$1
  [ "${#domain}" -le 253 ] && [[ "$domain" =~ ^([a-z0-9]([a-z0-9-]{0,61}[a-z0-9])?\.)+[a-z]{2,63}$ ]]
}

valid_username() {
  [[ "$1" =~ ^[A-Za-z0-9_.-]{3,32}$ ]]
}

# Values written single-quoted to .env must not contain a single quote or a
# backslash, so Compose reads them back exactly as entered.
valid_env_text() {
  [ -n "$1" ] && [[ "$1" != *"'"* ]] && [[ "$1" != *\\* ]]
}

valid_key_text() {
  [[ "$1" =~ ^[A-Za-z0-9/+=._-]+$ ]]
}

valid_instance_name() {
  [ -n "$1" ] && [ "${#1}" -le 60 ]
}

valid_region() {
  [[ "$1" =~ ^[A-Za-z0-9-]+$ ]]
}

valid_env_text_optional() {
  [ -z "$1" ] || valid_env_text "$1"
}

valid_email_optional() {
  [ -z "$1" ] && return 0
  [ "${#1}" -le 254 ] && valid_env_text "$1" &&
    [[ "$1" =~ ^[A-Za-z0-9._%+-]+@[A-Za-z0-9.-]+\.[A-Za-z]{2,}$ ]]
}

valid_email_required() {
  [ -n "$1" ] && valid_email_optional "$1"
}

valid_smtp_url() {
  [ "${#1}" -le 300 ] && valid_env_text "$1" &&
    [[ "$1" =~ ^smtps?://[A-Za-z0-9.-]+(:[0-9]{1,5})?/?$ ]]
}

# Print the reason and return 1 when the admin password breaks the server rules.
admin_password_problem() { # password, username
  local password=$1 username=$2 lowered first i all_same=1 password_lower username_lower
  if [ "${#password}" -lt 10 ]; then
    printf '%s' "Use at least 10 characters."
    return 1
  fi
  if [ "${#password}" -gt 200 ]; then
    printf '%s' "Use 200 characters or fewer."
    return 1
  fi
  lowered=$(printf '%s' "$password" | tr '[:upper:]' '[:lower:]' | sed 's/^[[:space:]]*//; s/[[:space:]]*$//')
  case " $COMMON_PASSWORDS " in
    *" $lowered "*)
      printf '%s' "That password is too common. Choose a less predictable password."
      return 1
      ;;
  esac
  first=${password:0:1}
  for ((i = 1; i < ${#password}; i++)); do
    if [ "${password:i:1}" != "$first" ]; then
      all_same=0
      break
    fi
  done
  if [ "$all_same" = 1 ]; then
    printf '%s' "That password is too simple. Choose a less predictable password."
    return 1
  fi
  password_lower=$(printf '%s' "$password" | tr '[:upper:]' '[:lower:]')
  username_lower=$(printf '%s' "$username" | tr '[:upper:]' '[:lower:]')
  if [ "${#username_lower}" -ge 3 ]; then
    case "$password_lower" in
      *"$username_lower"*)
        printf '%s' "Password must not contain your username."
        return 1
        ;;
    esac
  fi
  return 0
}

json_escape() {
  local value=$1
  value=${value//\\/\\\\}
  value=${value//\"/\\\"}
  value=${value//$'\b'/\\b}
  value=${value//$'\f'/\\f}
  value=${value//$'\r'/\\r}
  value=${value//$'\n'/\\n}
  value=${value//$'\t'/\\t}
  printf '%s' "$value"
}

generate_backup_password() {
  local password
  password=$(head -c 48 /dev/urandom | base64 | tr -dc 'A-Za-z0-9' | cut -c1-32)
  if [ "${#password}" -ne 32 ]; then
    password=$(head -c 64 /dev/urandom | od -An -tx1 | tr -dc 'a-f0-9' | cut -c1-32)
  fi
  [ "${#password}" -eq 32 ] || die "Could not generate a backup password."
  REPLY=$password
}

# ------------------------------------------------------------- .env files --

env_get() { # file, key
  local file=$1 key=$2 line value
  line=$(grep -E "^${key}=" "$file" | tail -n 1 || true)
  if [ -z "$line" ]; then
    return 0
  fi
  value=${line#*=}
  case "$value" in
    \'*\') value=${value#\'}; value=${value%\'} ;;
    \"*\") value=${value#\"}; value=${value%\"} ;;
  esac
  printf '%s' "$value"
}

set_env() { # file, key, value (already single-quoted for Compose)
  local file=$1 key=$2 value=$3 tmp
  tmp=$(mktemp "${file}.XXXXXX")
  if ! ENV_VALUE="$value" awk -v key="$key" '
      BEGIN { done = 0 }
      index($0, key "=") == 1 { print key "=" ENVIRON["ENV_VALUE"]; done = 1; next }
      { print }
      END { if (!done) print key "=" ENVIRON["ENV_VALUE"] }
    ' "$file" > "$tmp"; then
    rm -f "$tmp"
    return 1
  fi
  mv "$tmp" "$file"
}

# ------------------------------------------------------------- questions --

ask_admin_username() {
  ask_valid ADMIN_USER 0 "Admin username" "admin" trim valid_username \
    "Use 3 to 32 letters, numbers, dots, dashes, or underscores."
}

ask_admin_password() {
  local password problem
  while true; do
    ask_secret "Admin password (at least 10 characters; input is hidden)"
    password=$REPLY
    if ! problem=$(admin_password_problem "$password" "$ADMIN_USER"); then
      say "$problem"
      continue
    fi
    ask_secret "Repeat the admin password"
    if [ "$REPLY" != "$password" ]; then
      say "The passwords do not match. Try again."
      continue
    fi
    ADMIN_PASS=$password
    return 0
  done
}

ask_admin_details() {
  ask_admin_username
  ask_admin_password
  if ask_yes_no "Allow anyone to create an account (open sign-up)?" n; then
    REGISTRATION="true"
  else
    REGISTRATION="false"
  fi
  ask_valid CONTACT_EMAIL 0 \
    "Contact email shown on the legal and contact pages" "" trim valid_email_required \
    "Enter a valid email address for visitors to reach you."
}

ask_backup_password() {
  local value
  while true; do
    ask_secret "Backup password (at least 12 characters; leave empty to generate a strong one)"
    value=$REPLY
    if [ -z "$value" ]; then
      generate_backup_password
      BACKUP_PASS=$REPLY
      BACKUP_PASS_GENERATED=1
      say "Generated backup password: $BACKUP_PASS"
      say "Save this password outside the server. Without it, backups cannot be restored."
      return 0
    fi
    if [ "${#value}" -lt 12 ]; then
      say "Use at least 12 characters, or leave empty to generate one."
      continue
    fi
    if [[ "$value" == *"'"* ]] || [[ "$value" == *\\* ]]; then
      say "Do not use single quotes or backslashes in the backup password."
      continue
    fi
    ask_secret "Repeat the backup password"
    if [ "$REPLY" != "$value" ]; then
      say "The passwords do not match. Try again."
      continue
    fi
    BACKUP_PASS=$value
    return 0
  done
}

ask_backup_settings() {
  DO_BACKUPS=1
  say ""
  say "Backups go to an S3-compatible bucket (Backblaze B2, Hetzner Object Storage, Cloudflare R2, Wasabi, or similar)."
  say "Create a private bucket and an access key first. You can change these values later in the .env file."
  ask_valid BACKUP_REPO 0 \
    "Backup bucket address (restic repository, for example s3:s3.us-west-004.backblazeb2.com/swoopd-backups)" \
    "" trim valid_env_text \
    "Enter the repository address. It cannot be empty or contain a single quote or backslash."
  ask_backup_password
  ask_valid AWS_KEY_ID 0 "Backup access key ID" "" trim valid_key_text \
    "Use only letters, numbers, and / + = . _ - characters."
  ask_valid AWS_SECRET 1 "Backup secret access key (input is hidden)" "" trim valid_key_text \
    "Use only letters, numbers, and / + = . _ - characters."
  ask_valid AWS_REGION 0 \
    "Backup bucket region (for example us-west-004 for Backblaze B2, auto for Cloudflare R2)" \
    "" trim valid_region \
    "Enter the region from your storage provider (letters, numbers, and dashes only)."
  say ""
}

ask_email_settings() {
  DO_EMAIL=1
  say ""
  say "Outbound email sends verification links and password reset links. Use an SMTP relay or mailbox provider account."
  say "You can change these values later in the .env file."
  ask_valid SMTP_URL 0 \
    "SMTP server address (for example smtps://smtp.example.com:465 or smtp://smtp.example.com:587)" \
    "" trim valid_smtp_url \
    "Enter an smtp:// or smtps:// address with no credentials, path, or spaces."
  ask_valid SMTP_USERNAME 0 "SMTP username (leave empty if the server needs no login)" "" trim valid_env_text_optional \
    "Do not use single quotes or backslashes."
  if [ -n "$SMTP_USERNAME" ]; then
    ask_valid SMTP_PASSWORD 1 "SMTP password (input is hidden)" "" trim valid_env_text \
      "Enter the SMTP password. It cannot be empty or contain single quotes or backslashes."
  fi
  ask_valid MAIL_FROM 0 \
    "From email address for outgoing mail" "swoopd@$DOMAIN" trim valid_email_required \
    "Enter a valid email address, like swoopd@$DOMAIN."
  say ""
}

ask_fresh_settings() {
  step "Questions"
  say "Answer a few questions. Press Enter to accept the default shown in brackets."
  ask_valid DOMAIN 0 "Domain name (for example files.example.com)" "" lower valid_domain \
    "Enter the domain name only, with no https://, path, or spaces."
  PUBLIC_URL="https://$DOMAIN"
  ask_valid INSTANCE_NAME 0 "Instance name shown in the dashboard" "Swoopd" trim valid_instance_name \
    "Use a name between 1 and 60 characters."
  ask_admin_details
  if ask_yes_no "Set up outbound email (SMTP) for password resets and verification now?" n; then
    ask_email_settings
  fi
  if ask_yes_no "Set up nightly off-site backups now?" n; then
    ask_backup_settings
  fi
}

load_existing_settings() {
  EXISTING=1
  DOMAIN=$(env_get "$TARGET_DIR/.env" SWOOPD_DOMAIN)
  PUBLIC_URL=$(env_get "$TARGET_DIR/.env" PUBLIC_URL)
  if [ -z "$DOMAIN" ]; then
    die "Found $TARGET_DIR/.env but no SWOOPD_DOMAIN in it. Fix the file or choose another folder with --dir."
  fi
  if [ -z "$PUBLIC_URL" ]; then
    PUBLIC_URL="https://$DOMAIN"
  fi
  say "Found an existing Swoopd install in $TARGET_DIR (https://$DOMAIN)."
  if ! ask_yes_no "Keep its settings and data, copy the latest files, and restart Swoopd?" y; then
    say "Nothing was changed."
    exit 0
  fi
}

# ------------------------------------------------------------ preflight --

detect_source_dir() {
  local script_dir parent
  if [ -n "$SOURCE_DIR" ]; then
    if [ -f "$SOURCE_DIR/docker-compose.yml" ] && [ -f "$SOURCE_DIR/Dockerfile" ] && [ -f "$SOURCE_DIR/.env.production.example" ] && [ -f "$SOURCE_DIR/caddy/Caddyfile" ]; then
      SRC_DIR=$SOURCE_DIR
      return 0
    fi
    die "SWOOPD_SOURCE_DIR does not look like a Swoopd folder: $SOURCE_DIR"
  fi
  if [ -n "${BASH_SOURCE[0]:-}" ] && [ -f "${BASH_SOURCE[0]}" ]; then
    script_dir=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)
    parent=$(cd -- "$script_dir/.." && pwd)
    if [ -f "$parent/docker-compose.yml" ] && [ -f "$parent/Dockerfile" ] && [ -f "$parent/.env.production.example" ] && [ -f "$parent/caddy/Caddyfile" ]; then
      SRC_DIR=$parent
    fi
  fi
}

check_basic_environment() {
  if [ "$PROMPT_STDIN" = 0 ]; then
    if ! (exec </dev/tty) 2>/dev/null; then
      die "This installer asks questions, but no terminal is attached. Run it in an interactive SSH session."
    fi
  fi
  if [ "$DRY_RUN" = 1 ]; then
    return 0
  fi
  [ "$(id -u)" = "0" ] || die "Run this installer as root (use sudo)."
  [ "$(uname -s)" = "Linux" ] || die "This installer runs on Linux servers only."
  command -v apt-get >/dev/null 2>&1 || die "This installer supports Ubuntu and Debian servers (it needs apt-get)."
}

check_ports() {
  command -v ss >/dev/null 2>&1 || return 0
  local busy
  busy=$(ss -ltnH 2>/dev/null | awk '{ print $4 }' | grep -E '[:.](80|443)$' || true)
  if [ -n "$busy" ]; then
    die "Ports 80 or 443 are already in use ($(printf '%s' "$busy" | tr '\n' ' ')). Stop the service that uses them, then run the installer again."
  fi
}

check_disk() {
  local available
  available=$(df -Pk / 2>/dev/null | awk 'NR == 2 { print $4 }' || true)
  if [ -n "$available" ] && [ "$available" -lt "$MIN_FREE_KB" ] 2>/dev/null; then
    warn "Less than 5 GB of free disk space on /. Docker images and uploads need room."
  fi
}

print_plan() {
  say ""
  say "Swoopd install plan"
  say "  Web address:     https://$DOMAIN"
  say "  Install folder:  $TARGET_DIR"
  if [ "$EXISTING" = 1 ]; then
    say "  Mode:            update the existing install (keep .env and data)"
  else
    say "  Mode:            new install"
    say "  Admin username:  $ADMIN_USER"
    if [ "$REGISTRATION" = "true" ]; then
      say "  Open sign-up:    on"
    else
      say "  Open sign-up:    off"
    fi
    if [ -n "$CONTACT_EMAIL" ]; then
      say "  Contact email:   $CONTACT_EMAIL"
    fi
    if [ "$DO_EMAIL" = 1 ]; then
      say "  Outbound email:  yes (SMTP)"
    else
      say "  Outbound email:  no"
    fi
    if [ "$DO_BACKUPS" = 1 ]; then
      say "  Nightly backups: yes"
    else
      say "  Nightly backups: no"
    fi
  fi
  if [ "$DRY_RUN" = 1 ]; then
    say "  Dry run:         yes (no system changes)"
  fi
}

# -------------------------------------------------------------- install --

prepare_stage_dir() {
  if [ "$DRY_RUN" = 1 ]; then
    STAGE_DIR="${TMPDIR:-/tmp}/swoopd-dry-run"
    rm -rf "$STAGE_DIR"
  else
    STAGE_DIR=$TARGET_DIR
  fi
  if ! mkdir -p "$STAGE_DIR"; then
    die "Could not create $STAGE_DIR. Check the folder and its permissions."
  fi
}

install_base_tools() {
  step "Preparing the system"
  dry_note "apt-get update && apt-get install -y ca-certificates curl tar gzip" && return 0
  export DEBIAN_FRONTEND=noninteractive
  if ! apt-get update -qq; then
    die "apt-get update failed. Check the network and package sources."
  fi
  if ! apt-get install -y -qq --no-install-recommends ca-certificates curl tar gzip >/dev/null; then
    die "Could not install the base tools (ca-certificates, curl, tar, gzip)."
  fi
}

check_dns() {
  step "Checking DNS for $DOMAIN"
  local addresses public
  addresses=$(getent ahostsv4 "$DOMAIN" 2>/dev/null | awk '{ print $1 }' | sort -u || true)
  if [ -z "$addresses" ]; then
    warn "$DOMAIN does not resolve to an IPv4 address yet."
    warn "Caddy needs DNS to point to this server before it can get an HTTPS certificate."
    if ! ask_yes_no "Continue anyway? Caddy will keep trying in the background" y; then
      say "Install cancelled. Point the DNS record at this server and run the installer again."
      exit 0
    fi
    return 0
  fi
  public=$(curl -fsS --max-time 6 https://api.ipify.org 2>/dev/null || true)
  if [ -n "$public" ] && printf '%s\n' "$addresses" | grep -xF "$public" >/dev/null; then
    say "DNS: $DOMAIN points to this server ($public)."
  elif [ -n "$public" ]; then
    warn "$DOMAIN resolves to $(printf '%s' "$addresses" | tr '\n' ' '), but this server's public address looks like $public."
    warn "If the DNS record is wrong, Caddy cannot get a certificate until you fix it."
    if ! ask_yes_no "Continue anyway?" y; then
      say "Install cancelled. Fix the DNS record and run the installer again."
      exit 0
    fi
  else
    say "DNS: $DOMAIN resolves."
  fi
}

ensure_docker() {
  step "Checking Docker"
  dry_note \
    "Install Docker from https://get.docker.com when it is missing" \
    "Check: docker compose version" && return 0
  if command -v docker >/dev/null 2>&1 && docker compose version >/dev/null 2>&1; then
    say "Docker and Docker Compose are already installed."
  else
    if ! command -v docker >/dev/null 2>&1; then
      say "Installing Docker (this takes a minute)..."
      if ! curl -fsSL https://get.docker.com -o "$TMP_DIR/get-docker.sh"; then
        die "Could not download the Docker install script. See https://docs.docker.com/engine/install/."
      fi
      if ! sh "$TMP_DIR/get-docker.sh" >/dev/null; then
        die "Docker install failed. See https://docs.docker.com/engine/install/."
      fi
    fi
    if ! docker compose version >/dev/null 2>&1; then
      say "Installing the Docker Compose plugin..."
      apt-get install -y -qq docker-compose-plugin >/dev/null 2>&1 || apt-get install -y -qq docker-compose-v2 >/dev/null 2>&1 || true
    fi
    if ! docker compose version >/dev/null 2>&1; then
      die "Docker Compose v2 is not available. Install Docker from https://docs.docker.com/engine/install/ and run this installer again."
    fi
  fi
  if ! docker info >/dev/null 2>&1; then
    systemctl enable --now docker >/dev/null 2>&1 || systemctl start docker >/dev/null 2>&1 || true
  fi
  if ! docker info >/dev/null 2>&1; then
    die "Docker is installed but the daemon is not running. Start it (systemctl start docker) and run the installer again."
  fi
}

fetch_source() {
  if [ -n "$SRC_DIR" ]; then
    step "Using local Swoopd files"
    say "$SRC_DIR"
    return 0
  fi
  step "Downloading Swoopd files"
  local url archive_dir compose dir
  if [ -n "$ARCHIVE_URL" ]; then
    url=$ARCHIVE_URL
  else
    url="https://github.com/${REPO}/archive/${REF}.tar.gz"
  fi
  say "Source: $url"
  archive_dir="$TMP_DIR/src"
  mkdir -p "$archive_dir"
  if ! curl -fsSL --retry 3 --connect-timeout 20 "$url" -o "$TMP_DIR/swoopd.tar.gz"; then
    die "Could not download $url. Check that the repository is public and that SWOOPD_REPO and SWOOPD_REF are correct."
  fi
  if ! tar -xzf "$TMP_DIR/swoopd.tar.gz" -C "$archive_dir"; then
    die "The downloaded file is not a valid .tar.gz archive."
  fi
  while IFS= read -r compose; do
    dir=$(dirname -- "$compose")
    if [ -f "$dir/Dockerfile" ] && [ -f "$dir/.env.production.example" ] && [ -f "$dir/caddy/Caddyfile" ]; then
      SRC_DIR=$dir
      break
    fi
  done < <(find "$archive_dir" -maxdepth 5 -type f -name docker-compose.yml | sort)
  [ -n "$SRC_DIR" ] || die "The archive from $url does not contain the Swoopd app files (docker-compose.yml, Dockerfile, caddy/Caddyfile)."
  say "Downloaded Swoopd files."
}

copy_files() {
  step "Copying Swoopd files to $STAGE_DIR"
  local src_real stage_real required
  src_real=$(cd -- "$SRC_DIR" && pwd -P)
  stage_real=$(cd -- "$STAGE_DIR" && pwd -P)
  if [ "$src_real" != "$stage_real" ]; then
    if ! tar -C "$SRC_DIR" \
        --exclude='./.env' --exclude='./.git' --exclude='./target' \
        --exclude='./web/node_modules' --exclude='./web/dist' \
        -cf - . | tar -C "$STAGE_DIR" -xf -; then
      die "Could not copy the Swoopd files to $STAGE_DIR."
    fi
  fi
  for required in docker-compose.yml Dockerfile .env.production.example caddy/Caddyfile scripts/backup.sh; do
    [ -f "$STAGE_DIR/$required" ] || die "The Swoopd files are missing $required."
  done
  chmod +x "$STAGE_DIR/scripts/backup.sh" 2>/dev/null || true
  say "Files are in place."
}

write_env() {
  if [ "$EXISTING" = 1 ]; then
    step "Keeping the existing configuration"
    say "$TARGET_DIR/.env stays as it is."
    return 0
  fi
  step "Writing configuration"
  local env_file="$STAGE_DIR/.env"
  cp "$STAGE_DIR/.env.production.example" "$env_file"
  set_env "$env_file" SWOOPD_DOMAIN "'$DOMAIN'"
  set_env "$env_file" PUBLIC_URL "'$PUBLIC_URL'"
  if [ "$DO_BACKUPS" = 1 ]; then
    set_env "$env_file" RESTIC_REPOSITORY "'$BACKUP_REPO'"
    set_env "$env_file" RESTIC_PASSWORD "'$BACKUP_PASS'"
    set_env "$env_file" AWS_ACCESS_KEY_ID "'$AWS_KEY_ID'"
    set_env "$env_file" AWS_SECRET_ACCESS_KEY "'$AWS_SECRET'"
    set_env "$env_file" AWS_DEFAULT_REGION "'$AWS_REGION'"
  fi
  if [ "$DO_EMAIL" = 1 ]; then
    set_env "$env_file" SMTP_URL "'$SMTP_URL'"
    set_env "$env_file" SMTP_USERNAME "'$SMTP_USERNAME'"
    set_env "$env_file" SMTP_PASSWORD "'$SMTP_PASSWORD'"
    set_env "$env_file" MAIL_FROM "'$MAIL_FROM'"
  fi
  chmod 600 "$env_file"
  dry_note "Wrote preview $env_file" && return 0
  say "Wrote $env_file. Only the owner can read it."
}

start_stack() {
  dry_step "Starting Swoopd and Caddy" \
    "cd $TARGET_DIR && docker compose --profile https up -d --build" && return 0
  step "Building and starting Swoopd"
  say "The first build takes several minutes."
  cd "$STAGE_DIR"
  if ! docker compose --profile https up -d --build >"$TMP_DIR/compose.log" 2>&1; then
    warn "Docker Compose failed. Last lines of the log:"
    tail -n 40 "$TMP_DIR/compose.log" >&2 || true
    die "Could not start Swoopd. Fix the error above and run the installer again."
  fi
  say "Containers are up."
}

wait_for_health() {
  dry_note "Wait for http://127.0.0.1:$SERVICE_PORT/api/healthcheck" && return 0
  step "Waiting for Swoopd"
  local attempt
  for ((attempt = 1; attempt <= 90; attempt++)); do
    if curl -fsS --max-time 3 "http://127.0.0.1:$SERVICE_PORT/api/healthcheck" >/dev/null 2>&1; then
      say "Swoopd answers on 127.0.0.1:$SERVICE_PORT."
      return 0
    fi
    sleep 1
  done
  docker compose --profile https logs --tail=40 swoopd caddy >&2 || true
  die "Swoopd did not answer after 90 seconds. See the logs above."
}

check_caddy_running() {
  if [ "$DRY_RUN" = 1 ]; then
    return 0
  fi
  local services
  services=$(docker compose --profile https ps --status running --services 2>/dev/null || true)
  case $'\n'"$services"$'\n' in
    *$'\ncaddy\n'*) return 0 ;;
    *)
      warn "Caddy is not running. Recent logs:"
      docker compose --profile https logs --tail=40 caddy >&2 || true
      die "Caddy did not stay running. Check SWOOPD_DOMAIN in $TARGET_DIR/.env and the DNS record for $DOMAIN."
      ;;
  esac
}

create_admin_account() {
  local attempt=1 code message contact_json="" payload="$TMP_DIR/setup.json" out="$TMP_DIR/setup.out"
  while true; do
    contact_json=""
    if [ -n "$CONTACT_EMAIL" ]; then
      contact_json=",\"contact_email\":\"$(json_escape "$CONTACT_EMAIL")\""
    fi
    (
      umask 077
      printf '{"username":"%s","password":"%s","instance_name":"%s","registration_enabled":%s%s}\n' \
        "$(json_escape "$ADMIN_USER")" "$(json_escape "$ADMIN_PASS")" \
        "$(json_escape "$INSTANCE_NAME")" "$REGISTRATION" "$contact_json" > "$payload"
    )
    code=$(curl -sS --max-time 60 -o "$out" -w '%{http_code}' \
      -X POST "http://127.0.0.1:$SERVICE_PORT/api/setup" \
      -H 'Content-Type: application/json' --data-binary "@$payload" || true)
    rm -f "$payload"
    case "$code" in
      200)
        rm -f "$out"
        ADMIN_CREATED=1
        say "Admin account '$ADMIN_USER' created."
        return 0
        ;;
      400)
        message=$(sed -n 's/.*"error":"\([^"]*\)".*/\1/p' "$out" | sed 's/^E[0-9][0-9]*: //' || true)
        rm -f "$out"
        say "The server did not accept these details: ${message:-unknown error}"
        if [ "$attempt" -ge 3 ]; then
          die "Could not create the admin account. Open https://$DOMAIN/setup in a browser to finish it."
        fi
        attempt=$((attempt + 1))
        ask_admin_password
        ;;
      409)
        rm -f "$out"
        say "This instance already has an admin account. Keeping it."
        return 0
        ;;
      *)
        rm -f "$out"
        die "The admin setup request failed (HTTP ${code:-none}). Open https://$DOMAIN/setup in a browser to create the admin account."
        ;;
    esac
  done
}

setup_admin_if_needed() {
  local plan status
  if [ "$EXISTING" = 0 ]; then
    plan="POST http://127.0.0.1:$SERVICE_PORT/api/setup (admin '$ADMIN_USER', open sign-up: $REGISTRATION)"
  else
    plan="Keep the existing admin account"
  fi
  dry_step "Admin account" "$plan" && return 0
  step "Creating the admin account"
  status=$(curl -fsS --max-time 10 "http://127.0.0.1:$SERVICE_PORT/api/setup" 2>/dev/null || true)
  case "$status" in
    *'"initialized":true'*)
      say "This instance already has an admin account. Keeping it."
      return 0
      ;;
  esac
  if [ -z "$ADMIN_PASS" ]; then
    # An existing .env with no admin yet (for example after a failed first run).
    ask_admin_details
  fi
  create_admin_account
}

check_https() {
  step "Checking HTTPS"
  dry_note "curl https://$DOMAIN/api/healthcheck" && return 0
  local attempt ok=0
  for ((attempt = 1; attempt <= 30; attempt++)); do
    if curl -fsS --max-time 5 "https://$DOMAIN/api/healthcheck" >/dev/null 2>&1; then
      ok=1
      break
    fi
    sleep 2
  done
  if [ "$ok" = 1 ]; then
    say "HTTPS is ready at https://$DOMAIN."
  else
    warn "https://$DOMAIN did not answer yet. Caddy may still be getting the certificate."
    warn "Check again in a minute, or run: docker compose --profile https logs caddy"
  fi
}

backup_configured() { # env file
  local env_file=$1 repo pass
  [ -f "$env_file" ] || return 1
  repo=$(env_get "$env_file" RESTIC_REPOSITORY)
  pass=$(env_get "$env_file" RESTIC_PASSWORD)
  [ -n "$repo" ] && [ -n "$pass" ] || return 1
  case "$repo$pass" in
    *replace-with*) return 1 ;;
  esac
  return 0
}

backup_before_update() {
  # Save a fresh off-site snapshot before an existing install is changed.
  if [ "$EXISTING" = 0 ] || ! backup_configured "$TARGET_DIR/.env"; then
    return 0
  fi
  step "Backing up data before the update"
  if [ "$DRY_RUN" = 1 ]; then
    dry_note "cd $TARGET_DIR && ./scripts/backup.sh" && return 0
  fi
  if ( cd "$TARGET_DIR" && ./scripts/backup.sh ) >"$TMP_DIR/pre-update-backup.log" 2>&1; then
    say "Pre-update backup saved."
  else
    tail -n 20 "$TMP_DIR/pre-update-backup.log" >&2 || true
    die "The pre-update backup failed. Nothing was changed. Fix backups, then run the installer again."
  fi
}

rebuild_backup_helper() {
  # On updates, rebuild the helper image so it matches backup/backup.sh.
  if ! backup_configured "$TARGET_DIR/.env"; then
    return 0
  fi
  step "Updating the backup helper"
  dry_note "cd $TARGET_DIR && docker compose --profile backup build backup" && return 0
  if ( cd "$STAGE_DIR" && docker compose --profile backup build backup ) >"$TMP_DIR/backup-build.log" 2>&1; then
    say "Backup helper image rebuilt."
  else
    warn "Could not rebuild the backup helper image. Run: cd $TARGET_DIR && docker compose --profile backup build backup"
  fi
}

schedule_backup_cron() {
  if ! command -v cron >/dev/null 2>&1 && ! command -v crond >/dev/null 2>&1; then
    apt-get install -y -qq cron >/dev/null 2>&1 || true
  fi
  if ! command -v cron >/dev/null 2>&1 && ! command -v crond >/dev/null 2>&1; then
    warn "Cron is not installed. Install it, then add the nightly job from README.md (Production hosting)."
    return 1
  fi
  if command -v systemctl >/dev/null 2>&1; then
    systemctl enable --now cron >/dev/null 2>&1 || systemctl enable --now crond >/dev/null 2>&1 || true
    if ! systemctl is-active --quiet cron && ! systemctl is-active --quiet crond; then
      warn "The cron service is not running. Start it, then add the nightly job from README.md (Production hosting)."
      return 1
    fi
  fi
  if [ ! -d /etc/cron.d ]; then
    warn "/etc/cron.d is missing. Add the nightly job with crontab -e (see README.md, Production hosting)."
    return 1
  fi
  if ! cat > /etc/cron.d/swoopd-backup <<EOF
# Nightly Swoopd off-site backup, installed by vps-install.sh.
SHELL=/bin/sh
PATH=/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin
15 3 * * * root cd $TARGET_DIR && ./scripts/backup.sh >> /var/log/swoopd-backup.log 2>&1
EOF
  then
    warn "Could not write /etc/cron.d/swoopd-backup. Add the nightly job from README.md (Production hosting)."
    return 1
  fi
  chmod 644 /etc/cron.d/swoopd-backup 2>/dev/null || true
  return 0
}

setup_backups() {
  if [ "$DO_BACKUPS" = 0 ]; then
    return 0
  fi
  step "Setting up off-site backups"
  dry_note \
    "cd $TARGET_DIR && ./scripts/backup.sh init" \
    "cd $TARGET_DIR && ./scripts/backup.sh" \
    "Write /etc/cron.d/swoopd-backup (daily at 03:15 server time)" && return 0
  cd "$STAGE_DIR"
  if ! ./scripts/backup.sh init; then
    warn "Could not create the backup repository. The web server is still running."
    warn "Check the bucket address, keys, and region in $TARGET_DIR/.env, then run:"
    warn "  cd $TARGET_DIR && ./scripts/backup.sh init && ./scripts/backup.sh"
    warn "After that, add the nightly job from README.md (Production hosting)."
    return 0
  fi
  if schedule_backup_cron; then
    BACKUPS_SCHEDULED=1
  else
    warn "Nightly backups are not scheduled yet. Add this line to crontab -e:"
    warn "  15 3 * * * cd $TARGET_DIR && ./scripts/backup.sh >> /var/log/swoopd-backup.log 2>&1"
  fi
  if ./scripts/backup.sh; then
    say "First backup saved."
  else
    warn "The first backup failed. Check the bucket, keys, and region in $TARGET_DIR/.env, then run ./scripts/backup.sh by hand."
  fi
  if [ "$BACKUPS_SCHEDULED" = 1 ]; then
    say "Nightly backups are scheduled for 03:15 server time."
  fi
}

finish() {
  local smtp_enabled=0 smtp_value=""
  if [ "$DRY_RUN" = 1 ]; then
    say ""
    say "Dry run complete. Nothing on this server was changed."
    say "Preview files (including .env when the install is new): $STAGE_DIR"
    say "Delete the preview folder when you are done."
    return 0
  fi
  step "Done"
  say "  Web address:     https://$DOMAIN"
  say "  Install folder:  $TARGET_DIR"
  if [ "$ADMIN_CREATED" = 1 ]; then
    say "  Admin username:  $ADMIN_USER"
  fi
  if [ "$EXISTING" = 0 ]; then
    if [ "$REGISTRATION" = "true" ]; then
      say "  Open sign-up:    on"
    else
      say "  Open sign-up:    off"
    fi
    if [ "$DO_BACKUPS" = 0 ]; then
      say "  Nightly backups: not set up"
    elif [ "$BACKUPS_SCHEDULED" = 1 ]; then
      say "  Nightly backups: scheduled (03:15 server time)"
    else
      say "  Nightly backups: NOT scheduled (see the warning above)"
    fi
    if [ "$DO_BACKUPS" = 1 ] && [ "$BACKUP_PASS_GENERATED" = 1 ]; then
      say "  Backup password: generated above; save it outside the server"
    fi
  fi
  say ""
  say "Next steps:"
  if [ "$EXISTING" = 0 ] && [ "$ADMIN_CREATED" = 1 ]; then
    say "  1. Sign in at https://$DOMAIN/login as '$ADMIN_USER'."
    say "  2. Turn on two-factor authentication in Settings > Two-factor authentication and save the recovery codes."
    say "  3. Review Users (quotas, invite codes) and Settings > Instance (registration, require 2FA for admins)."
  else
    say "  1. Sign in at https://$DOMAIN/login."
    say "  2. Review security settings in Settings."
  fi
  if [ "$EXISTING" = 0 ]; then
    if [ "$DO_EMAIL" = 1 ]; then
      smtp_enabled=1
    fi
  else
    smtp_value=$(env_get "$TARGET_DIR/.env" SMTP_URL)
    if [ -n "$smtp_value" ]; then
      case "$smtp_value" in
        replace-with*) ;;
        *) smtp_enabled=1 ;;
      esac
    fi
  fi
  if [ "$smtp_enabled" = 1 ]; then
    say "Email is on: password reset and verification links are sent by SMTP."
  else
    say "Email is off. Users cannot reset passwords by email; admins reset passwords in Users."
    say "To turn on email, set SMTP_URL, SMTP_USERNAME, SMTP_PASSWORD, and MAIL_FROM in $TARGET_DIR/.env, then restart Swoopd."
  fi
  say ""
  say "Useful commands:"
  say "  cd $TARGET_DIR"
  say "  docker compose --profile https logs -f swoopd"
  say "  docker compose --profile https restart swoopd"
  say "  docker compose --profile https down"
  say "To update later, run this installer again. It keeps .env and the data volume."
}

main() {
  parse_args "$@"
  init_workdir
  check_basic_environment
  detect_source_dir

  if [ -f "$TARGET_DIR/.env" ]; then
    load_existing_settings
  fi

  if [ "$DRY_RUN" = 0 ]; then
    if [ "$EXISTING" = 0 ]; then
      check_ports
    fi
    check_disk
  fi

  if [ "$EXISTING" = 0 ]; then
    ask_fresh_settings
  fi

  print_plan
  if ! ask_yes_no "Start the install?" y; then
    say "Install cancelled. Nothing was changed."
    exit 0
  fi

  backup_before_update
  prepare_stage_dir
  install_base_tools
  if [ "$DRY_RUN" = 0 ] && [ "$EXISTING" = 0 ]; then
    check_dns
  fi
  ensure_docker
  fetch_source
  copy_files
  write_env
  start_stack
  wait_for_health
  check_caddy_running
  if [ "$EXISTING" = 1 ]; then
    rebuild_backup_helper
  fi
  setup_admin_if_needed
  check_https
  setup_backups
  finish
}

main "$@"

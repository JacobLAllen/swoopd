#!/usr/bin/env bash
# Swoopd one-command installer for Linux and macOS.
# Uses Docker when the daemon answers, otherwise builds and runs from source.
set -euo pipefail

MODE="auto"
PORT="${PORT:-3000}"
HOST="${HOST:-0.0.0.0}"
DATA_DIR="${DATA_DIR:-./data}"
PUBLIC_URL="${PUBLIC_URL:-}"

usage() {
  cat <<'EOF'
Swoopd installer

Usage: ./install.sh [options]

Options:
  --docker          Run Swoopd in Docker (Compose when available)
  --native          Build and run the Rust binary on this machine
  --port <port>     Port to listen on (default: 3000)
  --data-dir <dir>  Data folder for native runs (default: ./data)
  --help            Show this help

Without --docker or --native, the installer uses Docker when the daemon
answers and builds from source otherwise. Native mode needs Rust (cargo)
and Node.js 20 or newer (npm).

Environment: HOST, PORT, DATA_DIR, PUBLIC_URL, TRUSTED_PROXIES, MAX_UPLOAD_MB,
FILES_LENGTH, CLEANUP_INTERVAL_SECS.
EOF
}

while [ $# -gt 0 ]; do
  case "$1" in
    --docker) MODE="docker"; shift ;;
    --native) MODE="native"; shift ;;
    --port) PORT="${2:?--port needs a value}"; shift 2 ;;
    --data-dir) DATA_DIR="${2:?--data-dir needs a value}"; shift 2 ;;
    --help|-h) usage; exit 0 ;;
    *) echo "Unknown option: $1" >&2; usage; exit 1 ;;
  esac
done

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
cd "$ROOT"

have() { command -v "$1" >/dev/null 2>&1; }
step() { printf '\n==> %s\n' "$*"; }

fetch() {
  if have curl; then
    curl -fsS --max-time 3 "$1" 2>/dev/null
  elif have wget; then
    wget -qO- --timeout=3 "$1" 2>/dev/null
  else
    return 1
  fi
}

wait_for_health() {
  local tries="${1:-90}" i=0
  local url="http://127.0.0.1:${PORT}/api/healthcheck"
  if ! have curl && ! have wget; then
    sleep 3
    return 0
  fi
  while [ "$i" -lt "$tries" ]; do
    if fetch "$url" >/dev/null 2>&1; then
      return 0
    fi
    i=$((i + 1))
    sleep 1
  done
  return 1
}

install_docker() {
  local use_run=0
  # A container from an earlier Swoop release can still hold the port.
  docker rm -f swoop >/dev/null 2>&1 || true
  if [ "$PORT" != "3000" ]; then
    echo "Note: Docker Compose publishes port 3000, so a plain container is used for port ${PORT}."
    use_run=1
  fi

  if [ "$use_run" = 0 ] && docker compose version >/dev/null 2>&1; then
    step "Starting Swoopd with Docker Compose"
    PUBLIC_URL="$PUBLIC_URL" docker compose up -d --build
  elif [ "$use_run" = 0 ] && have docker-compose; then
    step "Starting Swoopd with docker-compose"
    PUBLIC_URL="$PUBLIC_URL" docker-compose up -d --build
  else
    step "Building the Swoopd image"
    docker build -t swoopd:latest .
    docker rm -f swoopd >/dev/null 2>&1 || true
    step "Starting the Swoopd container"
    local args=(-d --name swoopd --restart unless-stopped -p "${PORT}:3000" -v swoopd-data:/data)
    [ -n "$PUBLIC_URL" ] && args+=(-e "PUBLIC_URL=$PUBLIC_URL")
    [ -n "${TRUSTED_PROXIES:-}" ] && args+=(-e "TRUSTED_PROXIES=$TRUSTED_PROXIES")
    [ -n "${MAX_UPLOAD_MB:-}" ] && args+=(-e "MAX_UPLOAD_MB=$MAX_UPLOAD_MB")
    [ -n "${FILES_LENGTH:-}" ] && args+=(-e "FILES_LENGTH=$FILES_LENGTH")
    [ -n "${CLEANUP_INTERVAL_SECS:-}" ] && args+=(-e "CLEANUP_INTERVAL_SECS=$CLEANUP_INTERVAL_SECS")
    docker run "${args[@]}" swoopd:latest >/dev/null
  fi
}

install_native() {
  if [ ! -f Cargo.toml ] || [ ! -d web ]; then
    echo "error: run install.sh from the Swoopd source folder (Cargo.toml not found)." >&2
    exit 1
  fi
  if ! have cargo; then
    echo "error: native mode needs Rust (cargo). Install it from https://rustup.rs or use --docker." >&2
    exit 1
  fi
  if ! have npm; then
    echo "error: native mode needs Node.js 20 or newer (npm). Install it from https://nodejs.org or use --docker." >&2
    exit 1
  fi

  mkdir -p "$DATA_DIR"
  if [ -f "$DATA_DIR/swoopd.pid" ] && kill -0 "$(cat "$DATA_DIR/swoopd.pid")" 2>/dev/null; then
    echo "Swoopd is already running (PID $(cat "$DATA_DIR/swoopd.pid"))."
    return 0
  fi
  if [ -f "$DATA_DIR/swoop.pid" ] && kill -0 "$(cat "$DATA_DIR/swoop.pid")" 2>/dev/null; then
    echo "error: an old Swoop process is still running (PID $(cat "$DATA_DIR/swoop.pid")). Stop it, then run ./install.sh again." >&2
    exit 1
  fi

  step "Building the dashboard (npm)"
  (
    cd web
    if [ -f package-lock.json ]; then
      npm ci --no-audit --no-fund
    else
      npm install --no-audit --no-fund
    fi
    npm run build
  )

  step "Building the Rust server (cargo)"
  cargo build --release --locked

  step "Starting Swoopd"
  nohup env HOST="$HOST" PORT="$PORT" DATA_DIR="$DATA_DIR" PUBLIC_URL="$PUBLIC_URL" \
    ./target/release/swoopd >"$DATA_DIR/swoopd.log" 2>&1 &
  echo $! >"$DATA_DIR/swoopd.pid"
}

echo "Swoopd installer"

MODE_USED="$MODE"
if [ "$MODE" = "auto" ]; then
  if have docker && docker info >/dev/null 2>&1; then
    MODE_USED="docker"
  else
    MODE_USED="native"
    echo "Docker is not available, so Swoopd is built from source."
  fi
fi

case "$MODE_USED" in
  docker) install_docker ;;
  native) install_native ;;
esac

step "Waiting for the server"
if ! wait_for_health 120; then
  echo "error: Swoopd did not answer on port ${PORT}." >&2
  if [ "$MODE_USED" = "docker" ]; then
    echo "Check the container log: docker logs swoopd" >&2
  else
    echo "Check the log: ${DATA_DIR}/swoopd.log" >&2
  fi
  exit 1
fi

BASE="http://localhost:${PORT}"
INITIALIZED=0
if fetch "http://127.0.0.1:${PORT}/api/setup" 2>/dev/null | grep -q '"initialized":true'; then
  INITIALIZED=1
fi

echo
echo "Swoopd is running at ${BASE}"
if [ "$INITIALIZED" = 1 ]; then
  echo "Sign in at ${BASE}/login"
else
  echo "First run: open ${BASE}/setup to create your admin account."
fi
if [ "$MODE_USED" = "native" ]; then
  echo "Data folder: ${DATA_DIR}"
  echo "Logs: ${DATA_DIR}/swoopd.log"
  echo "Stop: kill \$(cat ${DATA_DIR}/swoopd.pid)"
else
  echo "Stop: docker compose down (or docker stop swoopd)"
fi

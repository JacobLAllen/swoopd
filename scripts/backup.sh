#!/usr/bin/env bash
# Host-side entry point for Swoopd off-site backups.
# Run from cron or by hand:
#   ./scripts/backup.sh          make a snapshot and back it up
#   ./scripts/backup.sh init     create the restic repository (run once)
# Backup settings come from .env in the project folder; see .env.production.example.
set -euo pipefail

if [ "${1:-}" = "-h" ] || [ "${1:-}" = "--help" ]; then
  echo "Usage: scripts/backup.sh [init]"
  exit 0
fi

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

if docker compose version >/dev/null 2>&1; then
  COMPOSE=(docker compose)
elif command -v docker-compose >/dev/null 2>&1; then
  COMPOSE=(docker-compose)
else
  echo "error: Docker Compose is required to run backups." >&2
  exit 1
fi

# Build the helper image on first use. Rebuild it after upgrades with:
#   docker compose --profile backup build backup
if ! docker image inspect swoopd-backup:latest >/dev/null 2>&1; then
  echo "Building the backup helper image..."
  "${COMPOSE[@]}" --profile backup build backup
fi

exec "${COMPOSE[@]}" --profile backup run --rm -T backup "$@"

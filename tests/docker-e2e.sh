#!/usr/bin/env bash
# Production Docker end-to-end test for Swoopd.
#
# Usage:
#   bash tests/docker-e2e.sh
#
# Requirements: Docker Engine with the Compose plugin, curl, tar, and python3
# (or python). Run this on a clean test host. The test uses the production
# container, volume, and network names, starts real containers, and removes
# them when it finishes. It refuses to start if those resources or the test
# ports are already in use.
#
# The test copies swoopd/ into a temp folder and creates a throwaway .env there.
# It never reads or changes your .env or data folder. All credentials in this
# script are fake test values.
#
# Environment:
#   SWOOPD_E2E_KEEP=1   Keep the temp work folder and logs after the run.
set -euo pipefail

SRC="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
PROJECT="swoopd-e2e"
CONTAINER_NAMES=(swoopd swoopd-caddy rest swoopd-restored)
VOLUME_NAMES=(swoopd-data swoopd-restic swoopd-fresh-test "${PROJECT}_caddy-data" "${PROJECT}_caddy-config")
NETWORK_NAMES=("$PROJECT" "${PROJECT}_default")

if [ "${1:-}" = "-h" ] || [ "${1:-}" = "--help" ]; then
  echo "Usage: bash tests/docker-e2e.sh"
  echo
  echo "Builds both images, starts Swoopd behind Caddy, checks rate limits through"
  echo "Caddy, runs backup init and one backup, then restores into a fresh volume."
  echo "Needs a clean Docker test host. Uses fake test credentials only."
  echo "Set SWOOPD_E2E_KEEP=1 to keep the temp work folder for debugging."
  exit 0
fi
[ "$#" -eq 0 ] || { echo "error: unknown argument: $1 (try --help)" >&2; exit 2; }

say() { printf '\n===== %s =====\n' "$*"; }
pass() { printf 'PASS: %s\n' "$*"; }
fail() { printf 'FAIL: %s\n' "$*" >&2; exit 1; }

PYTHON="$(command -v python3 || command -v python || true)"
[ -n "$PYTHON" ] || fail "python3 or python is required"
command -v docker >/dev/null 2>&1 || fail "docker is required"
command -v curl >/dev/null 2>&1 || fail "curl is required"
command -v tar >/dev/null 2>&1 || fail "tar is required"

# Git Bash (MSYS) rewrites arguments that start with / into Windows host paths.
# Container paths such as /data must stay unchanged when Docker runs on Windows.
IS_WINDOWS_SHELL=0
case "$(uname -s 2>/dev/null || true)" in
  MINGW*|MSYS*|CYGWIN*) IS_WINDOWS_SHELL=1 ;;
esac
docker() {
  if [ "$IS_WINDOWS_SHELL" -eq 1 ]; then
    MSYS_NO_PATHCONV=1 MSYS2_ARG_CONV_EXCL='*' command docker "$@"
  else
    command docker "$@"
  fi
}

docker compose version >/dev/null 2>&1 || fail "the Docker Compose plugin is required (docker compose)"
docker info >/dev/null 2>&1 || fail "the Docker daemon is not reachable"

port_open() {
  "$PYTHON" - "$1" <<'PY'
import socket, sys

s = socket.socket()
s.settimeout(0.5)
try:
    s.connect(("127.0.0.1", int(sys.argv[1])))
except OSError:
    sys.exit(1)
finally:
    s.close()
sys.exit(0)
PY
}

say "Preflight: check that the test host is clean"
for name in "${CONTAINER_NAMES[@]}"; do
  if docker container inspect "$name" >/dev/null 2>&1; then
    fail "Docker container '$name' already exists. Stop or remove it, or use a clean test host."
  fi
done
for vol in "${VOLUME_NAMES[@]}"; do
  if docker volume inspect "$vol" >/dev/null 2>&1; then
    fail "Docker volume '$vol' already exists. This test would remove it. Use a clean test host."
  fi
done
for net in "${NETWORK_NAMES[@]}"; do
  if docker network inspect "$net" >/dev/null 2>&1; then
    fail "Docker network '$net' already exists. Remove it, or use a clean test host."
  fi
done
if [ -n "$(docker ps -aq --filter "label=com.docker.compose.project=${PROJECT}")" ]; then
  fail "Docker containers for Compose project '${PROJECT}' already exist. Use a clean test host."
fi
for port in 3000 3101; do
  if port_open "$port"; then
    fail "Host port $port is already in use. Stop that service, or use a clean test host."
  fi
done
pass "clean Docker host for test resources"

WORK="$(mktemp -d "${TMPDIR:-/tmp}/swoopd-e2e.XXXXXX")"
OUT="$WORK/out"
TEST_STARTED=0
COMPOSE_ARGS=(-f docker-compose.yml)
compose() { docker compose "${COMPOSE_ARGS[@]}" "$@"; }

cleanup() {
  rc=$?
  set +e
  if [ "$rc" -ne 0 ] && [ "$TEST_STARTED" -eq 1 ]; then
    printf '\n===== FAILURE DIAGNOSTICS =====\n'
    docker ps -a || true
    for c in "${CONTAINER_NAMES[@]}"; do
      if docker container inspect "$c" >/dev/null 2>&1; then
        echo "--- logs: $c ---"
        docker logs "$c" 2>&1 | tail -120 || true
      fi
    done
    echo "--- compose ps ---"
    (cd "$WORK/swoopd" 2>/dev/null && compose --profile https ps) || true
  fi
  if [ "$TEST_STARTED" -eq 1 ]; then
    for c in "${CONTAINER_NAMES[@]}"; do
      if docker container inspect "$c" >/dev/null 2>&1; then
        docker rm -f "$c" >/dev/null 2>&1
      fi
    done
    if [ -d "$WORK/swoopd" ]; then
      down_out="$(cd "$WORK/swoopd" && compose --profile https --profile backup down -v --remove-orphans 2>&1)"
      down_rc=$?
      if [ "$down_rc" -ne 0 ]; then
        echo "cleanup: docker compose down failed:" >&2
        echo "$down_out" >&2
      fi
    fi
    if docker network inspect "$PROJECT" >/dev/null 2>&1; then
      docker network rm "$PROJECT" >/dev/null 2>&1
    fi
    for vol in "${VOLUME_NAMES[@]}"; do
      if docker volume inspect "$vol" >/dev/null 2>&1; then
        docker volume rm "$vol" >/dev/null 2>&1
      fi
    done
    leftovers=()
    for c in "${CONTAINER_NAMES[@]}"; do
      docker container inspect "$c" >/dev/null 2>&1 && leftovers+=("container:$c")
    done
    for vol in "${VOLUME_NAMES[@]}"; do
      docker volume inspect "$vol" >/dev/null 2>&1 && leftovers+=("volume:$vol")
    done
    for net in "${NETWORK_NAMES[@]}"; do
      docker network inspect "$net" >/dev/null 2>&1 && leftovers+=("network:$net")
    done
    if [ -n "$(docker ps -aq --filter "label=com.docker.compose.project=${PROJECT}")" ]; then
      leftovers+=("compose-project-containers:${PROJECT}")
    fi
    if [ "${#leftovers[@]}" -gt 0 ]; then
      printf 'FAIL: cleanup left Docker resources behind: %s\n' "${leftovers[*]}" >&2
      [ "$rc" -eq 0 ] && rc=1
    fi
  fi
  if [ "${SWOOPD_E2E_KEEP:-0}" = "1" ]; then
    echo "Work folder kept: $WORK"
  else
    [ -n "${WORK:-}" ] && rm -rf "$WORK"
  fi
  exit "$rc"
}
trap cleanup EXIT

say "Copy source to a temporary work folder"
mkdir -p "$WORK/swoopd/tests" "$OUT"
tar -C "$SRC" \
  --exclude='./target' \
  --exclude='./web/node_modules' \
  --exclude='./web/dist' \
  --exclude='./data' \
  --exclude='./.env' \
  --exclude='./.git' \
  --exclude='./.compose-ci.yml' \
  --exclude='./tests' \
  -cf - . | tar -C "$WORK/swoopd" -xf -
cp "$SRC/tests/compose.restore-test.yml" "$WORK/swoopd/tests/compose.restore-test.yml"
[ -f "$WORK/swoopd/docker-compose.yml" ] && [ -f "$WORK/swoopd/.env.production.example" ] || fail "source copy failed"
cd "$WORK/swoopd"

export COMPOSE_PROJECT_NAME="$PROJECT"
BASE="https://localhost"
HTTPS_PORT=443
CADDY_PORT_OVERRIDE=0

caddy_curl() {
  curl --cacert "$OUT/caddy-root.crt" --resolve "localhost:${HTTPS_PORT}:127.0.0.1" "$@"
}

say "Docker versions"
docker version
docker compose version

say "Configure throwaway .env with fake test values"
sed \
  -e 's/^SWOOPD_DOMAIN=.*/SWOOPD_DOMAIN=localhost/' \
  -e 's#^PUBLIC_URL=.*#PUBLIC_URL=https://localhost#' \
  -e 's#^RESTIC_REPOSITORY=.*#RESTIC_REPOSITORY=rest:http://rest:8000/#' \
  -e "s#^RESTIC_PASSWORD=.*#RESTIC_PASSWORD='test-backup-password'#" \
  -e 's/^AWS_ACCESS_KEY_ID=.*/AWS_ACCESS_KEY_ID=/' \
  -e 's/^AWS_SECRET_ACCESS_KEY=.*/AWS_SECRET_ACCESS_KEY=/' \
  -e 's/^AWS_DEFAULT_REGION=.*/AWS_DEFAULT_REGION=/' \
  .env.production.example > .env
chmod 600 .env
grep -E '^(SWOOPD_DOMAIN|PUBLIC_URL|TRUSTED_PROXIES|RESTIC_REPOSITORY|BACKUP_KEEP_)' .env

say "Build both images (swoopd and swoopd-backup)"
BUILDKIT_PROGRESS=plain compose --profile https --profile backup build 2>&1 | tee "$OUT/build.log"
docker image inspect swoopd:latest swoopd-backup:latest >/dev/null
docker image ls --format '{{.Repository}}:{{.Tag}} {{.Size}}' | grep -E '^swoopd(-backup)?:latest '
pass "both images built"

say "Check container users and helper /data ownership"
docker run --rm --entrypoint id swoopd:latest | tee "$OUT/swoopd-id.txt"
grep -q 'uid=10001' "$OUT/swoopd-id.txt" || fail "swoopd does not run as uid 10001"
docker run --rm --entrypoint id swoopd-backup:latest | tee "$OUT/backup-id.txt"
grep -q 'uid=10001' "$OUT/backup-id.txt" || fail "backup helper does not run as uid 10001"
docker run --rm --entrypoint stat swoopd-backup:latest -c '%u:%g %a' /data | tee "$OUT/backup-data-stat.txt"
grep -qx '10001:10001 755' "$OUT/backup-data-stat.txt" || fail "backup helper /data is not owned by 10001"
pass "image users and /data ownership"

say "Start Swoopd and Caddy with the production Compose file"
TEST_STARTED=1
set +e
compose --profile https up -d 2>&1 | tee "$OUT/compose-up-default.log"
up_rc=${PIPESTATUS[0]}
set -e
if [ "$up_rc" -ne 0 ]; then
  if grep -Eqi 'address already in use|port is already allocated|ports are not available|failed to bind host port' "$OUT/compose-up-default.log"; then
    say "Host ports 80/443 are busy; retry on loopback high ports with a test-only Compose copy"
    sed \
      -e 's/"80:80"/"127.0.0.1:18080:80"/' \
      -e 's/"443:443"/"127.0.0.1:18443:443"/' \
      -e 's#"443:443/udp"#"127.0.0.1:18443:443/udp"#' \
      docker-compose.yml > .compose-ci.yml
    grep -q '"127.0.0.1:18080:80"' .compose-ci.yml || fail "failed to set the test-only Caddy HTTP port"
    grep -q '"127.0.0.1:18443:443"' .compose-ci.yml || fail "failed to set the test-only Caddy HTTPS port"
    grep -q '"127.0.0.1:18443:443/udp"' .compose-ci.yml || fail "failed to set the test-only Caddy HTTP/3 port"
    if grep -Eq '"80:80"|"443:443"' .compose-ci.yml; then
      fail "failed to replace the public Caddy ports in the test-only Compose copy"
    fi
    COMPOSE_ARGS=(-f .compose-ci.yml)
    HTTPS_PORT=18443
    BASE="https://localhost:${HTTPS_PORT}"
    sed "s#^PUBLIC_URL=.*#PUBLIC_URL=${BASE}#" .env > .env.tmp
    mv .env.tmp .env
    CADDY_PORT_OVERRIDE=1
    compose --profile https up -d --force-recreate
  else
    cat "$OUT/compose-up-default.log"
    fail "docker compose up failed"
  fi
fi

compose --profile https ps
docker port swoopd 3000/tcp | tee "$OUT/port3000.txt"
grep -qx '127.0.0.1:3000' "$OUT/port3000.txt" || fail "Swoopd port 3000 is not bound to 127.0.0.1 only"
pass "Swoopd port 3000 is bound to localhost only"

say "Wait for Caddy automatic HTTPS with its local CA for localhost"
for _ in $(seq 1 60); do
  ROOT_CERT="$(docker exec swoopd-caddy sh -c 'find /data -name root.crt -print -quit' 2>/dev/null | tr -d '\r' || true)"
  if [ -n "$ROOT_CERT" ]; then
    docker exec swoopd-caddy cat "$ROOT_CERT" > "$OUT/caddy-root.crt"
    if caddy_curl -fsS "$BASE/api/healthcheck" > "$OUT/health.json" 2> "$OUT/health.err"; then
      break
    fi
  fi
  sleep 2
done
if [ ! -s "$OUT/health.json" ]; then
  cat "$OUT/health.err" || true
  docker logs swoopd-caddy 2>&1 | tail -80 || true
  fail "Caddy did not serve HTTPS for localhost"
fi
cat "$OUT/health.json"
echo
docker logs swoopd-caddy 2>&1 | tail -40
pass "Caddy served HTTPS through the proxy with a certificate for localhost"

say "Check security headers through Caddy"
caddy_curl -sS -D "$OUT/headers.txt" -o /dev/null "$BASE/api/healthcheck"
tr -d '\r' < "$OUT/headers.txt" > "$OUT/headers.clean"
cat "$OUT/headers.clean"
grep -qi '^strict-transport-security: max-age=63072000' "$OUT/headers.clean" || fail "HSTS header is missing or too short"
grep -qi '^x-content-type-options: nosniff' "$OUT/headers.clean" || fail "X-Content-Type-Options header is missing"
grep -qi '^x-frame-options: DENY' "$OUT/headers.clean" || fail "X-Frame-Options header is missing"
grep -qi '^referrer-policy: strict-origin-when-cross-origin' "$OUT/headers.clean" || fail "Referrer-Policy header is missing"
grep -qi '^permissions-policy: ' "$OUT/headers.clean" || fail "Permissions-Policy header is missing"
grep -qi '^cache-control: no-store' "$OUT/headers.clean" || fail "API responses must send Cache-Control: no-store"
if grep -qiE '^(server|x-powered-by):' "$OUT/headers.clean"; then
  fail "a Server banner header was sent"
fi
caddy_curl -sS -D "$OUT/headers-page.txt" -o /dev/null "$BASE/"
tr -d '\r' < "$OUT/headers-page.txt" > "$OUT/headers-page.clean"
grep -qi '^content-security-policy: .*frame-ancestors' "$OUT/headers-page.clean" || fail "Content-Security-Policy header is missing on HTML pages"
pass "HTTPS responses carry HSTS, CSP, and anti-framing headers without server banners"

say "Check container hardening"
docker inspect -f '{{.Name}} readonly={{.HostConfig.ReadonlyRootfs}} capdrop={{.HostConfig.CapDrop}} security={{.HostConfig.SecurityOpt}} pids={{.HostConfig.PidsLimit}}' swoopd swoopd-caddy | tee "$OUT/hardening.txt"
grep -q '^/swoopd readonly=true capdrop=\[ALL\] security=\[no-new-privileges:true\]' "$OUT/hardening.txt" || fail "swoopd container is not hardened"
grep -q '^/swoopd-caddy readonly=true capdrop=\[ALL\] security=\[no-new-privileges:true\]' "$OUT/hardening.txt" || fail "caddy container is not hardened"
pass "containers run with a read-only root, dropped capabilities, and no-new-privileges"

if [ "$CADDY_PORT_OVERRIDE" -eq 0 ]; then
  HTTP_CODE="$(curl -sS --resolve localhost:80:127.0.0.1 -o /dev/null -w '%{http_code}' http://localhost/)"
  LOCATION="$(curl -sS --resolve localhost:80:127.0.0.1 -D - -o /dev/null http://localhost/ | tr -d '\r' | grep -i '^location:' || true)"
  echo "HTTP redirect: $HTTP_CODE $LOCATION"
  case "$HTTP_CODE" in 301|308) ;; *) fail "Caddy did not redirect HTTP to HTTPS" ;; esac
  echo "$LOCATION" | grep -qi '^location: https://localhost/' || fail "HTTP redirect target is wrong"
  pass "Caddy redirects HTTP to HTTPS"
fi

say "Create admin account through Caddy (fake test credentials)"
caddy_curl -fsS "$BASE/api/setup" | tee "$OUT/setup-status.json"
echo
grep -q '"initialized":false' "$OUT/setup-status.json" || fail "instance already initialized"
SETUP_BODY='{"username":"admin","password":"test-password-123","instance_name":"Swoopd E2E","registration_enabled":true}'
caddy_curl -fsS -D "$OUT/setup.headers" -o "$OUT/setup.json" \
  -H 'Content-Type: application/json' -d "$SETUP_BODY" "$BASE/api/setup"
tr -d '\r' < "$OUT/setup.headers" > "$OUT/setup.headers.clean"
COOKIE_LINE="$(grep -i '^set-cookie: swoopd_session=' "$OUT/setup.headers.clean" | head -1 || true)"
[ -n "$COOKIE_LINE" ] || fail "setup did not set the session cookie"
echo "$COOKIE_LINE" | grep -q 'HttpOnly' || fail "session cookie is not HttpOnly"
echo "$COOKIE_LINE" | grep -q 'Secure' || fail "session cookie is not Secure"
echo "$COOKIE_LINE" | grep -q 'SameSite=Lax' || fail "session cookie is not SameSite=Lax"
COOKIE="${COOKIE_LINE#*: }"
COOKIE="${COOKIE%%;*}"
TOKEN="$("$PYTHON" -c 'import json,sys; print(json.load(open(sys.argv[1]))["token"])' "$OUT/setup.json")"
[ -n "$TOKEN" ] || fail "setup did not return an API token"
pass "admin setup through Caddy; session cookie is Secure and HttpOnly"

say "Upload and download a file through Caddy"
printf 'swoopd production e2e upload\n' > "$OUT/upload.txt"
caddy_curl -fsS -H "Authorization: Bearer $TOKEN" -F "file=@$OUT/upload.txt" \
  "$BASE/api/upload" -o "$OUT/upload.json"
cat "$OUT/upload.json"
echo
FILE_NAME="$("$PYTHON" -c 'import json,sys; print(json.load(open(sys.argv[1]))["files"][0]["name"])' "$OUT/upload.json")"
FILE_URL="$("$PYTHON" -c 'import json,sys; print(json.load(open(sys.argv[1]))["files"][0]["url"])' "$OUT/upload.json")"
echo "uploaded: $FILE_NAME -> $FILE_URL"
case "$FILE_URL" in "${BASE}/u/"*) ;; *) fail "upload URL does not use PUBLIC_URL: $FILE_URL" ;; esac
caddy_curl -fsS "$FILE_URL" -o "$OUT/downloaded.txt"
cmp "$OUT/upload.txt" "$OUT/downloaded.txt" || fail "downloaded file differs from upload"
SECRET_BEFORE="$(docker exec swoopd sha256sum /data/secret.key | awk '{print $1}')"
pass "upload, public link, and download through Caddy"

say "Rate limit test through Caddy from two separate client addresses"
docker network create --subnet 10.77.0.0/24 swoopd-e2e
docker network connect --ip 10.77.0.10 swoopd-e2e swoopd-caddy
docker inspect -f '{{range $k, $v := .NetworkSettings.Networks}}{{$k}}={{$v.IPAddress}} {{end}}' swoopd swoopd-caddy
docker pull curlimages/curl:latest

cat > "$OUT/visitor-a.sh" <<'EOS'
set -eu
i=0
while [ "$i" -lt 5 ]; do
  i=$((i + 1))
  code=$(curl -sk --resolve localhost:443:10.77.0.10 -D /tmp/h -o /tmp/b -w '%{http_code}' \
    -H 'Content-Type: application/json' \
    -d '{"username":"ghost","password":"wrong-password"}' \
    https://localhost/api/auth/login)
  echo "visitor A attempt $i: HTTP $code body=$(cat /tmp/b)"
  [ "$code" = "401" ] || exit 11
done
code=$(curl -sk --resolve localhost:443:10.77.0.10 -D /tmp/h -o /tmp/b -w '%{http_code}' \
  -H 'Content-Type: application/json' \
  -d '{"username":"admin","password":"test-password-123"}' \
  https://localhost/api/auth/login)
retry=$(grep -i '^retry-after:' /tmp/h | tr -d '\r' | awk '{print $2}')
echo "visitor A attempt 6 (correct password): HTTP $code Retry-After=${retry:-missing} body=$(cat /tmp/b)"
[ "$code" = "429" ] || exit 12
case "$retry" in ''|*[!0-9]*) exit 13 ;; esac
[ "$retry" -ge 1 ] && [ "$retry" -le 60 ] || exit 14
grep -q '"code":4290' /tmp/b || exit 15
echo "VISITOR_A_OK"
EOS
docker run --rm -i --network swoopd-e2e --ip 10.77.0.20 --entrypoint sh curlimages/curl:latest -s < "$OUT/visitor-a.sh" | tee "$OUT/visitor-a.log"
grep -q 'VISITOR_A_OK' "$OUT/visitor-a.log" || fail "visitor A was not rate limited correctly"

cat > "$OUT/visitor-b.sh" <<'EOS'
set -eu
code=$(curl -sk --resolve localhost:443:10.77.0.10 -D /tmp/h -o /tmp/b -w '%{http_code}' \
  -H 'Content-Type: application/json' \
  -d '{"username":"admin","password":"test-password-123"}' \
  https://localhost/api/auth/login)
echo "visitor B login: HTTP $code"
if [ "$code" != "200" ]; then
  head -c 200 /tmp/b
  echo
  exit 21
fi
grep -qi '^set-cookie: swoopd_session=' /tmp/h || exit 22
grep -qi 'Secure' /tmp/h || exit 23
echo "VISITOR_B_OK"
EOS
docker run --rm -i --network swoopd-e2e --ip 10.77.0.21 --entrypoint sh curlimages/curl:latest -s < "$OUT/visitor-b.sh" | tee "$OUT/visitor-b.log"
grep -q 'VISITOR_B_OK' "$OUT/visitor-b.log" || fail "visitor B was blocked or login failed"
pass "rate limit applied to visitor A only; visitor B still signed in through Caddy"

say "Start a local restic REST server as the off-site backup target"
NETWORK="$(docker inspect -f '{{range $k, $v := .NetworkSettings.Networks}}{{$k}}{{end}}' swoopd)"
echo "Compose network: $NETWORK"
[ "$NETWORK" = "${PROJECT}_default" ] || fail "unexpected Compose network for swoopd: $NETWORK"
docker run -d --name rest --network "$NETWORK" --network-alias rest \
  -e DISABLE_AUTHENTICATION=1 -v swoopd-restic:/data restic/rest-server:latest
REST_CODE=000
for i in $(seq 1 30); do
  REST_CODE="$(docker run --rm --network "$NETWORK" curlimages/curl:latest -s -o /dev/null -w '%{http_code}' http://rest:8000/ || true)"
  echo "rest-server probe $i: HTTP ${REST_CODE:-none}"
  if [ -n "$REST_CODE" ] && [ "$REST_CODE" != "000" ]; then
    break
  fi
  sleep 1
done
docker logs rest 2>&1 | tail -20
[ -n "$REST_CODE" ] && [ "$REST_CODE" != "000" ] || fail "restic REST server did not start"

say "Run backup init and one backup through scripts/backup.sh"
./scripts/backup.sh init 2>&1 | tee "$OUT/backup-init.log"
grep -q 'created restic repository' "$OUT/backup-init.log" || fail "backup init did not create the repository"
./scripts/backup.sh 2>&1 | tee "$OUT/backup.log"
grep -q 'passed integrity_check' "$OUT/backup.log" || fail "backup did not verify the database snapshot"
grep -q 'Backup finished' "$OUT/backup.log" || fail "backup did not finish"

say "Verify repository contents and staging cleanup"
compose --profile backup run --rm -T --entrypoint sh backup -c 'restic snapshots --json' > "$OUT/snapshots.json"
"$PYTHON" - "$OUT/snapshots.json" <<'PY'
import json, sys

snaps = json.load(open(sys.argv[1]))
print(json.dumps(snaps, indent=2))
assert len(snaps) == 1, snaps
assert snaps[0]["hostname"] == "swoopd", snaps
assert "swoopd" in snaps[0]["tags"], snaps
PY
compose --profile backup run --rm -T --entrypoint sh backup -c 'restic ls latest' > "$OUT/restic-ls.txt"
cat "$OUT/restic-ls.txt"
grep -q 'swoopd-snapshot/swoopd.db' "$OUT/restic-ls.txt" || fail "snapshot database missing from restic"
grep -q "$FILE_NAME" "$OUT/restic-ls.txt" || fail "uploaded file missing from restic snapshot"
docker run --rm --entrypoint ls -v swoopd-restic:/repo swoopd-backup:latest /repo | tee "$OUT/restic-repo.txt"
grep -qx 'config' "$OUT/restic-repo.txt" || fail "restic repository config is not in off-site volume"
grep -qx 'snapshots' "$OUT/restic-repo.txt" || fail "restic snapshots are not in off-site volume"
compose --profile backup run --rm -T --entrypoint sh backup -c 'test ! -e /data/tmp/swoopd-snapshot && echo staging-clean' 2>&1 | tee "$OUT/staging.log"
grep -q 'staging-clean' "$OUT/staging.log" || fail "backup staging folder was not removed"
pass "backup init, snapshot, off-site repository, and cleanup"

say "Restore the newest snapshot into a fresh volume"
env -u COMPOSE_FILE docker compose -f docker-compose.yml -f tests/compose.restore-test.yml --profile backup run --rm -T --entrypoint sh restore-test -c '
  rm -rf /data/restore &&
  restic restore latest --host swoopd --tag swoopd --target /data/restore &&
  rm -f /data/swoopd.db-wal /data/swoopd.db-shm &&
  cp /data/restore/data/tmp/swoopd-snapshot/swoopd.db /data/swoopd.db &&
  rm -rf /data/uploads /data/thumbs &&
  cp -a /data/restore/data/uploads /data/uploads &&
  cp -a /data/restore/data/thumbs /data/thumbs &&
  if [ -f /data/restore/data/secret.key ]; then cp /data/restore/data/secret.key /data/secret.key; fi &&
  rm -rf /data/restore
' 2>&1 | tee "$OUT/restore.log"
docker run --rm --entrypoint stat -v swoopd-fresh-test:/data swoopd-backup:latest -c '%u:%g %n' /data /data/swoopd.db /data/uploads /data/secret.key | tee "$OUT/restore-stat.txt"
grep -q '^10001:10001 /data$' "$OUT/restore-stat.txt" || fail "fresh volume /data has wrong owner"
grep -q '^10001:10001 /data/swoopd.db$' "$OUT/restore-stat.txt" || fail "restored database missing"

say "Start Swoopd on the restored fresh volume and verify the data"
docker run -d --name swoopd-restored -p 127.0.0.1:3101:3000 -v swoopd-fresh-test:/data swoopd:latest
for _ in $(seq 1 40); do
  if curl -fsS http://127.0.0.1:3101/api/healthcheck >/dev/null 2>&1; then
    break
  fi
  sleep 1
done
curl -fsS http://127.0.0.1:3101/api/healthcheck > "$OUT/restored-health.json"
cat "$OUT/restored-health.json"
echo
curl -fsS http://127.0.0.1:3101/api/setup > "$OUT/restored-setup.json"
cat "$OUT/restored-setup.json"
echo
grep -q '"initialized":true' "$OUT/restored-setup.json" || fail "restored instance is not initialized"
curl -fsS -H "Cookie: $COOKIE" http://127.0.0.1:3101/api/user/files -o "$OUT/restored-files.json"
cat "$OUT/restored-files.json"
echo
"$PYTHON" - "$OUT/restored-files.json" "$FILE_NAME" <<'PY'
import json, sys

data = json.load(open(sys.argv[1]))
assert data["total"] == 1, data
assert any(f["name"] == sys.argv[2] for f in data["files"]), data
PY
curl -fsS "http://127.0.0.1:3101/u/$FILE_NAME" -o "$OUT/restored-download.txt"
cmp "$OUT/upload.txt" "$OUT/restored-download.txt" || fail "restored file content differs"
SECRET_AFTER="$(docker exec swoopd-restored sha256sum /data/secret.key | awk '{print $1}')"
echo "secret.key before=$SECRET_BEFORE after=$SECRET_AFTER"
[ "$SECRET_BEFORE" = "$SECRET_AFTER" ] || fail "secret.key was not restored"
LOGIN_CODE="$(curl -sS -o "$OUT/restored-login.json" -w '%{http_code}' -H 'Content-Type: application/json' \
  -d '{"username":"admin","password":"test-password-123"}' http://127.0.0.1:3101/api/auth/login)"
echo "restored login: HTTP $LOGIN_CODE"
[ "$LOGIN_CODE" = "200" ] || fail "login on restored instance failed"
pass "fresh-volume restore verified (database, upload, secret.key, session, login)"

say "ALL PRODUCTION DOCKER TESTS PASSED"
echo "Caddy port override used: $CADDY_PORT_OVERRIDE (0 means default ports 80/443)"

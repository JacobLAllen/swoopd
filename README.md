# Swoopd

Swoopd is the hosted edition of Swoop: one server that many people use, instead of each person running their own. Visitors create an account, upload files, and share links; they never install or manage a server. The landing page, sign-up pages, and dashboard are written for those users.

Swoopd is one Rust binary and one Docker container. It serves the REST API, public file links, short links, and the compiled React dashboard from the same process. SQLite (WAL mode) and your uploads live together in a single `/data` folder.

## Features

- **Uploads**: drag and drop, multi-file uploads (up to 20 at once), streamed to disk, optional image thumbnails (WebP)
- **Sharing**: clean `/u/{name}` links, raw downloads (`?download=1`), expiry dates, view limits, password protection with unlock pages
- **Short links**: `/go/{code}` redirects with custom codes, click counts, click limits, expiry, passwords, and pause/enable
- **Bio pages**: a link-in-bio page at `/bio/{slug}` with avatar, typing line, badges, links, social icons, gradients, background images, colors, fonts, motion effects, view and click counts
- **Custom domains**: connect up to five domains per account; each connected hostname opens that user's bio page at its root
- **Organize**: color-coded folders, tags, search, filters, sorting, grid and list views, and bulk actions (delete, move, tag, untag)
- **Accounts**: three-step first-run setup wizard, Argon2 password hashing, admin and member roles, per-user storage quotas, optional open registration, invite codes, and an optional default quota for new accounts
- **Security**: optional two-factor login (TOTP authenticator apps) with one-time recovery codes, active session list with per-session sign-out, a 10-character password policy that blocks common and username-based passwords, fresh password and 2FA checks before sensitive actions, CSRF origin checks, strict security headers, sandboxed SVG and PDF responses, and security audit events
- **API**: personal bearer tokens, upload headers for passwords, expiry, view limits, folders, and `no-json` output, ready-to-import ShareX `.sxcu` config
- **Dashboard**: overview charts, storage breakdown, light/dark/system themes, responsive layout
- **Backups**: export the whole data folder as one `.tar` archive and restore it from the Settings or System page
- **Operations**: background cleanup of expired files, links, sessions, and invites; a global per-IP request limit of 600 per minute; per-IP and per-account limits on login, identity confirmation, registration, setup, upload, unlock, and password changes; an admin System page with server status and an activity log; zero external services; one volume to back up

## Quick start

### One-command install

From the Swoopd source folder:

```bash
./install.sh
```

On Windows (PowerShell):

```powershell
.\install.ps1
```

The installer uses Docker when the Docker daemon answers and runs `docker compose up -d --build`. Without Docker it builds the dashboard and the Rust binary from source (needs Rust and Node.js 20 or newer), starts Swoopd in the background, waits for the health check, and prints the address of the setup page.

Options: `--docker` or `--native` force a mode, `--port <port>` and `--data-dir <dir>` change the defaults (PowerShell: `-Mode`, `-Port`, `-DataDir`). Environment variables such as `PUBLIC_URL` and `MAX_UPLOAD_MB` are passed through.

Open <http://localhost:3000> on a new install. The first-run setup wizard runs three steps: name the instance, create the admin account with a password strength meter, and choose whether open registration is on. The setup wizard turns open registration on by default for a hosted server, so visitors can create their own accounts from the landing page. The server log also prints the setup address on first start.

### Docker Compose

```bash
docker compose up -d
```

Open <http://localhost:3000> and create the admin account on the setup page. Port 3000 is bound to `127.0.0.1` only, so other machines cannot reach it directly.

`docker-compose.yml` builds the image locally and stores everything in the Docker volume `swoopd-data`. The fixed volume name means the Compose path and the plain `docker run` path (and a custom `--port` with `install.sh`) all keep the same data. For a public server with HTTPS, see [Production hosting](#production-hosting).

Upgrading from an earlier Swoop release: stop the old server first (`docker compose down`, `docker stop swoop`, or stop the native process listed in `swoop.pid`). For Docker, copy the old volume once into `swoopd-data`; native runs keep their data folder:

```bash
# Plain `docker run` volume. For an early Compose volume, use swoop_swoop-data as the source.
docker run --rm -v swoop-data:/from -v swoopd-data:/to alpine sh -c 'cp -a /from/. /to/'
```

Then run the installer again; it removes an old container named `swoop`. On first start the server renames `swoop.db` to `swoopd.db`. Old `.tar` backups and `X-Swoop-*` upload headers still work. Sign-in cookies use the new name, so users sign in once after the upgrade.

### Docker

```bash
docker build -t swoopd:latest .
docker run -d --name swoopd -p 127.0.0.1:3000:3000 -v swoopd-data:/data swoopd:latest
```

### Behind a domain or reverse proxy

Set `PUBLIC_URL` to the public address so every returned link uses it:

```yaml
environment:
  PUBLIC_URL: https://files.example.com
```

A reverse proxy on the same host can reach Swoopd at `http://127.0.0.1:3000`. Forwarded HTTPS headers are honored for secure cookies. If the proxy runs on another host or Docker network, set `TRUSTED_PROXIES` to its address range. For automatic certificates with Caddy, use [Production hosting](#production-hosting).

## Production hosting

Run Swoopd behind Caddy for automatic HTTPS, with nightly off-site backups.

### One-command VPS install

On a fresh Ubuntu or Debian server (logged in as root, ports 80 and 443 free, DNS pointed at the server), save the installer from GitHub and run it:

```bash
curl -fsSL https://raw.githubusercontent.com/JacobLAllen/swoopd/main/scripts/vps-install.sh -o /tmp/swoopd-install.sh
sudo bash /tmp/swoopd-install.sh
```

The installer asks for the domain name, instance name, admin account, open sign-up choice, and optional off-site backup settings. It installs Docker when needed, downloads the Swoopd files, writes `/opt/swoopd/.env`, starts Swoopd and Caddy, waits for the health check, creates the admin account, and sets up the nightly backup job. Run it again to update an existing install: it keeps `.env` and the data volume, and rebuilds the backup helper when backups are set up.

The command above assumes the repository is `JacobLAllen/swoopd`, the branch is `main`, and this script is at `scripts/vps-install.sh`. For another repository, branch, or folder layout, change the raw URL and pass `SWOOPD_REPO=owner/repo` and `SWOOPD_REF=<branch>` (the script finds the app files at the root of the archive or in a `swoopd/` folder). `sudo bash scripts/vps-install.sh` also works from a checkout, and `--dry-run` asks the questions and shows each step (writing a preview under `/tmp/swoopd-dry-run`) without changing the server.

### Server, DNS, and settings

Use a small Linux server (1–2 vCPU, 1–2 GB RAM, 20 GB or more free disk) with Docker and the Compose plugin. No other service should use ports 80 or 443. Point the DNS `A` record (and `AAAA` for IPv6) of your domain at the server. In the firewall, allow ports 22, 80, and 443 (TCP and UDP), and keep port 3000 closed. Copy the `swoopd` folder to the server, for example `/opt/swoopd`.

```bash
cd /opt/swoopd
cp .env.production.example .env
chmod 600 .env
```

Edit `.env`: set `SWOOPD_DOMAIN` (for example `files.example.com`) and `PUBLIC_URL` (for example `https://files.example.com`), and add the backup bucket and keys. Keep `TRUSTED_PROXIES` as given: it trusts Caddy on the Docker network and proxies on this host. Then start the stack:

```bash
docker compose --profile https up -d --build
```

`--profile https` starts Caddy on ports 80 and 443. It redirects HTTP to HTTPS and keeps certificates in the `caddy_data` volume. Swoopd stays on `127.0.0.1:3000` for local checks. Open `https://files.example.com/setup` to create the admin account. After setup, turn on two-factor authentication for the admin account under **Settings → Two-factor authentication**, and decide whether to keep open registration or use invite codes under **Users → Invite codes**.

### Nightly off-site backups

`./scripts/backup.sh` starts a helper container. The helper takes a lock, makes a consistent copy of the live database with SQLite `VACUUM INTO`, checks it with `PRAGMA integrity_check`, and stores that copy plus `uploads/`, `thumbs/`, and `secret.key` in a restic repository (encrypted and deduplicated). It then keeps 7 daily, 4 weekly, and 6 monthly snapshots by default.

Create a private bucket and key in S3-compatible storage the server can reach. `.env.production.example` uses Backblaze B2. For another backend, change `RESTIC_REPOSITORY` and the storage values, and add its variables to the `backup` service in `docker-compose.yml` if needed. Initialize once, run a backup, then add a cron job. The first run builds the helper image.

```bash
./scripts/backup.sh init
./scripts/backup.sh
crontab -e
```

```cron
15 3 * * * cd /opt/swoopd && ./scripts/backup.sh >> /var/log/swoopd-backup.log 2>&1
```

Run cron as root or as a user that owns `.env`, can run Docker, and can write the log. Keep the restic password and keys outside the server; without them, the backup cannot be restored. Keep provider disk snapshots as a second layer and test a restore every month.

To restore the newest snapshot on this server or a new one (with DNS and `.env` ready), run the commands below. On a running server, stop the stack first with `docker compose --profile https stop swoopd caddy`.

```bash
docker compose --profile backup build backup
docker compose --profile backup run --rm -T --entrypoint sh backup -c '
  rm -rf /data/restore &&
  restic restore latest --host swoopd --tag swoopd --target /data/restore &&
  rm -f /data/swoopd.db-wal /data/swoopd.db-shm &&
  cp /data/restore/data/tmp/swoopd-snapshot/swoopd.db /data/swoopd.db &&
  rm -rf /data/uploads /data/thumbs &&
  cp -a /data/restore/data/uploads /data/uploads &&
  cp -a /data/restore/data/thumbs /data/thumbs &&
  if [ -f /data/restore/data/secret.key ]; then cp /data/restore/data/secret.key /data/secret.key; fi &&
  rm -rf /data/restore
'
docker compose --profile https up -d --build
```

The restore needs free space in the volume for the whole backup while it copies. Backups need room for one database copy in `/data/tmp`.

### Docker end-to-end test

`tests/docker-e2e.sh` checks the production setup on a test host with Docker and the Compose plugin. It builds both images, starts Swoopd behind Caddy, checks rate limits through Caddy, runs backup init and one backup, and restores the backup into a fresh volume. It also needs `curl`, `tar`, and Python 3 (or `python`). The first run takes several minutes because it builds both images.

```bash
bash tests/docker-e2e.sh
```

Use a clean Docker test host. The test refuses to start if the Swoopd container or volume names, the test Compose project `swoopd-e2e`, or host ports 3000 or 3101 already exist. It uses ports 80 and 443, or 127.0.0.1 ports 18080 and 18443 when those are busy. It runs from a temporary copy with fake test values only and never reads your `.env` or data folder. It uses a local Caddy certificate for `localhost` and a local restic REST server, so no public DNS or cloud bucket is needed. It removes its containers and volumes when it ends. The `tests/` folder is excluded from both production images.

Before an upgrade, run `./scripts/backup.sh`, update the files, then run `docker compose --profile https up -d --build` and rebuild the helper with `docker compose --profile backup build backup`. When you run the VPS installer again on an existing install, it updates the files, restarts the stack, and rebuilds the backup helper, but it does not take a backup first: run `./scripts/backup.sh` before the installer. Before opening sign-up, set storage quotas in Users, add your own terms and privacy pages, and note that Swoopd sends no email (admins reset passwords in Users and can reset two-factor login there). For an invite-only server, turn off open registration in Settings and hand out invite codes from Users. The included `caddy/Caddyfile` serves only `SWOOPD_DOMAIN`; custom bio domains need their own HTTPS site block (see [Bio pages and custom domains](#bio-pages-and-custom-domains)).

## Security

Swoopd is built to run as a public multi-user instance. These protections are on by default.

### Accounts and passwords

- Passwords are hashed with Argon2id. A failed sign-in for an unknown username still runs one Argon2 check, so timing does not show which usernames exist.
- New passwords need at least 10 characters. The server rejects common passwords (for example `password123`, `1234567890`, `qwertyuiop`) and passwords that contain the username.
- Sign-in creates a random session token. Only its SHA-256 hash is stored in the database. The cookie is `HttpOnly`, `SameSite=Lax`, and `Secure` over HTTPS.
- Changing a password, resetting it as an admin, or turning two-factor login on or off signs out the account's other browsers and replaces the account's API token. Old tokens stop working at once.

### Fresh confirmation for sensitive actions

These actions ask for your password again, plus a fresh authenticator code when two-factor login is on, even while you are signed in:

- Reveal or rotate your API token under **API & uploaders**
- Download or restore a server backup under **Settings → Backup & restore** or **System**
- Reset an account's password or two-factor login under **Users → Edit account**

`POST /api/user/confirm` checks the password and code and returns a signed, one-time token tied to the account that works for 5 minutes. Protected requests send it in the `X-Swoopd-Confirm` header. Without a valid token they answer HTTP 403 with code 2002. A token stops working after one use, after 5 minutes, or when the account's password or two-factor setting changes. Each authenticator code works once. Role and quota edits in Users do not need a confirmation.

### Two-factor authentication

Every account can turn on two-factor login under **Settings → Two-factor authentication**. Sign-in then asks for a fresh 6-digit code from any TOTP authenticator app (Google Authenticator, Aegis, 1Password, and so on). Each code works once: a code from the same or an older 30-second step is rejected. Turning 2FA on returns ten recovery codes; each works once if the authenticator is lost. Recovery codes are stored as SHA-256 hashes.

An admin can:

- Reset a user's two-factor authentication in **Users → Edit account**. This also signs that user out everywhere.
- Require two-factor authentication for admin pages in **Settings → Instance**. An admin without 2FA is then blocked from admin routes until they turn it on. The admin who turns the policy on must already have 2FA.

### Active sessions

**Settings → Active sessions** lists every signed-in browser and app with a device label, IP address, sign-in time, and expiry. Sign out one session, or sign out every other session at once. Disabling 2FA or resetting a password revokes the account's other sessions.

### Invites, quotas, and admin policy

When open registration is off, admins can still create invite codes in **Users → Invite codes**. Each code has an optional use limit (1–10000) and expiry. Registration with a valid code creates the account and spends one use. The sign-in page shows a "Create an account" link while any usable invite code exists. **Settings → Instance** sets a default storage quota for accounts that register themselves, and controls the admin two-factor policy. Admins can also set per-user quotas in **Users**.

### Request protection

- Unsafe requests (`POST`, `PUT`, `PATCH`, `DELETE`) with a foreign `Origin` or `Referer`, or with `Sec-Fetch-Site: cross-site`, get HTTP 403.
- Responses send `Content-Security-Policy` (scripts only from this site, `frame-ancestors 'none'`), `X-Content-Type-Options: nosniff`, `X-Frame-Options: DENY`, `Referrer-Policy`, `Permissions-Policy`, `Cross-Origin-Opener-Policy`, and HTTP `Strict-Transport-Security` on HTTPS. API responses send `Cache-Control: no-store`.
- Uploaded SVG and PDF files are served with a sandbox CSP (`sandbox; default-src 'none'; ...`) so they cannot run script on the site origin.
- The cleanup job removes expired sessions and invite codes, and updates are guarded by compare-and-swap checks so one code or recovery code cannot be used twice.
- `secret.key` is written with mode `0600` in an atomic step. The container data folder has mode `0700`.
- The activity log records sign-ins, two-factor changes, password and session changes, invite changes, and admin policy changes.

### Containers

`docker-compose.yml` runs Swoopd, Caddy, and the backup helper with a read-only root filesystem, all Linux capabilities dropped (Caddy keeps only `NET_BIND_SERVICE`), `no-new-privileges`, a small `/tmp` tmpfs, and a process limit. Caddy removes its `Server` banner, adds HSTS and the other security headers, and limits header and idle timeouts. `tests/docker-e2e.sh` checks these headers and the Swoopd and Caddy container settings on every run.

## Bio pages and custom domains

Every account has one bio page. Open **Bio page** in the dashboard to edit it:

- **Profile**: display name, page address (`/bio/{slug}`), typing line, bio, up to six badges, and an avatar
- **Links**: up to 40 links and social icons, reorderable, each with its own enable switch and click count
- **Look**: gradient presets, a solid color, or a background image; accent and text colors; solid, outline, or glass buttons; three fonts; embers, aurora, grid, or rain effects; a footer line
- **Custom domains**: connect up to five domains per account

The editor shows a live preview. Visitors open the page at `https://your-server/bio/{slug}`. Link clicks go through `/b/{slug}/{link_id}`, which counts the click and redirects to the destination.

### Connecting a domain

1. Create a DNS record for the domain, for example a `CNAME` record from `links.example.com` to the host name of your Swoopd server (use an `ALIAS` or `A` record for an apex domain).
2. Add the hostname in the bio editor under **Custom domains**.
3. Make sure your reverse proxy serves HTTPS for the new domain and sends the original `Host` header to Swoopd. With the included Caddy setup, add a site block for the hostname in `caddy/Caddyfile` and restart Caddy with `docker compose --profile https restart caddy`; the default block serves only `SWOOPD_DOMAIN`.

```nginx
server {
  listen 443 ssl;
  server_name links.example.com;
  # ssl_certificate and ssl_certificate_key ...
  location / {
    proxy_pass http://127.0.0.1:3000;
    proxy_set_header Host $host;
    proxy_set_header X-Forwarded-Proto $scheme;
    proxy_set_header X-Forwarded-For $proxy_add_x_forwarded_for;
  }
}
```

Swoopd matches the request `Host` header against the connected domains and serves that user's bio page at `/`. The dashboard and API stay reachable on the same host. `GET /api/bio/resolve` returns the bio page for the current host, or 404 when the host is not connected.

## Configuration

All settings are environment variables. `.env.example` lists them for local runs.

| Variable | Default | Description |
| --- | --- | --- |
| `HOST` | `0.0.0.0` | Address to listen on |
| `PORT` | `3000` | Port to listen on |
| `DATA_DIR` | `./data` | Folder for the database, uploads, thumbnails, and secret key |
| `PUBLIC_URL` | _(empty)_ | Public base URL for share links. Empty uses the request host |
| `TRUSTED_PROXIES` | `127.0.0.0/8, ::1` | Reverse proxy addresses (IP or CIDR, comma-separated) whose forwarded headers are trusted for rate limiting. `docker-compose.yml` defaults to `127.0.0.0/8, ::1, 172.16.0.0/12` for proxies on this host and Caddy |
| `MAX_UPLOAD_MB` | `100` | Maximum size per file (1–2048) |
| `FILES_LENGTH` | `8` | Length of generated file names (4–32) |
| `CLEANUP_INTERVAL_SECS` | `60` | How often expired files, links, sessions, and invite codes are removed |
| `SESSION_DAYS` | `30` | Days a browser stays signed in (1–90). Applies to new sessions |
| `APP_SECRET` | _(generated)_ | Secret used to sign sessions and unlock cookies. Generated into `DATA_DIR/secret.key` when empty |
| `FRONTEND_DIR` | `./web/dist` | Built dashboard folder. The Docker image sets `/app/web/dist` |
| `RUST_LOG` | `swoopd=info,tower_http=info` | Log filter |

## Local development

Requirements: Rust (stable), Node.js 20 or newer.

```bash
# 1. Backend on http://127.0.0.1:3000
cargo run

# 2. Frontend dev server on http://127.0.0.1:5173 (proxies /api, /u, /raw, /go to port 3000)
cd web
npm install
npm run dev
```

To serve the built dashboard from the Rust server:

```bash
cd web && npm run build
cd .. && cargo run --release
```

Run the automated tests (rate limits, two-factor login, recovery codes, sessions, invites, CSRF origin checks, security headers, and more):

```bash
cargo test
```

### Project layout

```
src/
  main.rs          startup, graceful shutdown, first-run hint
  config.rs        environment configuration
  db.rs            SQLite pool and migrations
  auth.rs          sessions, tokens, password hashing, unlock cookies
  events.rs        activity log helper
  ratelimit.rs     per-IP and per-account limits, trusted proxy parsing, and unit tests
  totp.rs          self-contained TOTP (SHA-1, base32) for two-factor login
  tests.rs         handler and HTTP tests for limits, 2FA, sessions, invites, CSRF, and headers
  routes/          HTTP handlers: auth, files, folders, tags, urls, admin, backup, bio, stats, public, serve, security, invites
  services/        upload pipeline and background cleanup
  models.rs        shared data types
  error.rs         JSON error responses
migrations/        SQL schema
web/               React + Vite dashboard and project website
  src/pages/       Landing, auth, overview, files, folders, links, tags, bio, API, users, system, settings
  src/pages/bio/   shared bio page view, presets, and icons
  src/components/  reusable UI pieces
  src/styles/      design tokens and page styles
install.sh                one-command installer for Linux and macOS
install.ps1               one-command installer for Windows
docker-compose.yml        Swoopd, Caddy HTTPS profile, and backup helper
.env.production.example   production settings template
caddy/Caddyfile           automatic HTTPS reverse proxy for SWOOPD_DOMAIN
backup/                   backup helper container (sqlite3 + restic)
scripts/backup.sh         nightly backup entry point for the host
scripts/vps-install.sh    one-command interactive installer for a fresh VPS (Docker + Caddy)
tests/                    Docker end-to-end test and restore test override
Dockerfile                multi-stage build (web → Rust → slim runtime)
```

## API

Every account has a personal token. Find it in the dashboard under **API & uploaders**, or rotate it there; both actions ask for your password again, plus an authenticator code when two-factor login is on. From a script, call `POST /api/user/confirm` with `{"password":"…","code":"…"}` and send the returned token in the `X-Swoopd-Confirm` header with the request; each token works once for 5 minutes. The token is also replaced when you change your password or turn two-factor login on or off, and when an admin resets either.

```bash
curl -X POST "http://localhost:3000/api/upload" \
  -H "Authorization: Bearer $SWOOPD_TOKEN" \
  -F "file=@./screenshot.png"
```

```json
{
  "files": [
    {
      "id": "…",
      "name": "tXAenbPS.png",
      "type": "image/png",
      "url": "http://localhost:3000/u/tXAenbPS.png"
    }
  ]
}
```

Authenticate with `Authorization: Bearer <token>` or `X-API-Token: <token>`.

### Upload options

Form fields: `file` (repeatable), `folder`, `expiresIn` (`never`, `1h`, `1d`, `7d`, `30d`), `password`, `maxViews`, `format` (`random`, `name`, `date`, `uuid`, `gfycat`), `tagIds`.

Upload headers also work:

| Header | Purpose |
| --- | --- |
| `X-Swoopd-Password` | Require a password to view the upload |
| `X-Swoopd-Deletes-At` | Expiry date as ISO-8601, or a relative duration such as `7d` |
| `X-Swoopd-Max-Views` | Delete after this many views |
| `X-Swoopd-Folder` | Folder ID to upload into |
| `X-Swoopd-No-Json` | Return plain URLs, one per line |

The older `X-Swoop-*` header names are still read.

### Main endpoints

| Method | Path | Description |
| --- | --- | --- |
| `POST` | `/api/upload` | Upload one or more files |
| `GET` | `/api/user/files` | List, search, and filter files |
| `PATCH` | `/api/user/files/{id}` | Update name, folder, tags, expiry, password, view limit |
| `DELETE` | `/api/user/files/{id}` | Delete a file |
| `POST` | `/api/user/files/bulk` | Delete, move, tag, or untag up to 500 files |
| `GET` | `/api/user/stats` | Totals, daily uploads, storage by type |
| `GET/POST` | `/api/user/folders` | List or create folders |
| `GET/POST` | `/api/user/tags` | List or create tags |
| `GET/POST` | `/api/user/urls` | List or create short links |
| `GET/PATCH` | `/api/user/bio` | Read or update your bio page |
| `PUT` | `/api/user/bio/links` | Replace the bio link list |
| `POST` | `/api/user/bio/avatar`, `/api/user/bio/background` | Upload a bio image (5 MB max) |
| `POST/DELETE` | `/api/user/bio/domains`, `/api/user/bio/domains/{id}` | Connect or remove a custom domain |
| `GET/POST` | `/api/users` | Admin: list or create users |
| `GET/PATCH` | `/api/server/settings` | Admin: read or update instance settings |
| `GET` | `/api/server/system` | Admin: server status, storage, and record counts |
| `GET` | `/api/server/events` | Admin: newest activity events |
| `GET/POST` | `/api/server/backup/export`, `/api/server/backup/import` | Admin: download or restore a backup archive (needs `X-Swoopd-Confirm`) |
| `POST` | `/api/auth/login/2fa` | Second sign-in step: `challenge` plus a TOTP code or a recovery code |
| `POST` | `/api/user/confirm` | Check your password (and authenticator code) and get a 5-minute confirmation token |
| `GET/POST` | `/api/user/token`, `/api/user/token/rotate` | Read or replace your API token (needs `X-Swoopd-Confirm`) |
| `POST` | `/api/user/2fa/setup`, `/api/user/2fa/enable`, `/api/user/2fa/disable` | Start, confirm, or turn off two-factor login |
| `GET` | `/api/user/sessions` | List your active sessions |
| `DELETE` | `/api/user/sessions/{id}` | Sign out one session |
| `POST` | `/api/user/sessions/revoke-others` | Sign out every other session |
| `GET/POST/DELETE` | `/api/invites`, `/api/invites/{id}` | Admin: list or create invite codes, or revoke one |
| `POST` | `/api/setup` | First-run admin account creation (accepts `registration_enabled`) |
| `GET` | `/api/healthcheck` | Health check used by the container |

Public routes: `GET /u/{name}` (view, `?download=1` to download), `GET /raw/{name}` (attachment), `GET /go/{code}` (redirect), `GET /b/{slug}/{link_id}` (bio link redirect with click count), `GET /bio/{slug}` (bio page data), `GET /api/bio/resolve` (bio page for the current host), `GET /api/bio/asset/{name}` (bio images), plus `/unlock` pages for password-protected resources.

## Rate limits

Requests are limited per client IP address and, for sign-in, identity confirmation, and uploads, per account:

| Endpoint | Limit |
| --- | --- |
| All routes | 600 requests per minute per IP |
| `POST /api/upload` | 60 uploads per minute per IP, and 60 uploads per 5 minutes per account |
| `POST /api/auth/login` | 5 attempts per minute per IP, and 20 attempts per 15 minutes per account name |
| `POST /api/auth/login/2fa` | Counts toward the same login limits as the password step |
| `POST /api/auth/register` | 5 attempts per minute, while sign-up is open or an invite code is supplied |
| `POST /api/setup` | 10 attempts per minute |
| `PATCH /api/user` (password change) | 5 attempts per minute |
| `POST /api/user/confirm` | 5 attempts per minute per IP, and 20 attempts per 15 minutes per account name |
| `POST /api/user/2fa/setup` and `POST /api/user/2fa/disable` | 5 attempts per minute |
| `POST /u/{name}/unlock` and `POST /go/{code}/unlock` | 10 attempts per minute, shared counter |

Over the limit, the server returns HTTP `429` with a `Retry-After` header that gives the wait in seconds. A correct password on login, unlock, password change, or identity confirmation clears that address's count. For accounts with two-factor login, the login and confirmation counters stay until the second step also passes; a full identity confirmation also clears the account-name count. Setup and registration count every request, and registration requests are only counted while sign-up is reachable. Profile updates that only change the username do not use the password-change limit. Counters live in memory and reset when the server restarts.

The client address is the TCP peer address. When the peer is listed in `TRUSTED_PROXIES` (default: loopback addresses), the server reads the forwarded headers instead: it checks every `X-Forwarded-For` value from right to left and uses the first address that is not a trusted proxy, then tries `X-Real-IP`. Set `TRUSTED_PROXIES` to your proxy's address when the proxy runs on another host or Docker network, for example `TRUSTED_PROXIES=172.16.0.0/12`. Forwarded headers from addresses outside the list are ignored.

## Data and backups

Everything lives under `DATA_DIR` (`/data` in Docker):

```
/data
  swoopd.db         SQLite database (WAL mode)
  uploads/          Stored files (bio images live in uploads/_bio/)
  thumbs/           Generated image thumbnails
  tmp/              Upload staging area and backup staging
  secret.key        Generated signing secret (when APP_SECRET is not set)
```

Back up the `/data` volume and you have the database, files, thumbnails, and secret. Never copy the live `swoopd.db` file while Swoopd is running: it can be half-written. Use SQLite `VACUUM INTO` (as `./scripts/backup.sh` does) or the dashboard export. For automatic off-site backups with restic, see [Production hosting](#production-hosting).

### Export and import from the dashboard

Administrators can download and restore a backup without touching the disk. Open **Settings → Backup & restore**, or **System → Backup & restore**:

- **Export** builds a `.tar` archive with `manifest.json`, a consistent `swoopd.db` snapshot (`VACUUM INTO`), `secret.key`, and every file under `uploads/` and `thumbs/`. The data folder must be 2 GB or smaller to export; the server deletes the temporary archive as soon as the download ends. Export asks for your password again, plus an authenticator code when two-factor login is on.
- **Import** takes a Swoopd backup `.tar` up to 2 GB. Backups made before the rename (`swoop.db` inside) also import. The server checks every path and verifies the SQLite file, then swaps the upload folders and replaces all accounts, two-factor settings, invite codes, files, folders, tags, short links, bio pages, domains, events, and settings in one transaction. If a step fails, the old folders go back. Sessions are never restored: every user (including you) signs in again. Import asks for the same confirmation before it reads the upload.
- A restore keeps the server's environment configuration and its own `secret.key`. If you restore onto a new server with `PUBLIC_URL` set, links use the new address.

## License

MIT

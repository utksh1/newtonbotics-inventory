# Docker deployment

The `Dockerfile` builds one image with the frontend, API, PostgreSQL 16, Redis 7 and Caddy. Each Compose file starts one `app` container. In production, Caddy provides automatic HTTPS; PostgreSQL and Redis bind to the container's loopback interface and are not published to the host.

```text
internet -> Caddy :80/:443 -> API + frontend :3000
                              PostgreSQL :5432 + Redis :6379 (same container)
```

The local `compose.yaml` publishes ports 3000, 5432 and 6379 for the app and local tooling. The production Compose file publishes only Caddy's 80 and 443 ports. Production cookies are `Secure` and WebAuthn needs HTTPS.

## Prerequisites

- A Linux host (or VM) with Docker Engine and the Compose plugin.
- A DNS name pointing at the host, with ports 80 and 443 open to the internet (Let's Encrypt needs both).
- The values listed in [`deployment.md`](deployment.md): Google OAuth client, Gmail App Password, and the sender address.

## Local startup

```sh
docker compose up -d --build
docker compose ps
curl -fsS http://localhost:3000/api/health
```

Open `http://localhost:3000` for the frontend and use that same origin for sign-in and passkeys. Rebuild with `docker compose up -d --build` after changing source code. Database migrations run automatically when the API starts.

## First production deploy

```sh
git clone <repo> newtonbotics && cd newtonbotics
cp .env.production.example .env
chmod 600 .env
# Edit .env: DOMAIN, POSTGRES_PASSWORD (openssl rand -hex 24), Google and SMTP values.
docker compose -f compose.prod.yaml up -d --build
docker compose -f compose.prod.yaml ps
```

Compose refuses to start if `DOMAIN`, `POSTGRES_PASSWORD`, or the SMTP user, password, or sender is missing. Database migrations run automatically when the API starts. Set the Google redirect URI to `https://<DOMAIN>/api/auth/google/callback`.

Check the deployment:

```sh
curl -fsS https://<DOMAIN>/api/health
```

Then follow the checks in [`deployment.md`](deployment.md) (home page, sign-in, `/admin/settings` test email).

## Create the first administrator

Run the interactive bootstrap command inside the running container:

```sh
docker compose -f compose.prod.yaml exec app create_admin
```

Enter the administrator's email and name. It sets no password; sign in with Google or use the email password-reset flow.

## Test locally with HTTPS

Set `DOMAIN=localhost` in `.env` (use dummy SMTP values). Caddy then issues a certificate from its own internal CA, so browsers warn until you trust it:

```sh
docker compose -f compose.prod.yaml up -d --build
curl -k https://localhost/api/health
# Optional: trust Caddy's local CA so browsers accept it.
docker compose -f compose.prod.yaml cp app:/data/caddy/pki/authorities/local/root.crt ./caddy-local-root.crt
```

If ports 80/443 are taken on your machine, set `HTTP_PORT` and `HTTPS_PORT` in `.env` (for example 8080 and 8443) and browse to `https://localhost:8443`.

## Operations

```sh
# Logs
docker compose -f compose.prod.yaml logs -f app

# Update to a new release
git pull
docker compose -f compose.prod.yaml up -d --build

# Stop (data volumes are kept)
docker compose -f compose.prod.yaml down
```

Never use `down -v` on a real deployment: it deletes the PostgreSQL volume.

### Backups

Take a custom-format dump from the running database inside the app container and copy it off the host (see [`backup-restore.md`](backup-restore.md) for targets, retention, encryption, and the restore drill):

```sh
umask 077
docker compose -f compose.prod.yaml exec -T app sh -c \
  'PGPASSWORD="$POSTGRES_PASSWORD" pg_dump -h 127.0.0.1 -U newton -d newtonbotics --format=custom --no-owner --no-acl' \
  > "newtonbotics-$(date -u +%Y%m%dT%H%M%SZ).dump"
```

To restore into an empty verification database:

```sh
docker compose -f compose.prod.yaml exec app sh -c \
  'PGPASSWORD="$POSTGRES_PASSWORD" createdb -h 127.0.0.1 -U newton verify'
docker compose -f compose.prod.yaml exec -T app sh -c \
  'PGPASSWORD="$POSTGRES_PASSWORD" pg_restore -h 127.0.0.1 -U newton --no-owner --no-acl -d verify' \
  < newtonbotics-YYYYMMDDTHHMMSSZ.dump
```

After restoring production data, clear Redis sessions with `docker compose -f compose.prod.yaml exec app redis-cli -h 127.0.0.1 FLUSHALL`. Caddy's certificates live in the `caddy_data` volume; losing it only triggers re-issuance.

## Volumes

| Volume | Contents |
| --- | --- |
| `postgres_data` | PostgreSQL data (the durable store; back it up) |
| `redis_data` | Redis append-only file (sessions and caches) |
| `caddy_data`, `caddy_config` | TLS certificates and Caddy state |

## Notes

- The API runs as a non-root user and the container has a health check on `/api/health` (database and Redis).
- In production, `TRUST_PROXY_HEADERS=true` is set because the API only receives requests through Caddy, which sets `X-Forwarded-For`.
- Redis has no password because it binds only to the container's loopback interface in production.

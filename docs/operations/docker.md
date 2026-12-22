# Docker deployment

`Dockerfile` builds one image containing the API binary, `create_admin`, and the built web app. `compose.prod.yaml` runs it behind Caddy (automatic HTTPS) with PostgreSQL 16 and Redis 7.

```text
internet -> caddy :80/:443 -> api :3000 -> postgres, redis   (postgres and redis are internal only)
```

Only Caddy publishes host ports. PostgreSQL and Redis sit on an internal Docker network with no route to the internet and no published ports. Production cookies are `Secure` and WebAuthn needs HTTPS, which is why the proxy is part of the stack.

## Prerequisites

- A Linux host (or VM) with Docker Engine and the Compose plugin.
- A DNS name pointing at the host, with ports 80 and 443 open to the internet (Let's Encrypt needs both).
- The values listed in [`deployment.md`](deployment.md): Google OAuth client, Gmail App Password, and the sender address.

## First deploy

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

The command prompts on stdin, so it needs a terminal (`-it` is implied by `run`, which allocates a TTY by default):

```sh
docker compose -f compose.prod.yaml run --rm api create_admin
```

Enter the administrator's email and name. It sets no password; sign in with Google or use the email password-reset flow.

## Test locally with HTTPS

Set `DOMAIN=localhost` in `.env` (use dummy SMTP values). Caddy then issues a certificate from its own internal CA, so browsers warn until you trust it:

```sh
docker compose -f compose.prod.yaml up -d --build
curl -k https://localhost/api/health
# Optional: trust Caddy's local CA so browsers accept it.
docker compose -f compose.prod.yaml cp caddy:/data/caddy/pki/authorities/local/root.crt ./caddy-local-root.crt
```

If ports 80/443 are taken on your machine, set `HTTP_PORT` and `HTTPS_PORT` in `.env` (for example 8080 and 8443) and browse to `https://localhost:8443`. The development `compose.yaml` publishes PostgreSQL and Redis on host ports 5432 and 6379; the production stack does not, so the two can run side by side.

## Operations

```sh
# Logs
docker compose -f compose.prod.yaml logs -f api

# Update to a new release
git pull
docker compose -f compose.prod.yaml up -d --build

# Stop (data volumes are kept)
docker compose -f compose.prod.yaml down
```

Never use `down -v` on a real deployment: it deletes the PostgreSQL volume.

### Backups

Take a custom-format dump from the running database container and copy it off the host (see [`backup-restore.md`](backup-restore.md) for targets, retention, encryption, and the restore drill; this only shows the Docker form):

```sh
umask 077
docker compose -f compose.prod.yaml exec -T postgres \
  pg_dump -U newton -d newtonbotics --format=custom --no-owner --no-acl \
  > "newtonbotics-$(date -u +%Y%m%dT%H%M%SZ).dump"
```

To restore into an empty verification database, pipe the dump into `pg_restore` the same way:

```sh
docker compose -f compose.prod.yaml exec -T postgres createdb -U newton verify
docker compose -f compose.prod.yaml exec -T postgres \
  pg_restore -U newton --no-owner --no-acl -d verify < newtonbotics-YYYYMMDDTHHMMSSZ.dump
```

After restoring production data, clear Redis sessions (`docker compose -f compose.prod.yaml exec redis redis-cli FLUSHALL`) before restarting the API. Caddy's certificates live in the `caddy_data` volume; losing it only triggers re-issuance.

## Volumes

| Volume | Contents |
| --- | --- |
| `postgres_data` | PostgreSQL data (the durable store; back it up) |
| `redis_data` | Redis append-only file (sessions and caches) |
| `caddy_data`, `caddy_config` | TLS certificates and Caddy state |

## Notes

- The API container runs as a non-root user and has a built-in health check on `/api/health` (database and Redis).
- `TRUST_PROXY_HEADERS=true` is set in the compose file because the API is reachable only through Caddy, which sets `X-Forwarded-For`. Do not publish the API port directly.
- Redis has no password because it is only reachable on the internal network.

#!/usr/bin/env bash
set -Eeuo pipefail

children=()

stop_children() {
  local pid
  for pid in "${children[@]}"; do
    kill -TERM "$pid" 2>/dev/null || true
  done
  for pid in "${children[@]}"; do
    wait "$pid" 2>/dev/null || true
  done
}
trap stop_children EXIT

redis_dir="${REDIS_DIR:-/var/lib/redis}"
mkdir -p "$redis_dir"
chown -R redis:redis "$redis_dir"

postgres_bind="${POSTGRES_LISTEN_ADDRESSES:-127.0.0.1}"
redis_bind="${REDIS_BIND:-127.0.0.1}"
redis_protected_mode="${REDIS_PROTECTED_MODE:-yes}"

/usr/local/bin/docker-entrypoint.sh postgres -c "listen_addresses=${postgres_bind}" &
children+=("$!")
gosu redis redis-server \
  --bind "$redis_bind" \
  --protected-mode "$redis_protected_mode" \
  --port 6379 \
  --dir "$redis_dir" \
  --appendonly yes &
children+=("$!")

services_ready=false
for _ in {1..90}; do
  if pg_isready -q -h 127.0.0.1 -p 5432 -U "${POSTGRES_USER:-newton}" -d "${POSTGRES_DB:-newtonbotics}" \
    && redis-cli -h 127.0.0.1 -p 6379 ping 2>/dev/null | grep -q PONG; then
    services_ready=true
    break
  fi
  sleep 1
done
if [[ "$services_ready" != true ]]; then
  echo 'PostgreSQL or Redis did not become ready.' >&2
  exit 1
fi

if (($#)); then
  gosu newton "$@"
  exit $?
fi

gosu newton /app/newtonbotics-api &
api_pid="$!"
children+=("$api_pid")

api_ready=false
for _ in {1..90}; do
  if curl -fsS "http://127.0.0.1:${PORT:-3000}/api/health" >/dev/null; then
    api_ready=true
    break
  fi
  if ! kill -0 "$api_pid" 2>/dev/null; then
    echo 'The API exited before becoming ready.' >&2
    exit 1
  fi
  sleep 1
done
if [[ "$api_ready" != true ]]; then
  echo 'The API did not become ready.' >&2
  exit 1
fi

if [[ -n "${DOMAIN:-}" ]]; then
  caddy run --config /etc/caddy/Caddyfile --adapter caddyfile &
  children+=("$!")
fi

set +e
wait -n "${children[@]}"
status="$?"
set -e
exit "$status"

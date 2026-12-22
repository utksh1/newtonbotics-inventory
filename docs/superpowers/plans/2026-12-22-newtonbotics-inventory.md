# NewtonBotics Lab Inventory Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Build and deploy the hosted NewtonBotics lab inventory application — remote member portal (Google OAuth, Passkeys, Gmail magic links, onboarding & admin approval), authorized lab-PC kiosk (card tap / student ID with 120 s reset), role-based admin dashboard, inventory/overdue/write-off engine, component photo uploads, CSV exports, and Phase 6 NFC/RF reader integration.

**Architecture:** A React (TypeScript + Vite + Tailwind CSS) SPA (`apps/web`) served under a single origin (`APP_BASE_URL`) by a Rust `axum` API (`apps/api`). PostgreSQL (`sqlx` runtime-checked queries + embedded `sqlx::migrate!`) is the ACID source of truth for all durable entities, `SELECT ... FOR UPDATE` stock locks, audit/movement logs, idempotency records, `kiosk_devices`, and `component_images`. Redis (`redis`) stores TTL-bound personal sessions, 120 s sliding kiosk sessions, WebAuthn challenges, OAuth PKCE state, rate-limit counters, and mutation-invalidated read caches. Member custody actions and admin-confirmed locked handovers/returns require the authorized lab-PC device cookie; remote sessions allow catalog browsing, rental tracking, locked requests, request/return rejection, issue reporting, and profile management.

**Tech Stack:** React 19, TypeScript, Vite, Tailwind CSS, `@simplewebauthn/browser`, Vitest, Testing Library, Playwright; Rust 1.100+, `axum`, `tokio`, `sqlx` (`postgres`), `redis`, `tower-http`, `webauthn-rs`, `oauth2`, `lettre` (Gmail SMTP), `argon2`, `chrono`, `uuid`, `sha2`, `rand`, `csv`; PostgreSQL 16, Redis 7.

**Spec:** `docs/superpowers/specs/2026-12-22-newtonbotics-inventory-design.md` — read all sections before starting; items marked `[Our call]` are settled defaults ready to build.

---

## Global Constraints

- **Single Origin & Cookies:** Production serves `apps/web/dist` from `apps/api` under `APP_BASE_URL` (HTTPS required). Cookies are `HttpOnly`, `Secure` when `APP_ENV=production`, `SameSite=Lax` on `nb_session` (for Google OAuth redirects), `SameSite=Strict` on `nb_kiosk_device` and `nb_kiosk`, with `X-Requested-With` CSRF validation on all cookie-authenticated non-GET/HEAD requests.
- **PostgreSQL vs. Redis Boundary:** PostgreSQL owns all durable records, `inventory_balances`, `stock_movements`, `audit_logs`, `idempotency_keys`, `kiosk_devices`, `component_images`, `user_accounts`, `passkey_credentials`, `auth_tokens`. Stock decisions always query and lock PostgreSQL rows (`SELECT ... FOR UPDATE` in sorted `component_id` order) — never read stock authority from Redis.
- **Redis Ephemeral Keys:** `sess:<sha256>` (personal session), `user_sess:<user_id>` (set of active `sha256` keys for instant revocation), `kiosk_sess:<sha256>` (sliding TTL from `app_settings.kiosk_timeout_seconds`, default `120`), `webauthn:<ceremony_id>` (300 s), `oauth:<state>` (600 s), `rl:<bucket>:<key>` (rate limits), `cache:catalog` & `cache:admin:overview` (30 s TTL, synchronously deleted on stock/component/checkout/request/return/issue/member writes).
- **Session lifetime & Kiosk privacy:** Personal sessions have a 7-day member / 8-hour admin absolute lifetime with sliding Redis expiry capped at that lifetime. Kiosk responses and pages send `Cache-Control: no-store`; member details remain in memory only and are cleared on completion, cancel, timeout, navigation, and session-end. Completion/cancel returns to the welcome screen; another action requires a new identification.
- **Roles & Account Lifecycle:** Roles are `MEMBER | USER | ADMIN` (`USER` is reserved for future core-team permissions and receives `403 FORBIDDEN` on all `/api/admin/*` routes in v1). Account statuses are `INVITED | UNVERIFIED | ONBOARDING | PENDING_APPROVAL | ACTIVE | REJECTED | DISABLED`.
- **Shared Lab-PC Session Isolation:** Entering `/kiosk`, calling `POST /api/kiosk/identify`, calling `POST /api/kiosk/session/end`, or clicking "Return to Kiosk" from `/admin` revokes any active `nb_session` on that browser. `POST /api/kiosk/simulate-tap` exists **only** when `APP_ENV != "production"`.
- **Physical Custody Gate:** `POST /api/checkouts`, `POST /api/consumption`, `POST /api/returns`, and `POST /api/returns/locked` require a valid, unrevoked `nb_kiosk_device` cookie (`403 KIOSK_REQUIRED` remotely). `POST /api/admin/requests/:id/confirm` and `POST /api/admin/returns/:id/accept` require both an active `ADMIN` session and this device cookie; rejection remains available remotely.
- **Inventory & Overdue Rules:** `CONSUMABLE` components must have `storage_type = 'OPEN'` (DB `CHECK`). Returnable invariant: `owned = available + borrowed + damaged + other_unavailable` (all `>= 0`). Integer quantities in per-component `unit`. Stock adjustments are explicit `RECEIVE`, `RECLASSIFY` (bucket move, owned unchanged), and `COUNT_CORRECTION` (signed delta to one non-borrowed bucket and owned). New stock and corrections always create journal entries. Overdue is computed at read time using `app_settings.default_loan_days` (default `14`). Overdue members receive `409 OVERDUE_LOANS_BLOCK` on `POST /api/checkouts`, `/api/requests`, and `/api/consumption`, and on admin handover confirmation unless `{ overrideOverdue: true, overrideReason }` is supplied.
- **Transaction lock order:** For all return/write-off paths: lock affected `checkout_items` by ascending ID; lock the associated pending `return_entries` by ascending ID; then lock `inventory_balances` by ascending component ID. For locked-return acceptance, resolve the checkout item without a lock, then acquire locks in that order. All locks and idempotency receipts live in the same transaction.
- **Idempotency & Error Contract:** All stock/state submissions use `idempotency_keys` keyed by `(scope, key)` + SHA-256 payload hash (`409 IDEMPOTENCY_CONFLICT` on mismatch). Claim/replay, domain changes, and response receipt commit in one PostgreSQL transaction. Clients reuse the same key and payload after uncertain network results; payload edits get a new key. Errors always return JSON `{ "error": { "code": "...", "message": "..." } }`; known codes include `INVALID_TOKEN` (`400`), `UNAUTHENTICATED` (`401`), `FORBIDDEN` / `KIOSK_REQUIRED` (`403`), `NOT_FOUND` (`404`), stock/state/overdue/idempotency conflicts (`409`), and `RATE_LIMITED` (`429`).
- **UI & Accessibility:** Desktop mouse/keyboard first, responsive for remote mobile checks, light/dark themes (`localStorage` `nb-theme` -> `<html data-theme>`), visible focus rings, non-color status indicators, robotics line-art accents + placeholder logo slot.

---

## Review Focus

Five concrete failure modes implied by the spec, each pinned to a specific task's tests:

1. **Email squatting before Google OAuth / magic-link signup:** An attacker calls `POST /api/auth/register` with a member's email without verifying it, then the real member signs in with Google OAuth — the unverified row must be superseded cleanly without blocking Google OAuth or leaking pre-enrolled membership. *Pinned in Task 5.*
2. **Lingering `nb_session` on shared lab PC:** An admin authorizes the lab PC or signs into `/admin`, then opens `/kiosk` or a student taps a card — `nb_session` must be revoked immediately so the student cannot reach `/admin` or act under the admin's identity, and `POST /api/kiosk/session/end` wipes all rendered member details. *Pinned in Task 11.*
3. **Final-unit race & mismatched idempotency key:** Two concurrent checkouts (or request confirmations) for the final unit yield exactly one winner and one `409 STOCK_CONFLICT` with zero negative balances; reusing an idempotency key with a different payload returns `409 IDEMPOTENCY_CONFLICT`. *Pinned in Tasks 13 & 15.*
4. **Over-return & remote bypass of physical custody:** Returning more than `outstanding - pending_locked_returns` rejects with `409 RETURN_EXCEEDS_OUTSTANDING`, and calling physical checkout/return/consumable endpoints from a non-kiosk remote browser rejects with `403 KIOSK_REQUIRED` with zero stock changes. *Pinned in Tasks 13 & 14.*
5. **Image upload spoofing & CSV formula injection:** Uploading disguised non-image bytes (e.g., SVG/HTML labeled `image/png`) or `> 2 MB` to `/api/admin/components/:id/image` rejects via magic-byte inspection; CSV exports neutralize leading `=`, `+`, `-`, `@`, `\t`, `\r` cells. *Pinned in Task 8.*

---

## File Map

- `Cargo.toml` — Rust workspace (`members = ["apps/api"]`).
- `package.json` — Root npm workspace (`apps/web`, `e2e`) and top-level scripts (`test`, `typecheck`, `build`, `test:e2e`).
- `compose.yaml` — `postgres:16` (`5432`) and `redis:7` (`6379`) with healthchecks.
- `.env.example` — Required env configuration including Gmail SMTP & Google OAuth keys.
- `apps/api/migrations/` — SQLx migrations (`0001_init.sql`, `0002_seed_defaults.sql`).
- `apps/api/src/` — `main.rs`, `lib.rs`, `config.rs`, `error.rs`, `db.rs`, `cache.rs`, `mailer.rs`, `auth/` (`password.rs`, `tokens.rs`, `sessions.rs`, `csrf.rs`, `oauth.rs`, `passkey.rs`, `rbac.rs`, `kiosk.rs`), `services/` (`idempotency.rs`, `inventory.rs`, `images.rs`, `csv_export.rs`, `members.rs`, `checkout.rs`, `returns.rs`, `requests.rs`, `consumption.rs`, `issues.rs`, `history.rs`), `routes/` (`auth.rs`, `onboarding.rs`, `admin_signups.rs`, `admin_inventory.rs`, `admin_dashboard.rs`, `admin_members.rs`, `admin_kiosk.rs`, `kiosk.rs`, `catalog.rs`, `checkouts.rs`, `returns.rs`, `requests.rs`, `consumption.rs`, `issues.rs`, `admin_history.rs`), `bin/create_admin.rs`.
- `apps/api/tests/` — Integration tests against real Postgres + Redis + `common/mod.rs`.
- `apps/web/src/` — `main.tsx`, `App.tsx`, `api.ts`, `theme.css`, `components/`, `layouts/`, `pages/` (`auth/`, `member/`, `kiosk/`, `admin/`), `reader/`.
- `apps/web/tests/` — Vitest + Testing Library unit tests.
- `e2e/` — Playwright config and browser tests.
- `docs/operations/` — `reader-setup.md`, `deployment.md`, `backup-restore.md`, `member-guide.md`.

---

## Phase 0 — Foundation & Database

**Phase 0 Exit Gate:** `docker compose up -d` starts PostgreSQL 16 and Redis 7; `cargo test --manifest-path apps/api/Cargo.toml` passes health and DB schema invariant tests; `npm run typecheck` and `npm run build --workspace apps/web` pass cleanly.

### Task 1: Bootstrap Rust + React Workspaces, Compose Services & Health Endpoint

**Files:**
- Create: `Cargo.toml`, `package.json`, `compose.yaml`, `.env.example`, `README.md`, `apps/api/Cargo.toml`, `apps/api/src/main.rs`, `apps/api/src/lib.rs`, `apps/api/src/config.rs`, `apps/api/src/error.rs`, `apps/api/tests/common/mod.rs`, `apps/api/tests/health.rs`, `apps/web/package.json`, `apps/web/tsconfig.json`, `apps/web/vite.config.ts`, `apps/web/index.html`, `apps/web/src/main.tsx`, `apps/web/src/App.tsx`

**Interfaces:**
- Produces:
  - `Config::from_env() -> Result<Config, ConfigError>` with fields: `database_url`, `redis_url`, `session_secret`, `app_base_url`, `app_env` (`"development" | "production" | "test"`), `port`, `google_client_id`, `google_client_secret`, `smtp_host`, `smtp_port`, `smtp_user`, `smtp_pass`, `smtp_from`
  - `AppError { pub status: StatusCode, pub code: &'static str, pub message: String }` implementing `IntoResponse` -> JSON `{ "error": { "code", "message" } }`
  - `AppState` & `build_router(state: AppState) -> Router` serving `GET /api/health` (`200 { "status": "ok", "db": "ok", "redis": "ok" }`, `503` if DB or Redis fails) and static SPA fallback from `apps/web/dist` when present
  - `common::spawn_test_app() -> TestApp` creating an isolated per-test schema/DB or clean truncate + Redis flush prefix for integration tests.

- [x] **Step 1: Create the minimal Rust test harness and write the health test**

Create only the workspace/package manifests, an empty `apps/api/src/lib.rs`, and `apps/api/tests/common/mod.rs` with a `TestApp` wrapping `Router::new()` and a GET helper. Do not add the health route yet. Then add the failing test below. This lets the test compile and fail because `/api/health` is missing, rather than because Cargo has no manifest.

```rust
// apps/api/tests/health.rs
#[tokio::test]
async fn health_returns_ok_when_postgres_and_redis_are_reachable() {
    let app = common::spawn_test_app().await;
    let res = app.get("/api/health").await;
    assert_eq!(res.status(), 200);
    assert_eq!(
        res.json(),
        serde_json::json!({ "status": "ok", "db": "ok", "redis": "ok" })
    );
}
```

- [x] **Step 2: Run the test to verify it fails**

Run: `cargo test --manifest-path apps/api/Cargo.toml --test health`
Expected: FAIL — the empty router returns `404`, not the expected `200` health JSON.

- [x] **Step 3: Scaffold workspaces, compose services, config, error envelope, and health route**

1. Create `Cargo.toml` (`[workspace] resolver = "2" members = ["apps/api"]`) and `apps/api/Cargo.toml` pinning `axum = "0.8"`, `tokio = { version = "1", features = ["full"] }`, `sqlx = { version = "0.8", features = ["runtime-tokio", "tls-rustls", "postgres", "chrono", "uuid", "json", "migrate"] }`, `redis = { version = "0.29", features = ["tokio-comp", "connection-manager"] }`, `tower-http = { version = "0.6", features = ["fs", "trace", "limit"] }`, `axum-extra = { version = "0.10", features = ["cookie", "multipart"] }`, `serde`, `serde_json`, `chrono`, `uuid`, `argon2`, `lettre = { version = "0.11", features = ["tokio1-rustls-tls", "smtp-transport", "builder"] }`, `webauthn-rs`, `oauth2`, `reqwest`, `sha2`, `hex`, `rand`, `csv`, `thiserror`, `tracing`, `tracing-subscriber`.
2. Create `compose.yaml` with `postgres:16` (`POSTGRES_USER=newton`, `POSTGRES_PASSWORD=newton`, `POSTGRES_DB=newtonbotics`, port `5432`, `pg_isready` healthcheck) and `redis:7` (port `6379`, `redis-cli ping` healthcheck).
3. Create `.env.example` with `DATABASE_URL`, `REDIS_URL`, `SESSION_SECRET`, `APP_BASE_URL=http://localhost:5173`, `APP_ENV=development`, `PORT=3000`, `GOOGLE_CLIENT_ID`, `GOOGLE_CLIENT_SECRET`, `SMTP_HOST=smtp.gmail.com`, `SMTP_PORT=465`, `SMTP_USER`, `SMTP_PASS`, `SMTP_FROM`.
4. Create `package.json` (workspaces `apps/web`, `e2e`, scripts `test`, `typecheck`, `build`, `test:e2e`) and `apps/web` (`react`, `react-dom`, `react-router-dom`, `@simplewebauthn/browser`, `tailwindcss`, `vite`, `vitest`, `@testing-library/react`, `@testing-library/user-event`, `jsdom`) with Vite proxy `/api -> http://127.0.0.1:3000`.
5. Implement `config.rs`, `error.rs`, `lib.rs` (`/api/health` running `SELECT 1` on Postgres and `PING` on Redis), `main.rs`, and `tests/common/mod.rs` (`TestApp` using `axum::Router` directly via `tower::ServiceExt` or ephemeral TCP listener + cookie jar). Initialize git (`git init`) if not already initialized.

- [x] **Step 4: Run health test, typecheck, and web build**

Run: `docker compose up -d && cargo test --manifest-path apps/api/Cargo.toml --test health && npm install && npm run typecheck && npm run build --workspace apps/web`
Expected: PASS — `/api/health` returns `200`, TypeScript check and Vite build exit `0`.

- [x] **Step 5: Commit**

```bash
git add Cargo.toml package.json compose.yaml .env.example README.md apps/
git commit -m "chore: bootstrap Rust axum API, React web workspace, compose and health check"
```

### Task 2: PostgreSQL Schema, Migrations & Database Invariants

**Files:**
- Create: `apps/api/migrations/0001_init.sql`, `apps/api/migrations/0002_seed_defaults.sql`, `apps/api/src/db.rs`, `apps/api/tests/schema_constraints.rs`
- Modify: `apps/api/src/lib.rs`, `apps/api/tests/common/mod.rs`

**Interfaces:**
- Consumes: `Config` (Task 1).
- Produces:
  - `init_pool(database_url: &str) -> Result<PgPool, sqlx::Error>` in `apps/api/src/db.rs` executing embedded `sqlx::migrate!("./migrations")`
  - PostgreSQL enums: `user_role ('MEMBER','USER','ADMIN')`, `account_status ('INVITED','UNVERIFIED','ONBOARDING','PENDING_APPROVAL','ACTIVE','REJECTED','DISABLED')`, `token_purpose ('EMAIL_VERIFY','LOGIN','PASSWORD_RESET','INVITE')`, `member_status ('ACTIVE','INACTIVE')`, `card_status ('ACTIVE','REPLACED','REVOKED')`, `tracking_mode ('RETURNABLE','CONSUMABLE')`, `storage_type ('OPEN','LOCKED')`, `request_status ('PENDING','CONFIRMED','REJECTED','CANCELLED')`, `checkout_status ('OPEN','CLOSED')`, `return_status ('PENDING','ACCEPTED','REJECTED')`, `issue_status ('OPEN','UNDER_REVIEW','RESOLVED')`, `movement_type ('RECEIVE','RECLASSIFY','COUNT_CORRECTION','CHECKOUT','RETURN','CONSUME','REPAIR','DISPOSAL')`
  - Tables: `user_accounts` (lowercase trimmed email; `INVITED` included), `passkey_credentials`, `auth_tokens`, `kiosk_devices`, `members` (trimmed student ID; `updated_at`), `cards` (`identifier` stored canonical uppercase; `UNIQUE (identifier) WHERE status = 'ACTIVE'`), `categories`, `components` (`CHECK (tracking_mode != 'CONSUMABLE' OR storage_type = 'OPEN')`, `CHECK ((tracking_mode = 'RETURNABLE') OR (consumption_threshold IS NOT NULL AND consumption_threshold > 0))`), `component_images`, `inventory_balances` (`CHECK (available >= 0 AND borrowed >= 0 AND damaged >= 0 AND other_unavailable >= 0 AND owned = available + borrowed + damaged + other_unavailable)`), `requests`, `request_items`, `checkouts`, `checkout_items` (`CHECK (checked_out_quantity > 0 AND returned_working_quantity >= 0 AND returned_damaged_quantity >= 0 AND written_off_quantity >= 0 AND returned_working_quantity + returned_damaged_quantity + written_off_quantity <= checked_out_quantity)`), `return_entries` (`accepted_working_quantity?`, `accepted_damaged_quantity?` separate from submitted quantities), `issue_reports`, `consumption_entries`, `stock_movements`, `audit_logs`, `app_settings` (seeded `default_loan_days='14'`, `kiosk_timeout_seconds='120'`), `idempotency_keys` (`PRIMARY KEY (scope, key)`)
  - Test fixture factories in `common/mod.rs`: `seed_category`, `seed_component`, `seed_member`, `seed_admin_user`, `seed_checkout`, `seed_component_with_stock`. Stock-bearing factories create balances through journaled `RECEIVE` movements (never balance-only inserts), so reconciliation fixtures begin consistent.

- [x] **Step 1: Write the failing schema constraint integration tests**

```rust
// apps/api/tests/schema_constraints.rs
#[tokio::test]
async fn enforces_active_card_uniqueness_and_allows_relink_after_replacement() {
    let app = common::spawn_test_app().await;
    let m1 = app.seed_member("Ada", "NB-01", None).await;
    let m2 = app.seed_member("Bob", "NB-02", None).await;
    sqlx::query("INSERT INTO cards (id, member_id, identifier, status) VALUES ($1, $2, 'CARD-1', 'ACTIVE')")
        .bind(uuid::Uuid::new_v4()).bind(m1).execute(&app.pool).await.unwrap();
    let dup = sqlx::query("INSERT INTO cards (id, member_id, identifier, status) VALUES ($1, $2, 'CARD-1', 'ACTIVE')")
        .bind(uuid::Uuid::new_v4()).bind(m2).execute(&app.pool).await;
    assert!(dup.is_err());
    sqlx::query("UPDATE cards SET status = 'REPLACED', replaced_at = now() WHERE identifier = 'CARD-1'")
        .execute(&app.pool).await.unwrap();
    sqlx::query("INSERT INTO cards (id, member_id, identifier, status) VALUES ($1, $2, 'CARD-1', 'ACTIVE')")
        .bind(uuid::Uuid::new_v4()).bind(m2).execute(&app.pool).await.unwrap();
}

#[tokio::test]
async fn enforces_consumable_open_only_bucket_invariant_and_positive_quantities() {
    let app = common::spawn_test_app().await;
    let cat = app.seed_category("Batteries").await;
    let locked_cons = sqlx::query(
        "INSERT INTO components (id, category_id, name, description, location, unit, tracking_mode, storage_type, low_stock_threshold, consumption_threshold)
         VALUES ($1, $2, 'LiPo', '', 'Cab A', 'pieces', 'CONSUMABLE', 'LOCKED', 2, 1)"
    ).bind(uuid::Uuid::new_v4()).bind(cat).execute(&app.pool).await;
    assert!(locked_cons.is_err());

    let comp = app.seed_component(cat, "IMU", "RETURNABLE", "OPEN", 5, None).await;
    let bad_bal = sqlx::query(
        "UPDATE inventory_balances SET available = 2, borrowed = 1, owned = 5 WHERE component_id = $1"
    ).bind(comp).execute(&app.pool).await;
    assert!(bad_bal.is_err());
}
```

- [x] **Step 2: Run to verify tests fail**

Run: `cargo test --manifest-path apps/api/Cargo.toml --test schema_constraints`
Expected: FAIL — tables and constraints do not exist.

- [x] **Step 3: Write `0001_init.sql`, `0002_seed_defaults.sql`, `db.rs`, and `common/mod.rs` factories**

Author full SQL migration matching every constraint in Spec Section 6 (including indexes on `checkouts(member_id, status)`, `request_items(component_id)`, `stock_movements(component_id, created_at)`, `audit_logs(target, created_at)`, `cards_active_identifier_uidx`, `user_accounts(google_sub) WHERE google_sub IS NOT NULL`, `members(email) WHERE email IS NOT NULL`). Seed `app_settings` (`default_loan_days = '14'`, `kiosk_timeout_seconds = '120'`) in `0002_seed_defaults.sql`. Wire `init_pool` into `AppState` and `common/mod.rs`.

- [x] **Step 4: Run tests to verify migrations and constraints pass**

Run: `cargo test --manifest-path apps/api/Cargo.toml --test schema_constraints`
Expected: PASS — all constraint assertions pass against migrated PostgreSQL.

- [x] **Step 5: Commit**

```bash
git add apps/api/migrations apps/api/src/db.rs apps/api/src/lib.rs apps/api/tests
git commit -m "feat(db): SQLx schema, bucket invariants, open-consumable check and partial unique cards"
```

---

## Phase 1 — Authentication, Gmail SMTP, Passkeys & Onboarding

**Phase 1 Exit Gate:** Users can register with email+password (`EMAIL_VERIFY`), sign in with Gmail magic link, Google OAuth PKCE, or WebAuthn Passkeys, complete `/onboarding`, and be approved/rejected by an `ADMIN`; pre-enrolled verified emails auto-activate; unverified password signups cannot squat on Google OAuth; `create_admin` CLI bootstraps admins.

### Task 3: Redis Store, Gmail SMTP Mailer, CSRF Guard & `create_admin` CLI

**Files:**
- Create: `apps/api/src/cache.rs`, `apps/api/src/mailer.rs`, `apps/api/src/auth/mod.rs`, `apps/api/src/auth/password.rs`, `apps/api/src/auth/tokens.rs`, `apps/api/src/auth/csrf.rs`, `apps/api/src/bin/create_admin.rs`, `apps/api/tests/infra_auth.rs`
- Modify: `apps/api/src/lib.rs`, `apps/api/tests/common/mod.rs`

**Interfaces:**
- Consumes: `PgPool` (Task 2), `Config` (Task 1).
- Produces:
  - `RedisStore` in `apps/api/src/cache.rs`:
    - `put_user_session(token_hash, user_id, ttl_secs)`, `get_user_session(token_hash) -> Option<Uuid>`, `delete_user_session(token_hash, user_id)`, `revoke_all_user_sessions(user_id)`
    - `put_kiosk_session(token_hash, KioskSessionData, ttl_secs)`, `get_kiosk_session(token_hash) -> Option<KioskSessionData>`, `delete_kiosk_session(token_hash)`, `revoke_member_kiosk_sessions(member_id)`
    - `put_ephemeral_json(key, val, ttl_secs)`, `take_ephemeral_json<T>(key) -> Option<T>` (atomic `GETDEL` for single-use WebAuthn & OAuth state)
    - `check_rate_limit(bucket, key, limit, window_secs) -> Result<(), AppError>` (`429 RATE_LIMITED`)
    - `cache_get/set/del`
  - `Mailer` trait (`Arc<dyn Mailer>`) in `apps/api/src/mailer.rs`: `SmtpMailer` (via `lettre::AsyncSmtpTransport` configured for `smtp.gmail.com` TLS/STARTTLS using `SMTP_USER` + Gmail App Password `SMTP_PASS`) + `RecordingMailer` for tests + `ConsoleMailer` when `APP_ENV=development` and `SMTP_PASS` is empty
  - `hash_password(plain: &str) -> Result<String, AppError>` and `verify_password(plain: &str, hash: &str) -> bool` using `argon2id`
  - `generate_opaque_token() -> (String /* raw */, String /* sha256 hex */)`
  - `csrf_guard` middleware rejecting cookie-authenticated `POST|PATCH|PUT|DELETE` without `X-Requested-With` (`403 FORBIDDEN`)
  - `cargo run --bin create_admin` CLI creating or promoting an `ADMIN` with `email_verified = true`, `account_status = 'ACTIVE'` (no hardcoded default password).

- [x] **Step 1: Write the failing infrastructure tests**

```rust
// apps/api/tests/infra_auth.rs
#[tokio::test]
async fn redis_session_revocation_rate_limit_and_argon2_work() {
    let app = common::spawn_test_app().await;
    let uid = uuid::Uuid::new_v4();
    let (_, h1) = newtonbotics_api::auth::tokens::generate_opaque_token();
    let (_, h2) = newtonbotics_api::auth::tokens::generate_opaque_token();
    app.redis.put_user_session(&h1, uid, 3600).await.unwrap();
    app.redis.put_user_session(&h2, uid, 3600).await.unwrap();
    assert_eq!(app.redis.get_user_session(&h1).await.unwrap(), Some(uid));
    app.redis.revoke_all_user_sessions(uid).await.unwrap();
    assert_eq!(app.redis.get_user_session(&h1).await.unwrap(), None);
    assert_eq!(app.redis.get_user_session(&h2).await.unwrap(), None);

    for _ in 0..10 {
        app.redis.check_rate_limit("login", "a@b.com", 10, 900).await.unwrap();
    }
    let blocked = app.redis.check_rate_limit("login", "a@b.com", 10, 900).await;
    assert_eq!(blocked.unwrap_err().code, "RATE_LIMITED");
}
```

- [x] **Step 2: Run to verify tests fail**

Run: `cargo test --manifest-path apps/api/Cargo.toml --test infra_auth`
Expected: FAIL — `cache`, `mailer`, and `auth` modules do not exist.

- [x] **Step 3: Implement `cache.rs`, `mailer.rs`, `password.rs`, `tokens.rs`, `csrf.rs`, and `create_admin.rs`**

Use `argon2::Argon2::default()` (`Argon2id`) for passwords, `sha2::Sha256` for token hashing, `lettre` `AsyncSmtpTransport::<Tokio1Executor>::relay(&cfg.smtp_host)` (or `starttls_relay` on port 587) with `Credentials::new(cfg.smtp_user, cfg.smtp_pass)`, and `RecordingMailer` inside `spawn_test_app()` so tests inspect sent emails (`subject`, `to`, links).

- [x] **Step 4: Run tests to verify they pass**

Run: `cargo test --manifest-path apps/api/Cargo.toml --test infra_auth`
Expected: PASS — Redis multi-session revocation, rate limiting, and `argon2id` hashing green.

- [x] **Step 5: Commit**

```bash
git add apps/api/src apps/api/tests
git commit -m "feat(auth): Redis session/rate-limit store, Gmail SMTP mailer, argon2 and create_admin CLI"
```

### Task 4: Password Registration (`EMAIL_VERIFY`), Magic-Link Login, Reset & Auth UI

**Files:**
- Create: `apps/api/src/auth/sessions.rs`, `apps/api/src/routes/auth.rs`, `apps/api/tests/auth_password_magic.rs`, `apps/web/src/api.ts`, `apps/web/src/pages/auth/Login.tsx`, `apps/web/src/pages/auth/Register.tsx`, `apps/web/src/pages/auth/VerifyEmail.tsx`, `apps/web/src/pages/auth/MagicLink.tsx`, `apps/web/src/pages/auth/ResetPassword.tsx`
- Modify: `apps/api/src/lib.rs`, `apps/web/src/App.tsx`

**Interfaces:**
- Consumes: `RedisStore`, `Mailer`, `password`, `tokens`, `csrf_guard` (Task 3).
- Produces:
  - `AuthActor { pub user_id: Uuid, pub email: String, pub name: String, pub role: Role, pub account_status: AccountStatus, pub member_id: Option<Uuid> }` extracted by `require_auth` (`401 UNAUTHENTICATED` if missing/invalid) and `require_active_auth` (`403 ACCOUNT_PENDING | ACCOUNT_REJECTED | FORBIDDEN` unless `account_status == ACTIVE`)
  - Routes:
    - `POST /api/auth/register { email, password }` -> `201 { ok: true }` (creates `UNVERIFIED` row if email unused; sends 15-min `EMAIL_VERIFY` token via Gmail SMTP; never leaks whether verified email already exists)
    - `POST /api/auth/verify-email { token }` -> `200 { accountStatus, user }` + sets `nb_session` (if matching pre-enrolled `members.email`, auto-links `member_id` and sets `ACTIVE`; otherwise sets `ONBOARDING`)
    - `POST /api/auth/login { email, password }` -> `200 { user }` + `nb_session` (requires `email_verified = true` and status != `DISABLED`; rate-limited 10/15m)
    - `POST /api/auth/logout` -> revokes `nb_session` in Redis and clears cookie
    - `GET /api/auth/me` -> `{ user, member, passkeys }`
    - `POST /api/auth/magic-link { email }` -> `200 { ok: true }` (15-min `LOGIN` token via Gmail SMTP)
    - `POST /api/auth/magic-link/redeem { token }` -> `200 { user }` + `nb_session` (supersedes any `UNVERIFIED` signup on that email; creates/links pre-enrolled `members.email` as `ACTIVE` or creates `ONBOARDING`)
    - `POST /api/auth/forgot-password { email }` -> `200 { ok: true }` (15-min `PASSWORD_RESET` token)
    - `POST /api/auth/reset-password { token, newPassword }` -> `200 { ok: true }` (updates hash, consumes token, calls `revoke_all_user_sessions`)
    - `POST /api/auth/change-password { currentPassword?, newPassword }` -> updates hash (CSRF-protected)
  - `apiFetch<T>(path, init?)` in `apps/web/src/api.ts` sending `credentials: "include"` + `X-Requested-With: fetch` and throwing `ApiError(status, code, message)`.

- [x] **Step 1: Write failing tests for password verification, magic link, reset & rate limits**

```rust
// apps/api/tests/auth_password_magic.rs
#[tokio::test]
async fn password_register_requires_email_verify_before_login_or_preenrolled_link() {
    let app = common::spawn_test_app().await;
    app.seed_member("Ada", "NB-10", Some("ada@club.edu")).await;
    let reg = app.post("/api/auth/register", serde_json::json!({ "email": "ada@club.edu", "password": "correct horse battery staple" })).await;
    assert_eq!(reg.status(), 201);
    let login_before = app.post("/api/auth/login", serde_json::json!({ "email": "ada@club.edu", "password": "correct horse battery staple" })).await;
    assert_eq!(login_before.status(), 401);

    let token = app.last_email_token("/verify-email?token=").await;
    let verified = app.post("/api/auth/verify-email", serde_json::json!({ "token": token })).await;
    assert_eq!(verified.status(), 200);
    assert_eq!(verified.json()["user"]["accountStatus"], "ACTIVE");
    assert!(verified.json()["user"]["memberId"].is_string());
}

#[tokio::test]
async fn magic_link_auto_activates_preenrolled_member_and_reset_password_revokes_all_sessions() {
    let app = common::spawn_test_app().await;
    app.seed_member("Grace", "NB-11", Some("grace@club.edu")).await;
    app.post("/api/auth/magic-link", serde_json::json!({ "email": "grace@club.edu" })).await;
    let token = app.last_email_token("/auth/magic?token=").await;
    let redeemed = app.post("/api/auth/magic-link/redeem", serde_json::json!({ "token": token })).await;
    assert_eq!(redeemed.status(), 200);
    assert_eq!(redeemed.json()["user"]["accountStatus"], "ACTIVE");
    let cookie = redeemed.cookie("nb_session");

    app.post("/api/auth/forgot-password", serde_json::json!({ "email": "grace@club.edu" })).await;
    let rtok = app.last_email_token("/auth/reset-password?token=").await;
    let reset = app.post("/api/auth/reset-password", serde_json::json!({ "token": rtok, "newPassword": "new strong password 123" })).await;
    assert_eq!(reset.status(), 200);
    assert_eq!(app.get_with_cookie("/api/auth/me", &cookie).await.status(), 401);
}
```

- [x] **Step 2: Run to verify tests fail**

Run: `cargo test --manifest-path apps/api/Cargo.toml --test auth_password_magic`
Expected: FAIL — `/api/auth/*` routes do not exist.

- [x] **Step 3: Implement auth extractors, `/api/auth/*` endpoints, `api.ts`, and React auth pages**

Implement `require_auth` & `require_active_auth`, atomic single-use `UPDATE auth_tokens SET used_at = now() WHERE token_hash = $1 AND used_at IS NULL AND expires_at > now() RETURNING *` inside transactions, and clean React forms for login/register/verify/magic-link/reset-password.

- [x] **Step 4: Run tests and typecheck to verify they pass**

Run: `cargo test --manifest-path apps/api/Cargo.toml --test auth_password_magic && npm run typecheck`
Expected: PASS — all email verification, magic-link pre-enrolled matching, password reset session revocation, and CSRF checks pass.

- [x] **Step 5: Commit**

```bash
git add apps/api/src apps/api/tests apps/web/src
git commit -m "feat(auth): email verification, password login, magic links, password reset and auth pages"
```

### Task 5: Google OAuth 2.0 (PKCE), WebAuthn Passkeys & Profile Page (Review Focus #1)

**Files:**
- Create: `apps/api/src/auth/oauth.rs`, `apps/api/src/auth/passkey.rs`, `apps/api/tests/auth_oauth_passkey.rs`, `apps/web/src/pages/member/Profile.tsx`
- Modify: `apps/api/src/routes/auth.rs`, `apps/api/src/lib.rs`, `apps/web/src/pages/auth/Login.tsx`, `apps/web/src/App.tsx`

**Interfaces:**
- Consumes: `RedisStore`, `require_auth`, `require_active_auth` (Tasks 3–4).
- Produces:
  - `GoogleOAuthClient` trait (`exchange_and_verify_id_token(code, pkce_verifier, expected_nonce) -> Result<GoogleUserInfo { sub, email, email_verified, name }, AppError>`) with live OIDC implementation (`oauth2` + RS256 Google JWKS signature, issuer, audience, expiry, and nonce checks) and stubbable trait in `AppState` for tests
  - Routes:
    - `GET /api/auth/google/start` -> stores `{ pkce_verifier, nonce }` in Redis `oauth:<state>` (600 s), redirects to Google
    - `GET /api/auth/google/callback?code=&state=` -> verifies `email_verified`, deletes any `UNVERIFIED` row squatting on that email (**Review Focus #1**), matches `google_sub` or verified `email` or pre-enrolled `members.email`, else creates `ONBOARDING` user, sets `nb_session`, redirects to `/my` or `/onboarding`
    - `POST /api/auth/passkey/register/start` -> `require_auth`, stores `PasskeyRegistration` state in Redis `webauthn:<ceremony_id>` (300 s), returns `CreationChallengeResponse`
    - `POST /api/auth/passkey/register/finish { ceremonyId, credential, label }` -> verifies via `webauthn-rs`, inserts into `passkey_credentials`
    - `POST /api/auth/passkey/login/start { email? }` -> discovers allowed credentials (or resident keys), stores `PasskeyAuthentication` in Redis `webauthn:<ceremony_id>`
    - `POST /api/auth/passkey/login/finish { ceremonyId, credential }` -> verifies signature & updates `counter`/`last_used_at`, issues `nb_session`
    - `PATCH /api/auth/passkey/:id { label }` -> `require_auth`, renames own passkey.
    - `DELETE /api/auth/passkey/:id` -> `require_auth`, removes own passkey.

- [x] **Step 1: Write failing tests (including Review Focus #1 anti-squatting)**

```rust
// apps/api/tests/auth_oauth_passkey.rs
#[tokio::test]
async fn unverified_password_signup_cannot_block_or_hijack_google_oauth() {
    let app = common::spawn_test_app().await;
    app.seed_member("Ada", "NB-20", Some("ada@club.edu")).await;
    // Attacker squats with unverified password signup
    app.post("/api/auth/register", serde_json::json!({ "email": "ada@club.edu", "password": "attacker-password" })).await;

    // Real Ada logs in via Google OAuth
    app.stub_google_user("google-sub-ada", "ada@club.edu", true, "Ada Lovelace").await;
    let res = app.complete_google_oauth().await;
    assert_eq!(res.status(), 302);
    let me = app.get_with_jar("/api/auth/me").await;
    assert_eq!(me.json()["user"]["accountStatus"], "ACTIVE");
    assert_eq!(me.json()["member"]["studentId"], "NB-20");

    // Attacker's unverified password cannot sign in
    let bad = app.post("/api/auth/login", serde_json::json!({ "email": "ada@club.edu", "password": "attacker-password" })).await;
    assert_eq!(bad.status(), 401);
}

#[tokio::test]
async fn passkey_register_login_and_delete_ceremony() {
    let app = common::spawn_test_app().await;
    // Use webauthn-authenticator-rs SoftPasskey to register, authenticate, rename, and delete
    // through the HTTP routes; assert login issues an nb_session accepted by /api/auth/me.
}
```

- [x] **Step 2: Run to verify tests fail**

Run: `cargo test --manifest-path apps/api/Cargo.toml --test auth_oauth_passkey`
Expected: FAIL — OAuth and Passkey routes missing.

- [x] **Step 3: Implement `oauth.rs`, `passkey.rs`, `Profile.tsx` (`@simplewebauthn/browser`), and Google/Passkey buttons on `Login.tsx`**

Derive `rp_id` and `rp_origin` from `Config.app_base_url`. Verify Google ID token signature and claims, then require `email_verified == true` before linking. Keep OAuth and WebAuthn state single-use in Redis. Restrict passkey rename and delete to the account owner. The profile page supports passkey add, rename, delete, and password change.

- [x] **Step 4: Run tests and typecheck to verify they pass**

Run: `cargo test --manifest-path apps/api/Cargo.toml --test auth_oauth_passkey && npm run typecheck`
Expected: PASS — anti-squatting and WebAuthn ceremonies green.

- [x] **Step 5: Commit**

```bash
git add apps/api/src apps/api/tests apps/web/src
git commit -m "feat(auth): Google OAuth PKCE, WebAuthn passkeys and member profile"
```

### Task 6: First-Time Onboarding & Admin Signup Approval Queue

**Files:**
- Create: `apps/api/src/routes/onboarding.rs`, `apps/api/src/routes/admin_signups.rs`, `apps/api/tests/onboarding_approval.rs`, `apps/web/src/pages/auth/Onboarding.tsx`, `apps/web/src/pages/auth/PendingApproval.tsx`
- Modify: `apps/api/src/lib.rs`, `apps/web/src/App.tsx`

**Interfaces:**
- Consumes: `require_auth`, `require_role(Role::Admin)`, `Mailer`, and the `audit_logs` table (Tasks 2–4 and shared RBAC helper).
- Produces:
  - `POST /api/onboarding { name, studentId }` (`require_auth`, permitted when `account_status` is `ONBOARDING` or `REJECTED`): sets `pending_name`, `pending_student_id`, clears `rejection_reason`, transitions to `PENDING_APPROVAL` — **never** auto-links to existing `members`
  - `GET /api/admin/signups?status=PENDING_APPROVAL` (`ADMIN` only): returns pending signups plus `conflictingMember` if `pending_student_id` matches an existing `members.student_id`
  - `POST /api/admin/signups/:id/approve { mode: "create_new" | "link_existing", existingMemberId?, cardIdentifier? }`: atomically creates or links `Member(ACTIVE)`, sets `user_accounts.account_status = 'ACTIVE'`, links optional `Card(ACTIVE)`, writes `AuditLog`, sends Gmail approval email
  - `POST /api/admin/signups/:id/reject { reason }`: sets `REJECTED` + `rejection_reason`, sends Gmail rejection email, writes `AuditLog`
  - `Onboarding.tsx` (with optional Passkey setup step) and `PendingApproval.tsx` (shows rejection reason + "Edit & Resubmit" link to `/onboarding` when `REJECTED`).

- [x] **Step 1: Write the failing onboarding & approval tests**

```rust
// apps/api/tests/onboarding_approval.rs
#[tokio::test]
async fn onboarding_reject_resubmit_and_approve_as_new_member_with_card() {
    let app = common::spawn_test_app().await;
    let user_cookie = app.oauth_login_new_user("sub1", "new@club.edu", "New User").await;
    let blocked = app.post_with_cookie("/api/auth/change-password", serde_json::json!({ "newPassword": "first password 123" }), Some(&user_cookie)).await;
    assert_eq!(blocked.status(), 403);

    // Submit onboarding with a typo in studentId
    let ob = app.post_with_cookie("/api/onboarding", serde_json::json!({ "name": "New User", "studentId": "TYPO-1" }), Some(&user_cookie)).await;
    assert_eq!(ob.status(), 200);
    assert_eq!(ob.json()["accountStatus"], "PENDING_APPROVAL");

    let admin_cookie = app.login_seeded_admin().await;
    let signups = app.get_with_cookie("/api/admin/signups?status=PENDING_APPROVAL", &admin_cookie).await.json();
    let uid = signups["signups"][0]["id"].as_str().unwrap();

    // Reject with reason
    app.post_with_cookie(&format!("/api/admin/signups/{uid}/reject"), serde_json::json!({ "reason": "Wrong student ID" }), Some(&admin_cookie)).await;
    assert_eq!(app.get_with_cookie("/api/auth/me", &user_cookie).await.json()["user"]["accountStatus"], "REJECTED");

    // Resubmit fixed studentId -> PENDING_APPROVAL -> Admin approves as new member + card
    app.post_with_cookie("/api/onboarding", serde_json::json!({ "name": "New User", "studentId": "NB-55" }), Some(&user_cookie)).await;
    let approve = app.post_with_cookie(&format!("/api/admin/signups/{uid}/approve"), serde_json::json!({ "mode": "create_new", "cardIdentifier": "04FFAA11" }), Some(&admin_cookie)).await;
    assert_eq!(approve.status(), 200);
    let access = app.post_with_cookie("/api/auth/change-password", serde_json::json!({ "newPassword": "first password 123" }), Some(&user_cookie)).await;
    assert_eq!(access.status(), 200);
}
```

- [x] **Step 2: Run to verify tests fail**

Run: `cargo test --manifest-path apps/api/Cargo.toml --test onboarding_approval`
Expected: FAIL — onboarding and signup approval routes missing.

- [x] **Step 3: Implement onboarding, admin approval/rejection routes, and `Onboarding.tsx` / `PendingApproval.tsx`**

Trim student IDs before storage, compare the canonical pending ID to existing members, and never link a member from a user-submitted ID. Check `existing_member_id` is active and not already linked to another `user_accounts.member_id` (`409 STATE_CONFLICT` if linked). Enforce `ADMIN` role on `/api/admin/signups*` with the same `require_role(Role::Admin)` extractor as Task 7.

- [x] **Step 4: Run tests and typecheck to verify they pass**

Run: `cargo test --manifest-path apps/api/Cargo.toml --test onboarding_approval && npm run typecheck`
Expected: PASS — onboarding block, reject-resubmit, approval with card link, and approval email verified.

- [x] **Step 5: Commit**

```bash
git add apps/api/src apps/api/tests apps/web/src
git commit -m "feat(onboarding): first-time signup onboarding and admin approval queue"
```

---

## Phase 2 — Inventory Core, Photos, CSV Exports & Admin UI

**Phase 2 Exit Gate:** `ADMIN` manages categories, components, stock movements, uploaded component photos, formula-safe CSV exports, settings, and `ADMIN`/`USER` accounts; `USER` and `MEMBER` are denied `403` on all admin endpoints; admin sidebar supports keyboard navigation and persisted light/dark themes.

### Task 7: RBAC, Idempotency Service & Transactional Inventory Management

**Files:**
- Modify: `apps/api/src/auth/rbac.rs`
- Create: `apps/api/src/services/mod.rs`, `apps/api/src/services/idempotency.rs`, `apps/api/src/services/inventory.rs`, `apps/api/src/routes/admin_inventory.rs`, `apps/api/tests/inventory_service.rs`
- Modify: `apps/api/src/lib.rs`, `apps/api/src/routes/admin_signups.rs`

**Interfaces:**
- Consumes: `PgPool`, `RedisStore`, `require_active_auth` (Tasks 2–4).
- Produces:
  - `require_role(allowed: Role)` middleware (`USER` and `MEMBER` return `403 FORBIDDEN` on `Role::Admin` routes)
  - `idempotency::replay` and `idempotency::store`, called inside the domain transaction under a PostgreSQL advisory transaction lock (SHA-256 payload match replays stored status/JSON; mismatch returns `409 IDEMPOTENCY_CONFLICT`)
  - `StockAdjustmentInput` is a tagged enum: `Receive { component_id, quantity, reason, idempotency_key }`; `Reclassify { component_id, from_bucket, to_bucket, quantity, reason, idempotency_key }`; `CountCorrection { component_id, bucket, signed_delta, reason, idempotency_key }`. `from_bucket`/`to_bucket`/`bucket` are limited to `available | damaged | other_unavailable`; none can mutate `borrowed`.
  - `receive_stock(tx, component_id, qty, reason, actor_id) -> Result<InventoryBalance, AppError>`
  - `adjust_stock(tx, input: &StockAdjustmentInput, actor_id) -> Result<InventoryBalance, AppError>`
  - Routes: `GET/POST/PATCH /api/admin/categories`, `GET/POST/PATCH /api/admin/components`, `POST /api/admin/stock-adjustments` (invalidates `cache:catalog` & `cache:admin:overview` after commit).

- [x] **Step 1: Write the failing RBAC, idempotency & inventory tests**

```rust
// apps/api/tests/inventory_service.rs
#[tokio::test]
async fn user_role_is_denied_admin_routes_and_receive_adjust_preserve_history_and_invariants() {
    let app = common::spawn_test_app().await;
    let user_cookie = app.login_user_with_role("USER").await;
    assert_eq!(app.get_with_cookie("/api/admin/components", &user_cookie).await.status(), 403);

    let admin_cookie = app.login_seeded_admin().await;
    let cat = app.seed_category("Sensors").await;
    let comp = app.seed_component(cat, "LiDAR", "RETURNABLE", "OPEN", 2, None).await;

    let r1 = app.post_with_cookie("/api/admin/stock-adjustments", serde_json::json!({
        "componentId": comp, "mode": "RECEIVE", "quantity": 10, "reason": "Initial delivery", "idempotencyKey": "rec-1"
    }), Some(&admin_cookie)).await;
    assert_eq!(r1.status(), 200);
    assert_eq!(r1.json()["available"], 10);

    let a1 = app.post_with_cookie("/api/admin/stock-adjustments", serde_json::json!({
        "componentId": comp, "mode": "RECLASSIFY", "fromBucket": "available", "toBucket": "damaged", "quantity": 2, "reason": "Damaged in transit", "idempotencyKey": "adj-1"
    }), Some(&admin_cookie)).await;
    assert_eq!(a1.json()["available"], 8);
    assert_eq!(a1.json()["damaged"], 2);
    assert_eq!(a1.json()["owned"], 10);

    // Negative balance rejected; idempotency replay vs mismatch
    let neg = app.post_with_cookie("/api/admin/stock-adjustments", serde_json::json!({
        "componentId": comp, "mode": "COUNT_CORRECTION", "bucket": "available", "signedDelta": -99, "reason": "Bad", "idempotencyKey": "adj-neg"
    }), Some(&admin_cookie)).await;
    assert_eq!(neg.status(), 409);
    assert_eq!(neg.json()["error"]["code"], "STOCK_CONFLICT");

    let replay = app.post_with_cookie("/api/admin/stock-adjustments", serde_json::json!({
        "componentId": comp, "mode": "RECLASSIFY", "fromBucket": "available", "toBucket": "damaged", "quantity": 2, "reason": "Damaged in transit", "idempotencyKey": "adj-1"
    }), Some(&admin_cookie)).await;
    assert_eq!(replay.status(), 200);
    assert_eq!(replay.json()["available"], 8);

    let conflict = app.post_with_cookie("/api/admin/stock-adjustments", serde_json::json!({
        "componentId": comp, "mode": "RECLASSIFY", "fromBucket": "available", "toBucket": "damaged", "quantity": 3, "reason": "Tampered", "idempotencyKey": "adj-1"
    }), Some(&admin_cookie)).await;
    assert_eq!(conflict.status(), 409);
    assert_eq!(conflict.json()["error"]["code"], "IDEMPOTENCY_CONFLICT");
}
```

- [x] **Step 2: Run to verify tests fail**

Run: `cargo test --manifest-path apps/api/Cargo.toml --test inventory_service`
Expected: FAIL — RBAC, idempotency, and inventory services missing.

- [x] **Step 3: Implement RBAC, idempotency, inventory services, and admin inventory routes**

Validate `tracking_mode == CONSUMABLE => storage_type == OPEN && consumption_threshold > 0` (`400` otherwise). `RECEIVE` increments available and owned; `RECLASSIFY` changes only its source and destination buckets; `COUNT_CORRECTION` changes the selected bucket and owned by the same signed delta. Lock `inventory_balances` via sorted `SELECT ... FOR UPDATE`, check all nonnegative and sum constraints before updating, write exactly one stock movement plus audit entry, and delete Redis read-cache keys upon commit. Use `RECEIVE`, `RECLASSIFY`, and `COUNT_CORRECTION` movement types respectively.

For component lifecycle, inactive categories/components are excluded from catalog and rejected by checkout/request/consumption writes. Block deactivation while any outstanding loan or pending locked request/return references the component; preserve all historical references and labels.

- [x] **Step 4: Run tests to verify they pass**

Run: `cargo test --manifest-path apps/api/Cargo.toml --test inventory_service`
Expected: PASS — RBAC, idempotency replay/conflict, and balance math pass.

- [x] **Step 5: Commit**

```bash
git add apps/api/src apps/api/tests
git commit -m "feat(inventory): RBAC middleware, idempotency, component CRUD and transactional adjustments"
```

### Task 8: Component Photo Uploads & Formula-Safe CSV Exports (Review Focus #5)

**Files:**
- Create: `apps/api/src/services/images.rs`, `apps/api/src/services/csv_export.rs`, `apps/api/tests/images_and_csv.rs`
- Create: `apps/api/tests/fixtures/one-pixel.png`, `one-pixel.jpg`, `one-pixel.webp`
- Modify: `apps/api/src/lib.rs`, `apps/api/src/routes/mod.rs`
- Create: `apps/api/src/routes/media_exports.rs`

**Interfaces:**
- Consumes: `PgPool`, `require_role(Role::Admin)`, `require_active_auth` (Tasks 2–7).
- Produces:
  - `validate_and_store_image(pool, component_id, bytes: &[u8]) -> Result<ImageMeta { sha256, mime_type }, AppError>` (magic-byte sniffing for `PNG`, `JPEG`, `WebP`; max `2 * 1024 * 1024` bytes; `400` on invalid format, `413` on oversize)
  - Routes: `POST /api/admin/components/:id/image`, `DELETE /api/admin/components/:id/image`, `GET /api/components/:id/image` (sets `Content-Type`, `ETag`, `Cache-Control: private, max-age=300`, `X-Content-Type-Options: nosniff`; `404` when no photo uploaded)
  - `sanitize_csv_cell(s: &str) -> String` prefixing leading `=`, `+`, `-`, `@`, `\t`, `\r` with `'`
  - Routes: `GET /api/admin/export/inventory.csv`, `GET /api/admin/export/transactions.csv`, `GET /api/admin/export/overdue.csv` (`Content-Type: text/csv; charset=utf-8`, `Content-Disposition: attachment`).

- [x] **Step 1: Write failing tests for Review Focus #5 (magic bytes, size cap, CSV injection)**

```rust
// apps/api/tests/images_and_csv.rs
#[tokio::test]
async fn rejects_spoofed_svg_or_oversized_upload_and_serves_valid_png_with_nosniff() {
    let app = common::spawn_test_app().await;
    let admin = app.login_seeded_admin().await;
    let cat = app.seed_category("Actuators").await;
    let comp = app.seed_component(cat, "Servo", "RETURNABLE", "LOCKED", 1, None).await;

    // SVG disguised as image/png -> 400
    let spoof = app.upload_image(&format!("/api/admin/components/{comp}/image"), &admin, "image/png", b"<svg onload=alert(1)/>").await;
    assert_eq!(spoof.status(), 400);

    // > 2 MB payload -> exact documented 413 response
    let big = vec![0u8; 2 * 1024 * 1024 + 10];
    let over = app.upload_image(&format!("/api/admin/components/{comp}/image"), &admin, "image/png", &big).await;
    assert_eq!(over.status(), 413);

    // Complete known-valid 1x1 PNG fixture; a truncated signature must be rejected.
    let truncated = [0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00];
    assert_eq!(app.upload_image(&format!("/api/admin/components/{comp}/image"), &admin, "image/png", &truncated).await.status(), 400);
    let png = include_bytes!("fixtures/one-pixel.png");
    let ok = app.upload_image(&format!("/api/admin/components/{comp}/image"), &admin, "image/png", &png).await;
    assert_eq!(ok.status(), 200);

    let fetched = app.get_with_cookie(&format!("/api/components/{comp}/image"), &admin).await;
    assert_eq!(fetched.status(), 200);
    assert_eq!(fetched.header("x-content-type-options"), Some("nosniff"));
    assert_eq!(fetched.header("content-type"), Some("image/png"));
}

#[tokio::test]
async fn inventory_csv_export_neutralizes_formula_injection() {
    let app = common::spawn_test_app().await;
    let admin = app.login_seeded_admin().await;
    let cat = app.seed_category("Misc").await;
    app.seed_component(cat, "=CMD|'/C calc'!A0", "RETURNABLE", "OPEN", 1, None).await;
    let csv_res = app.get_with_cookie("/api/admin/export/inventory.csv", &admin).await;
    assert_eq!(csv_res.status(), 200);
    let body = csv_res.text();
    assert!(body.contains("'=CMD|'/C calc'!A0"));
}
```

- [x] **Step 2: Run to verify tests fail**

Run: `cargo test --manifest-path apps/api/Cargo.toml --test images_and_csv`
Expected: FAIL — image upload and CSV endpoints missing.

- [x] **Step 3: Implement `images.rs`, `csv_export.rs`, and wire routes**

Use `axum::extract::DefaultBodyLimit::max(2 * 1024 * 1024 + 64 * 1024)` on the upload route, verify supported file structure (not just the first signature bytes), upsert into `component_images`, and implement `csv::Writer` over sanitized text fields. Preserve numeric CSV columns as numeric cells; formula-escape text cells while still neutralizing formula-like strings beginning with `=`, `+`, `-`, `@`, tab, or carriage return.

- [x] **Step 4: Run tests to verify they pass**

Run: `cargo test --manifest-path apps/api/Cargo.toml --test images_and_csv`
Expected: PASS — spoofed SVG rejected, valid PNG served with `nosniff`, formula cells escaped.

- [x] **Step 5: Commit**

```bash
git add apps/api/src apps/api/tests
git commit -m "feat(media,export): magic-byte validated Postgres component photos and formula-safe CSV exports"
```

### Task 9: Admin Dashboard Overview, Settings, Users & Dual-Theme Layout UI

**Files:**
- Create: `apps/api/src/routes/admin_dashboard.rs`, `apps/api/tests/admin_dashboard.rs`, `apps/web/src/theme.css`, `apps/web/src/components/ThemeToggle.tsx`, `apps/web/src/components/LogoMark.tsx`, `apps/web/src/layouts/AdminLayout.tsx`, `apps/web/src/pages/admin/Overview.tsx`, `apps/web/src/pages/admin/Inventory.tsx`, `apps/web/src/pages/admin/Settings.tsx`, `apps/web/src/pages/auth/InviteAccept.tsx`, `apps/web/tests/theme_layout.test.tsx`
- Modify: `apps/api/src/lib.rs`, `apps/api/src/routes/auth.rs`, `apps/web/src/App.tsx`

**Interfaces:**
- Consumes: `require_role(Role::Admin)`, `RedisStore`, `Mailer`, `inventory` & `images` (Tasks 3–8).
- Produces:
  - `GET /api/admin/overview` -> `{ totals: { available, borrowed, damaged }, lowStock: [...], pendingSignups, pendingRequests, pendingReturns, overdueCount, unresolvedIssues, recentActivity: [...] }` (30 s Redis cache `cache:admin:overview`)
  - `GET/PATCH /api/admin/settings` (`defaultLoanDays` 1..=365, `kioskTimeoutSeconds` 30..=600)
  - `GET/POST /api/admin/users`, `PATCH /api/admin/users/:id`, `POST /api/admin/users/:id/invite/resend`, `POST /api/admin/users/:id/invite/cancel` (create `INVITED` `ADMIN` or `USER`, change role/disable, resend/cancel unused invite)
  - `POST /api/auth/invite/redeem { token, newPassword }` (24-hour, account-bound, single-use `INVITE` token; consumes it and atomically sets email verified, Argon2id password, `ACTIVE`, and `nb_session`). Resending invalidates prior unused tokens; cancelled/used/expired tokens return `400 INVALID_TOKEN`; rate limit redemption.
  - `POST /api/admin/test-email { to }` (sends test email via `Mailer`, logs `AuditLog`)
  - Dual-theme CSS tokens (`theme.css`), `ThemeToggle`, `AdminLayout` sidebar (`Overview`, `Inventory`, `Members`, `Requests`, `Returns`, `Overdue`, `Reports`, `Transactions`, `Reconciliation`, `Settings`), `Overview.tsx`, `Inventory.tsx` (CRUD + image upload + receive/adjust + consumable estimate badge + CSV download), `Settings.tsx`.

- [x] **Step 1: Write failing backend overview/settings tests & frontend theme/keyboard tests**

```rust
// apps/api/tests/admin_dashboard.rs
#[tokio::test]
async fn settings_and_invite_lifecycle_validates_and_activates_only_the_invited_account() {
    let app = common::spawn_test_app().await;
    let admin = app.login_seeded_admin().await;
    let cat = app.seed_category("MCU").await;
    app.seed_component(cat, "ESP32", "RETURNABLE", "OPEN", 5, None).await; // available=0 <= 5 -> lowStock

    let ov = app.get_with_cookie("/api/admin/overview", &admin).await;
    assert_eq!(ov.status(), 200);
    assert_eq!(ov.json()["lowStock"].as_array().unwrap().len(), 1);

    let bad_set = app.patch_with_cookie("/api/admin/settings", &admin, serde_json::json!({ "defaultLoanDays": 0 })).await;
    assert_eq!(bad_set.status(), 400);

    let invite = app.post_with_cookie("/api/admin/users", &admin, serde_json::json!({ "email": "core@club.edu", "name": "Core", "role": "USER" })).await;
    assert_eq!(invite.status(), 201);
    let token = app.last_email_token_for("core@club.edu", "/invite?token=").await;
    let before = app.login_user_with_password("core@club.edu", "unused").await;
    assert_eq!(before.status(), 401);
    let redeemed = app.post("/api/auth/invite/redeem", serde_json::json!({ "token": token, "newPassword": "long secure password 123" })).await;
    assert_eq!(redeemed.status(), 200);
    assert_eq!(redeemed.json()["user"]["accountStatus"], "ACTIVE");
    assert_eq!(redeemed.json()["user"]["role"], "USER");
    assert_eq!(app.post("/api/auth/invite/redeem", serde_json::json!({ "token": token, "newPassword": "replay password 456" })).await.status(), 400);
}
```

```tsx
// apps/web/tests/theme_layout.test.tsx
import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { MemoryRouter } from "react-router-dom";
import { AdminLayout } from "../src/layouts/AdminLayout";

it("persists theme toggle and renders keyboard-accessible sidebar links", async () => {
  localStorage.clear();
  render(<MemoryRouter><AdminLayout><div>content</div></AdminLayout></MemoryRouter>);
  await userEvent.click(screen.getByRole("button", { name: /theme/i }));
  expect(document.documentElement.dataset.theme).toBe("dark");
  expect(localStorage.getItem("nb-theme")).toBe("dark");
  const links = screen.getAllByRole("link");
  expect(links.length).toBeGreaterThanOrEqual(8);
  links.forEach((link) => expect(link).toHaveAccessibleName());
});
```

- [x] **Step 2: Run to verify tests fail**

Run: `cargo test --manifest-path apps/api/Cargo.toml --test admin_dashboard && npm test --workspace apps/web`
Expected: FAIL — dashboard routes and UI components missing.

- [x] **Step 3: Implement overview/settings endpoints and their pages**

Implement overview/settings endpoints, `Overview.tsx`, and `Settings.tsx`; keep the contract tests green.

- [x] **Step 4: Implement the shared admin shell and theme**

Implement `theme.css`, `ThemeToggle`, `AdminLayout`, keyboard-operable sidebar, and `Inventory.tsx`. Use calm high-contrast slate surfaces, teal accent, amber warning, red conflict tokens in both themes, a 2 px `:focus-visible` ring, robotics SVG accent, and logo slot. Keep sidebar links pointed at pages delivered by later tasks.

- [x] **Step 5: Implement and verify the invitation lifecycle**

Create `INVITED` accounts and 24-hour `INVITE` token hashes in one transaction; email only after commit. Redeem the token once to set the password, mark email verified, activate the account, and issue a session. Add `/auth/invite` with a password form and clear expired-link state. Test wrong-email binding, used/expired/cancelled token, resend invalidation, rate limiting, and that password, Google, magic-link, and passkey login cannot activate an invite or access admin routes before token redemption.

- [x] **Step 6: Verify the dashboard, invite, and theme deliverables**

Run: `cargo test --manifest-path apps/api/Cargo.toml --test admin_dashboard && npm test --workspace apps/web && npm run typecheck`
Expected: PASS — settings validation, full invite lifecycle, overview counts, theme persistence, and accessible sidebar.

- [x] **Step 7: Commit**

```bash
git add apps/api/src apps/api/tests apps/web/src apps/web/tests
git commit -m "feat(admin): overview, settings, user invites, dual theme and admin dashboard UI"
```

---

## Phase 3 — Members, Kiosk Authorization & Lab-PC Isolation

**Phase 3 Exit Gate:** Admins manage members, link/replace cards, approve pending signups, and safely deactivate members; an admin can authorize the lab PC browser (`nb_kiosk_device`) and walk-up taps (`mode: "card" | "studentId"`) start 120 s auto-clearing sessions while immediately revoking any lingering `nb_session`.

### Task 10: Member Management, Card Lifecycle & Safe Deactivation

**Files:**
- Create: `apps/api/src/services/members.rs`, `apps/api/src/routes/admin_members.rs`, `apps/api/tests/members.rs`, `apps/web/src/pages/admin/Members.tsx`
- Modify: `apps/api/src/lib.rs`, `apps/web/src/App.tsx`

**Interfaces:**
- Consumes: `PgPool`, `RedisStore`, `require_role(Role::Admin)` (Tasks 2–7).
- Produces:
  - `create_member(tx, name, student_id, email?, actor)` -> trims student ID, canonicalizes email to lowercase/trimmed, returns `409 STATE_CONFLICT` on duplicate canonical `student_id` or `email`
  - `normalize_card_identifier(raw) -> Result<String, AppError>` -> trims, removes whitespace/colons/control bytes, converts ASCII letters to uppercase, rejects empty or over 128 characters; used at enrollment, replacement, and kiosk lookup
  - `link_card(tx, member_id, identifier, actor)` -> normalizes identifier and returns `409 STATE_CONFLICT` if another `ACTIVE` card uses it
  - `replace_card(tx, card_id, new_identifier, actor)` -> marks old `REPLACED`, inserts new `ACTIVE` atomically
  - `deactivate_member(pool, redis, member_id, actor)` -> rejects `409 STATE_CONFLICT` if the member has an open checkout with outstanding quantity or any pending locked return; otherwise sets `members.status = INACTIVE`, revokes active cards, cancels pending locked requests, disables linked `user_accounts`, revokes Redis personal/kiosk sessions, and writes `AuditLog`
  - Routes: `GET/POST/PATCH /api/admin/members`, `POST /api/admin/members/:id/cards`, `POST /api/admin/cards/:id/replace`, `POST /api/admin/members/:id/deactivate`
  - `Members.tsx`: enrolled members list, create/edit modal, card link/replace form, member history drawer, and integrated Pending Signups queue from Task 6.

- [x] **Step 1: Write the failing member & deactivation tests**

```rust
// apps/api/tests/members.rs
#[tokio::test]
async fn card_replace_and_deactivation_blocked_by_open_loans() {
    let app = common::spawn_test_app().await;
    let admin = app.login_seeded_admin().await;
    let m = app.seed_member("Maya", "NB-30", Some("maya@club.edu")).await;
    let user_cookie = app.login_member_via_magic_link("maya@club.edu").await;

    let card = app.post_with_cookie(&format!("/api/admin/members/{m}/cards"), &admin, serde_json::json!({ "identifier": "04112233" })).await.json();
    let cid = card["id"].as_str().unwrap();
    app.post_with_cookie(&format!("/api/admin/cards/{cid}/replace"), &admin, serde_json::json!({ "identifier": "04998877" })).await;

    // Seed OPEN checkout -> deactivate must fail 409
    let cat = app.seed_category("Motors").await;
    let comp = app.seed_component(cat, "BLDC", "RETURNABLE", "OPEN", 1, None).await;
    let chk = app.seed_checkout(m, comp, 1).await;
    let blocked = app.post_with_cookie(&format!("/api/admin/members/{m}/deactivate"), &admin, serde_json::json!({})).await;
    assert_eq!(blocked.status(), 409);

    // A pending locked return remains unsettled, so deactivation stays blocked.
    let locked = app.seed_component_with_stock(cat, "Camera", "RETURNABLE", "LOCKED", 1, None, 1).await;
    let locked_chk = app.seed_checkout(m, locked, 1).await;
    let locked_item = app.first_checkout_item(locked_chk).await;
    let kjar = app.authorized_kiosk_session_for(m).await;
    let pending = app.post_with_jar_instance(&kjar, "/api/returns/locked", serde_json::json!({
        "lines": [{ "checkoutItemId": locked_item, "workingQuantity": 1, "damagedQuantity": 0 }], "idempotencyKey": "deact-pending-return"
    })).await;
    assert_eq!(pending.status(), 201);
    assert_eq!(app.post_with_cookie(&format!("/api/admin/members/{m}/deactivate"), &admin, serde_json::json!({})).await.status(), 409);

    // Close loan -> deactivate succeeds, disables account, revokes Redis session
    sqlx::query("UPDATE checkouts SET status = 'CLOSED', closed_at = now() WHERE id = $1").bind(chk).execute(&app.pool).await.unwrap();
    sqlx::query("UPDATE checkout_items SET returned_working_quantity = 1 WHERE checkout_id = $1").bind(chk).execute(&app.pool).await.unwrap();
    let ok = app.post_with_cookie(&format!("/api/admin/members/{m}/deactivate"), &admin, serde_json::json!({})).await;
    assert_eq!(ok.status(), 200);
    assert_eq!(app.get_with_cookie("/api/auth/me", &user_cookie).await.status(), 401);
}
```

- [x] **Step 2: Run to verify tests fail**

Run: `cargo test --manifest-path apps/api/Cargo.toml --test members`
Expected: FAIL — member endpoints missing.

- [x] **Step 3: Implement `services/members.rs`, `routes/admin_members.rs`, and `Members.tsx`**

Use the shared backend card canonicalizer for enrollment, linking, and replacement. Task 11 applies it during kiosk lookup and tests that equivalent card strings resolve identically while inactive members and replaced cards cannot identify. Commit deactivation to PostgreSQL, then revoke Redis sessions; until revocation succeeds, auth middleware must reject `DISABLED` accounts from PostgreSQL and retry revocation so a Redis outage cannot preserve access.

- [x] **Step 4: Run tests and typecheck to verify they pass**

Run: `cargo test --manifest-path apps/api/Cargo.toml --test members && npm run typecheck`
Expected: PASS — card replacement, open-loan deactivation guard, and Redis session revocation green.

- [x] **Step 5: Commit**

```bash
git add apps/api/src apps/api/tests apps/web/src
git commit -m "feat(members): enrollment, card replacement, pending signup UI and safe deactivation"
```

### Task 11: Kiosk Device Authorization & Walk-Up Isolation (Review Focus #2)

**Files:**
- Create: `apps/api/src/auth/kiosk.rs`, `apps/api/src/routes/kiosk.rs`, `apps/api/src/routes/admin_kiosk.rs`, `apps/api/tests/kiosk.rs`, `apps/web/src/pages/kiosk/KioskWelcome.tsx`, `apps/web/src/pages/kiosk/KioskHome.tsx`, `apps/web/tests/kiosk_timeout.test.tsx`
- Modify: `apps/api/src/lib.rs`, `apps/web/src/layouts/AdminLayout.tsx`, `apps/web/src/pages/admin/Settings.tsx`, `apps/web/src/App.tsx`

**Interfaces:**
- Consumes: `PgPool`, `RedisStore`, `require_role(Role::Admin)` (Tasks 2–7).
- Produces:
  - `KioskDeviceActor { pub device_id: Uuid, pub label: String }` via `require_kiosk_device` checking HTTP-only `nb_kiosk_device` cookie against `kiosk_devices` where `revoked_at IS NULL` (`403 KIOSK_REQUIRED` otherwise)
  - `PhysicalCustodyActor { pub member_id: Uuid, pub name: String, pub student_id: String, pub device_id: Uuid, pub via_kiosk_tap: bool }` via `require_physical_custody_actor` (requires valid `nb_kiosk_device`; prefers `nb_kiosk` Redis session, falling back to `ACTIVE` `nb_session` linked to an `ACTIVE` `member_id` on that authorized device)
  - Routes:
    - `GET/POST/DELETE /api/admin/kiosk-devices` (`ADMIN` only; `POST` sets `nb_kiosk_device` cookie)
    - `GET /api/kiosk/status` -> `{ authorized: bool, deviceLabel?: string }`
    - `POST /api/kiosk/identify { identifier, mode: "card" | "studentId" }` -> requires `nb_kiosk_device`, canonicalizes card identifiers with `normalize_card_identifier` and trims student IDs before lookup, **revokes any existing `nb_session` cookie + Redis entry first (Review Focus #2)**, sets 120 s sliding `nb_kiosk` in Redis
    - `POST /api/kiosk/session/end` -> revokes `nb_kiosk` AND any `nb_session`
    - `POST /api/kiosk/simulate-tap` -> registered **only** when `config.app_env != "production"`
  - Web: `KioskWelcome.tsx` (revokes `nb_session` on mount if present, card-tap listener + manual student-ID fallback + dev-only simulate button), `KioskHome.tsx` (configurable inactivity timer calling `/api/kiosk/session/end` and clearing rendered member state), "Return to Kiosk" button in `AdminLayout` calling `/api/auth/logout` before navigating to `/kiosk`. Kiosk routes and JSON responses use `Cache-Control: no-store`; member data stays in memory and cannot reappear on browser back/forward. Successful action, cancellation, or explicit completion clears member data and ends the kiosk session.

- [x] **Step 1: Write failing tests (including Review Focus #2 lingering `nb_session` + frontend timeout)**

```rust
// apps/api/tests/kiosk.rs
#[tokio::test]
async fn identify_requires_kiosk_device_and_revokes_lingering_admin_session() {
    let app = common::spawn_test_app().await;
    let m = app.seed_member("Sam", "NB-40", None).await;
    let admin = app.login_seeded_admin().await;
    app.post_with_cookie(&format!("/api/admin/members/{m}/cards"), &admin, serde_json::json!({ "identifier": "04AABBCC" })).await;

    // Without nb_kiosk_device -> 403 KIOSK_REQUIRED
    let unauth = app.post("/api/kiosk/identify", serde_json::json!({ "identifier": "04AABBCC", "mode": "card" })).await;
    assert_eq!(unauth.status(), 403);
    assert_eq!(unauth.json()["error"]["code"], "KIOSK_REQUIRED");

    // Admin authorizes browser -> browser jar now holds nb_session + nb_kiosk_device
    let dev = app.post_with_jar("/api/admin/kiosk-devices", serde_json::json!({ "label": "Lab PC" })).await;
    assert_eq!(dev.status(), 201);

    // Walk-up card tap revokes the lingering admin nb_session!
    let tap = app.post_with_jar("/api/kiosk/identify", serde_json::json!({ "identifier": "04AABBCC", "mode": "card" })).await;
    assert_eq!(tap.status(), 200);
    assert_eq!(tap.json()["member"]["studentId"], "NB-40");
    assert_eq!(app.get_with_jar("/api/admin/overview").await.status(), 401);

    // Unknown or replaced card -> 404 CARD_NOT_RECOGNIZED; mode="studentId" works for active member without card
    let ghost = app.post_with_jar("/api/kiosk/identify", serde_json::json!({ "identifier": "GHOST", "mode": "card" })).await;
    assert_eq!(ghost.status(), 404);
    assert_eq!(ghost.json()["error"]["code"], "CARD_NOT_RECOGNIZED");

    let status = app.get_with_jar("/api/kiosk/status").await;
    assert_eq!(status.header("cache-control"), Some("no-store"));
}
```

```tsx
// apps/web/tests/kiosk_timeout.test.tsx
import { vi, it, expect } from "vitest";
import { render, screen, act } from "@testing-library/react";
import { MemoryRouter } from "react-router-dom";
import { KioskHome } from "../src/pages/kiosk/KioskHome";

it("clears member details and calls session/end after 120s inactivity", async () => {
  vi.useFakeTimers();
  const fetchSpy = vi.spyOn(globalThis, "fetch").mockResolvedValue(new Response(JSON.stringify({ ok: true }), { status: 200 }));
  render(<MemoryRouter><KioskHome initialMember={{ name: "Sam", studentId: "NB-40" }} timeoutSeconds={120} /></MemoryRouter>);
  expect(screen.getByText("Sam")).toBeInTheDocument();
  await act(async () => { vi.advanceTimersByTime(121_000); });
  expect(fetchSpy).toHaveBeenCalledWith("/api/kiosk/session/end", expect.any(Object));
  expect(screen.queryByText("Sam")).not.toBeInTheDocument();
  // Going back or rendering from a previously cached route must not restore the member view.
  expect(screen.queryByText("NB-40")).not.toBeInTheDocument();
  vi.useRealTimers();
});
```

- [x] **Step 2: Run to verify tests fail**

Run: `cargo test --manifest-path apps/api/Cargo.toml --test kiosk && npm test --workspace apps/web`
Expected: FAIL — kiosk routes and pages missing.

- [x] **Step 3: Implement `auth/kiosk.rs`, `routes/kiosk.rs`, `routes/admin_kiosk.rs`, `KioskWelcome.tsx`, `KioskHome.tsx`, and `Settings.tsx` device manager**

Check `config.app_env != "production"` when mounting `/api/kiosk/simulate-tap` in Rust and `import.meta.env.DEV` in React.

- [x] **Step 4: Run tests and verify production build excludes `simulate-tap`**

Run: `cargo test --manifest-path apps/api/Cargo.toml --test kiosk && npm test --workspace apps/web && npm run build --workspace apps/web && ! grep -ri "simulate-tap" apps/web/dist`
Expected: PASS — session isolation, device revocation, 120 s timeout reset, and zero dev-tap strings in `apps/web/dist`.

- [x] **Step 5: Commit**

```bash
git add apps/api/src apps/api/tests apps/web/src apps/web/tests
git commit -m "feat(kiosk): authorized lab-PC cookie, card/studentId identify, session isolation and idle wipe"
```

---

## Phase 4 — Remote Portal, Checkouts, Returns, Locked Requests & Consumables

**Phase 4 Exit Gate:** Remote users can view catalog, active rentals, due dates, overdue status, and history from anywhere, submit/cancel locked requests, and report issues; physical open checkouts, consumable takes, and returns execute atomically only on authorized kiosk browsers; all concurrency, idempotency, overdue, and partial-return invariants pass.

### Task 12: Catalog, Remote Member Portal (`MemberPortal`, `Browse`, `Review` Shell)

**Files:**
- Create: `apps/api/src/routes/catalog.rs`, `apps/api/tests/catalog_and_portal.rs`, `apps/web/src/pages/member/MemberPortal.tsx`, `apps/web/src/pages/member/Browse.tsx`, `apps/web/src/pages/member/Review.tsx`, `apps/web/src/context/BasketContext.tsx`
- Modify: `apps/api/src/lib.rs`, `apps/web/src/App.tsx`

**Interfaces:**
- Consumes: `PgPool`, `RedisStore`, `require_active_auth`, `require_kiosk_device` (Tasks 2–11).
- Produces:
  - `GET /api/components?q=&category=&storage=&mode=` (active components + `available` + `hasImage` flag; accepts either `nb_session` (`ACTIVE` member) or `nb_kiosk`; cached in Redis `cache:catalog` for 30 s)
  - `GET /api/me/borrowings` -> `{ lines: [{ checkoutItemId, checkoutReference, componentId, componentName, storageType, unit, checkedOutQuantity, returnedWorkingQuantity, returnedDamagedQuantity, writtenOffQuantity, pendingReturnQuantity, outstandingQuantity, dueAt, overdue }], hasOverdue: bool }` (read-time `overdue`)
  - `GET /api/me/history` -> member's closed checkouts, requests, consumables, and issues
  - Web: `MemberPortal.tsx` (`/my`), `Browse.tsx` (thumbnails/SVG placeholders, storage & consumable threshold badges, basket controls), `Review.tsx` (3 grouped cards: Open Checkout [Lab PC only], Locked Request [Anywhere], Consumables [Lab PC only]).

- [x] **Step 1: Write the failing catalog & remote borrowings tests**

```rust
// apps/api/tests/catalog_and_portal.rs
#[tokio::test]
async fn remote_member_reads_catalog_and_borrowings_with_computed_overdue_flag() {
    let app = common::spawn_test_app().await;
    let m = app.seed_member("Lin", "NB-50", Some("lin@club.edu")).await;
    let user_cookie = app.login_member_via_magic_link("lin@club.edu").await;
    let cat = app.seed_category("Controllers").await;
    let comp = app.seed_component(cat, "Pixhawk", "RETURNABLE", "LOCKED", 1, None).await;
    let chk = app.seed_checkout(m, comp, 1).await;
    sqlx::query("UPDATE checkouts SET due_at = now() - interval '2 days' WHERE id = $1").bind(chk).execute(&app.pool).await.unwrap();

    let catalog = app.get_with_cookie("/api/components?q=Pix", &user_cookie).await;
    assert_eq!(catalog.status(), 200);
    assert_eq!(catalog.json()["components"].as_array().unwrap().len(), 1);

    let borrowings = app.get_with_cookie("/api/me/borrowings", &user_cookie).await;
    assert_eq!(borrowings.status(), 200);
    assert_eq!(borrowings.json()["hasOverdue"], true);
    assert_eq!(borrowings.json()["lines"][0]["overdue"], true);
}
```

- [x] **Step 2: Run to verify tests fail**

Run: `cargo test --manifest-path apps/api/Cargo.toml --test catalog_and_portal`
Expected: FAIL — catalog and `/api/me/*` routes missing.

- [x] **Step 3: Implement catalog & member portal endpoints, `BasketContext`, `MemberPortal.tsx`, `Browse.tsx`, and `Review.tsx`**

Ensure `/my` and `/browse` work cleanly from both personal logins (`nb_session`) and kiosk tap sessions (`nb_kiosk`). Each basket group gets one idempotency key that remains stable through uncertain network outcomes; retry with the same payload/key, and issue a new key only when the group payload changes. On kiosk, persist only the opaque in-flight key in `sessionStorage`, not member details or basket contents.

- [x] **Step 4: Run tests and typecheck to verify they pass**

Run: `cargo test --manifest-path apps/api/Cargo.toml --test catalog_and_portal && npm run typecheck`
Expected: PASS — remote catalog read, Redis caching, and read-time overdue computation green.

- [x] **Step 5: Commit**

```bash
git add apps/api/src apps/api/tests apps/web/src
git commit -m "feat(portal): cached catalog, remote rental borrowings view, browse and review shell"
```

### Task 13: Open Checkout, Overdue Block & Concurrency Safety (Review Focus #3 & #4)

**Files:**
- Create: `apps/api/src/services/checkout.rs`, `apps/api/src/routes/checkouts.rs`, `apps/api/tests/checkout.rs`
- Modify: `apps/api/src/lib.rs`, `apps/web/src/pages/member/Review.tsx`

**Interfaces:**
- Consumes: `with_idempotency` (Task 7), `require_physical_custody_actor` (Task 11), `app_settings.default_loan_days`.
- Produces:
  - `has_overdue_loans(tx, member_id: Uuid) -> Result<bool, AppError>`
  - `create_checkout(tx, member_id: Uuid, lines: Vec<CheckoutLineInput>, idempotency_key: &str) -> Result<CheckoutReceipt, AppError>`:
    - Rejects empty lines (`400`), non-`OPEN` or non-`RETURNABLE` components (`400`)
    - Rejects overdue member with `409 OVERDUE_LOANS_BLOCK`
    - Sorts `lines` by `component_id`, runs `SELECT available, borrowed, owned FROM inventory_balances WHERE component_id = ANY($1) ORDER BY component_id FOR UPDATE`
    - Rejects insufficient stock with `409 STOCK_CONFLICT`
    - Inserts `checkouts` (`CHK-` + 10 random upper alphanum, `due_at = now() + default_loan_days`), `checkout_items`, `stock_movements(CHECKOUT)`, invalidates Redis catalog & overview cache
  - Route: `POST /api/checkouts { lines, idempotencyKey }` (requires `nb_kiosk_device` -> `403 KIOSK_REQUIRED` remotely).

- [x] **Step 1: Write failing tests (Review Focus #3 concurrency + idempotency & #4 remote gate)**

```rust
// apps/api/tests/checkout.rs
#[tokio::test]
async fn remote_checkout_without_kiosk_device_is_blocked_with_403() {
    let app = common::spawn_test_app().await;
    let m = app.seed_member("Rem", "NB-60", Some("rem@club.edu")).await;
    let cookie = app.login_member_via_magic_link("rem@club.edu").await;
    let cat = app.seed_category("Cables").await;
    let comp = app.seed_component_with_stock(cat, "Jumper", "RETURNABLE", "OPEN", 1, None, 5).await;

    let res = app.post_with_cookie("/api/checkouts", &cookie, serde_json::json!({
        "lines": [{ "componentId": comp, "quantity": 1 }], "idempotencyKey": "rem-1"
    })).await;
    assert_eq!(res.status(), 403);
    assert_eq!(res.json()["error"]["code"], "KIOSK_REQUIRED");
}

#[tokio::test]
async fn concurrent_checkout_last_unit_has_one_winner_and_idempotency_replays_or_conflicts() {
    let app = common::spawn_test_app().await;
    let m1 = app.seed_member("A", "NB-61", None).await;
    let m2 = app.seed_member("B", "NB-62", None).await;
    let cat = app.seed_category("Sensors").await;
    let comp = app.seed_component_with_stock(cat, "Ultrasonic", "RETURNABLE", "OPEN", 1, None, 1).await;

    let (jar1, jar2) = (app.authorized_kiosk_session_for(m1).await, app.authorized_kiosk_session_for(m2).await);
    let payload1 = serde_json::json!({ "lines": [{ "componentId": comp, "quantity": 1 }], "idempotencyKey": "race-1" });
    let payload2 = serde_json::json!({ "lines": [{ "componentId": comp, "quantity": 1 }], "idempotencyKey": "race-2" });

    let (r1, r2) = tokio::join!(
        app.post_with_jar_instance(&jar1, "/api/checkouts", payload1.clone()),
        app.post_with_jar_instance(&jar2, "/api/checkouts", payload2)
    );
    let statuses = [r1.status(), r2.status()];
    assert!(statuses.contains(&201) && statuses.contains(&409));
    assert_eq!(app.balance_of(comp).await.available, 0);
    assert_eq!(app.balance_of(comp).await.borrowed, 1);

    // Same key replay on winner; modified payload -> 409 IDEMPOTENCY_CONFLICT
    let winner_jar = if r1.status() == 201 { &jar1 } else { &jar2 };
    let winner_key = if r1.status() == 201 { "race-1" } else { "race-2" };
    let replay = app.post_with_jar_instance(winner_jar, "/api/checkouts", serde_json::json!({
        "lines": [{ "componentId": comp, "quantity": 1 }], "idempotencyKey": winner_key
    })).await;
    assert_eq!(replay.status(), 201);
    let mismatch = app.post_with_jar_instance(winner_jar, "/api/checkouts", serde_json::json!({
        "lines": [{ "componentId": comp, "quantity": 2 }], "idempotencyKey": winner_key
    })).await;
    assert_eq!(mismatch.status(), 409);
    assert_eq!(mismatch.json()["error"]["code"], "IDEMPOTENCY_CONFLICT");
}
```

- [x] **Step 2: Run to verify tests fail**

Run: `cargo test --manifest-path apps/api/Cargo.toml --test checkout`
Expected: FAIL — checkout service and `/api/checkouts` missing.

- [x] **Step 3: Implement `services/checkout.rs`, `routes/checkouts.rs`, and wire Open Checkout in `Review.tsx`**

Implement `has_overdue_loans` cleanly so Tasks 15 and 16 reuse it directly.

- [x] **Step 4: Run tests and typecheck to verify they pass**

Run: `cargo test --manifest-path apps/api/Cargo.toml --test checkout && npm run typecheck`
Expected: PASS — race test has 1 winner, idempotency replay/conflict, overdue block, and `403 KIOSK_REQUIRED` verified.

- [x] **Step 5: Commit**

```bash
git add apps/api/src apps/api/tests apps/web/src
git commit -m "feat(checkout): atomic open checkout, concurrency row locks and kiosk custody gate"
```

### Task 14: Open Partial Returns & Pending Locked Returns (Review Focus #4)

**Files:**
- Create: `apps/api/src/services/returns.rs`, `apps/api/src/routes/returns.rs`, `apps/api/tests/returns.rs`, `apps/web/src/pages/member/Returns.tsx`, `apps/web/src/pages/admin/AdminReturns.tsx`
- Modify: `apps/api/src/lib.rs`, `apps/web/src/App.tsx`

**Interfaces:**
- Consumes: `checkout_items`, `with_idempotency`, `require_physical_custody_actor`, `require_active_auth`, `require_role(Role::Admin)`, `require_kiosk_device` (Tasks 7–13).
- Produces:
  - `record_open_return(tx, member_id, lines: Vec<ReturnLineInput>, idempotency_key)` -> locks checkout items, pending returns, then balances in the global order; validates `OPEN` storage + ownership + `working + damaged <= outstanding - pending`, writes `ReturnEntry(status='ACCEPTED')`, stores accepted counts, moves `borrowed -> available / damaged`, creates `IssueReport(OPEN)` for `damaged > 0`, closes `Checkout` when 0 remains
  - `submit_locked_return(tx, member_id, lines: Vec<ReturnLineInput>, idempotency_key)` -> same lock order; validates `LOCKED` storage + ownership + `working + damaged <= outstanding - pending`, writes `ReturnEntry(status='PENDING')` with zero stock change
  - `accept_locked_return(tx, return_id, actor, condition: { working_qty, damaged_qty, note }, idempotency_key)` -> requires admin session plus `nb_kiosk_device`; locks checkout item, pending return, then balance; conditional `WHERE status = 'PENDING'`, validates actual accepted counts `<= outstanding`, stores accepted counts separately from submission, moves buckets, auto-creates `IssueReport(OPEN)` if damaged, closes checkout when resolved
  - `reject_locked_return(tx, return_id, actor, reason)` -> `PENDING -> REJECTED`
  - Routes: `POST /api/returns`, `POST /api/returns/locked` (kiosk-gated), `GET /api/me/returns` (anywhere), `GET /api/admin/returns`, `POST /api/admin/returns/:id/accept`, `POST /api/admin/returns/:id/reject`.

- [x] **Step 1: Write failing return tests (Review Focus #4 over-return & remote block)**

```rust
// apps/api/tests/returns.rs
#[tokio::test]
async fn partial_open_return_3_working_1_damaged_from_5_and_rejects_over_return_or_remote() {
    let app = common::spawn_test_app().await;
    let m = app.seed_member("Zoe", "NB-70", Some("zoe@club.edu")).await;
    let remote = app.login_member_via_magic_link("zoe@club.edu").await;
    let cat = app.seed_category("Boards").await;
    let comp = app.seed_component_with_stock(cat, "Arduino", "RETURNABLE", "OPEN", 1, None, 5).await;
    let chk = app.seed_checkout(m, comp, 5).await;
    let item_id = app.first_checkout_item(chk).await;

    // Remote return blocked 403 KIOSK_REQUIRED
    let rem_ret = app.post_with_cookie("/api/returns", &remote, serde_json::json!({
        "lines": [{ "checkoutItemId": item_id, "workingQuantity": 1, "damagedQuantity": 0 }], "idempotencyKey": "ret-rem"
    })).await;
    assert_eq!(rem_ret.status(), 403);
    assert_eq!(rem_ret.json()["error"]["code"], "KIOSK_REQUIRED");

    // Kiosk return 3 working + 1 damaged -> available=3, damaged=1, borrowed=1, 1 OPEN issue, checkout OPEN
    let kjar = app.authorized_kiosk_session_for(m).await;
    let ok = app.post_with_jar_instance(&kjar, "/api/returns", serde_json::json!({
        "lines": [{ "checkoutItemId": item_id, "workingQuantity": 3, "damagedQuantity": 1, "note": "Bent header" }], "idempotencyKey": "ret-1"
    })).await;
    assert_eq!(ok.status(), 201);
    let bal = app.balance_of(comp).await;
    assert_eq!((bal.available, bal.damaged, bal.borrowed), (3, 1, 1));

    // Over-return 2 -> 409 RETURN_EXCEEDS_OUTSTANDING
    let over = app.post_with_jar_instance(&kjar, "/api/returns", serde_json::json!({
        "lines": [{ "checkoutItemId": item_id, "workingQuantity": 2, "damagedQuantity": 0 }], "idempotencyKey": "ret-over"
    })).await;
    assert_eq!(over.status(), 409);
    assert_eq!(over.json()["error"]["code"], "RETURN_EXCEEDS_OUTSTANDING");
}

#[tokio::test]
async fn locked_return_stays_borrowed_until_admin_accepts_and_rejects_duplicate_submission() {
    let app = common::spawn_test_app().await;
    let m = app.seed_member("Kai", "NB-71", None).await;
    let admin = app.login_seeded_admin().await;
    let cat = app.seed_category("LiDAR").await;
    let comp = app.seed_component_with_stock(cat, "RPLiDAR", "RETURNABLE", "LOCKED", 1, None, 2).await;
    let chk = app.seed_checkout(m, comp, 2).await;
    let item_id = app.first_checkout_item(chk).await;
    let kjar = app.authorized_kiosk_session_for(m).await;

    let sub = app.post_with_jar_instance(&kjar, "/api/returns/locked", serde_json::json!({
        "lines": [{ "checkoutItemId": item_id, "workingQuantity": 2, "damagedQuantity": 0 }], "idempotencyKey": "lr-1"
    })).await;
    assert_eq!(sub.status(), 201);
    assert_eq!(app.balance_of(comp).await.borrowed, 2);

    // Double submission blocked because pending qty = 2
    let dup = app.post_with_jar_instance(&kjar, "/api/returns/locked", serde_json::json!({
        "lines": [{ "checkoutItemId": item_id, "workingQuantity": 1, "damagedQuantity": 0 }], "idempotencyKey": "lr-2"
    })).await;
    assert_eq!(dup.status(), 409);

    let rid = sub.json()["entries"][0]["id"].as_str().unwrap().to_string();
    let admin_kiosk = app.authorized_kiosk_admin_jar(&admin).await;
    let remote_acc = app.post_with_cookie(&format!("/api/admin/returns/{rid}/accept"), &admin, serde_json::json!({
        "workingQuantity": 2, "damagedQuantity": 0, "idempotencyKey": "acc-remote"
    })).await;
    assert_eq!(remote_acc.status(), 403);
    assert_eq!(remote_acc.json()["error"]["code"], "KIOSK_REQUIRED");
    let acc = app.post_with_jar_instance(&admin_kiosk, &format!("/api/admin/returns/{rid}/accept"), serde_json::json!({
        "workingQuantity": 2, "damagedQuantity": 0, "idempotencyKey": "acc-1"
    })).await;
    assert_eq!(acc.status(), 200);
    assert_eq!(app.balance_of(comp).await.borrowed, 0);
    assert_eq!(app.balance_of(comp).await.available, 2);
}
```

- [x] **Step 2: Run to verify tests fail**

Run: `cargo test --manifest-path apps/api/Cargo.toml --test returns`
Expected: FAIL — returns service and endpoints missing.

- [x] **Step 3: Implement `services/returns.rs`, `routes/returns.rs`, `Returns.tsx`, and `AdminReturns.tsx`**

Lock checkout-item IDs ascending, pending return-entry IDs ascending, and balance component IDs ascending. On remote sessions in `Returns.tsx`, display active borrowings & pending locked returns read-only with a banner explaining physical returns must be submitted on the lab PC. Admin rejection is available remotely; acceptance requires an admin session and authorized device cookie. Add a race test in which two return submissions against the same final outstanding quantity yield one accepted submission and one `409 RETURN_EXCEEDS_OUTSTANDING`, and a concurrent accept/write-off cannot settle the same unit twice.

- [x] **Step 4: Run tests and typecheck to verify they pass**

Run: `cargo test --manifest-path apps/api/Cargo.toml --test returns && npm run typecheck`
Expected: PASS — open partial math, auto issue creation, locked pending lock, and remote gate green.

- [x] **Step 5: Commit**

```bash
git add apps/api/src apps/api/tests apps/web/src
git commit -m "feat(returns): open partial returns, pending locked returns and admin inspection"
```

### Task 15: Locked Requests, Whole-Request Handover & Overdue Override (Review Focus #3)

**Files:**
- Create: `apps/api/src/services/requests.rs`, `apps/api/src/routes/requests.rs`, `apps/api/tests/requests.rs`, `apps/web/src/pages/member/Requests.tsx`, `apps/web/src/pages/admin/AdminRequests.tsx`
- Modify: `apps/api/src/lib.rs`, `apps/web/src/pages/member/Review.tsx`, `apps/web/src/pages/member/MemberPortal.tsx`, `apps/web/src/App.tsx`

**Interfaces:**
- Consumes: `has_overdue_loans`, `with_idempotency`, `require_active_auth` / `nb_kiosk`, `require_kiosk_device`, `require_role(Role::Admin)` (Tasks 7–13).
- Produces:
  - `request_locked_items(tx, member_id, lines, idempotency_key)` -> allowed from anywhere or kiosk, `LOCKED` + `RETURNABLE` only, `409 OVERDUE_LOANS_BLOCK`, zero stock change, `REQ-…`
  - `cancel_request(tx, request_id, member_id)` -> owner only, `PENDING -> CANCELLED`
  - `confirm_handover(tx, request_id, actor, opts: { override_overdue: bool, override_reason: Option<String> }, idempotency_key)` -> requires admin session plus `nb_kiosk_device`; whole request atomically; checks `has_overdue_loans` inside tx (`409 OVERDUE_LOANS_BLOCK` unless `override_overdue && non-empty override_reason`, logging `OVERDUE_HANDOVER_OVERRIDE`); locks request and request items, then inventory balances sorted `FOR UPDATE` (`409 STOCK_CONFLICT` leaves `PENDING`); creates one linked checkout with one due date and one checkout item per unique component; sets `CONFIRMED` + `linked_checkout_id`; solo-admin self-approval allowed only on authorized device
  - `reject_request(tx, request_id, actor, reason)` -> `PENDING -> REJECTED`
  - Routes: `POST /api/requests`, `GET /api/me/requests`, `POST /api/requests/:id/cancel`, `GET /api/admin/requests`, `POST /api/admin/requests/:id/confirm`, `POST /api/admin/requests/:id/reject`.

- [x] **Step 1: Write the failing locked-request tests**

```rust
// apps/api/tests/requests.rs
#[tokio::test]
async fn remote_locked_request_does_not_reserve_stock_and_confirm_is_atomic_with_overdue_override() {
    let app = common::spawn_test_app().await;
    let m = app.seed_member("Eva", "NB-80", Some("eva@club.edu")).await;
    let remote = app.login_member_via_magic_link("eva@club.edu").await;
    let admin = app.login_seeded_admin().await;
    let cat = app.seed_category("Compute").await;
    let locked_comp = app.seed_component_with_stock(cat, "Jetson", "RETURNABLE", "LOCKED", 1, None, 2).await;

    // Request from remote browser succeeds without reserving stock
    let req = app.post_with_cookie("/api/requests", &remote, serde_json::json!({
        "lines": [{ "componentId": locked_comp, "quantity": 2 }], "idempotencyKey": "req-1"
    })).await;
    assert_eq!(req.status(), 201);
    assert_eq!(app.balance_of(locked_comp).await.available, 2);
    let req_id = req.json()["id"].as_str().unwrap().to_string();

    let admin_kiosk = app.authorized_kiosk_admin_jar(&admin).await;
    // A remote admin may reject but cannot record physical handover.
    let remote_confirm = app.post_with_cookie(&format!("/api/admin/requests/{req_id}/confirm"), &admin, serde_json::json!({ "idempotencyKey": "conf-remote" })).await;
    assert_eq!(remote_confirm.status(), 403);
    assert_eq!(remote_confirm.json()["error"]["code"], "KIOSK_REQUIRED");

    // Insufficient stock keeps request PENDING
    app.reduce_available_for_test(locked_comp, 1).await;
    let short = app.post_with_jar_instance(&admin_kiosk, &format!("/api/admin/requests/{req_id}/confirm"), serde_json::json!({ "idempotencyKey": "conf-1" })).await;
    assert_eq!(short.status(), 409);
    assert_eq!(short.json()["error"]["code"], "STOCK_CONFLICT");

    // Restore stock, then make member overdue on another open item -> blocked without override, succeeds with logged override
    app.restore_available_for_test(locked_comp, 2).await;
    let open_comp = app.seed_component_with_stock(cat, "Wire", "RETURNABLE", "OPEN", 1, None, 2).await;
    let old_chk = app.seed_checkout(m, open_comp, 1).await;
    sqlx::query("UPDATE checkouts SET due_at = now() - interval '1 day' WHERE id = $1").bind(old_chk).execute(&app.pool).await.unwrap();

    let blocked = app.post_with_jar_instance(&admin_kiosk, &format!("/api/admin/requests/{req_id}/confirm"), serde_json::json!({ "idempotencyKey": "conf-2" })).await;
    assert_eq!(blocked.status(), 409);
    assert_eq!(blocked.json()["error"]["code"], "OVERDUE_LOANS_BLOCK");

    let overridden = app.post_with_jar_instance(&admin_kiosk, &format!("/api/admin/requests/{req_id}/confirm"), serde_json::json!({
        "idempotencyKey": "conf-3", "overrideOverdue": true, "overrideReason": "Returning overdue wire tomorrow"
    })).await;
    assert_eq!(overridden.status(), 200);
    assert_eq!(app.balance_of(locked_comp).await.borrowed, 2);
}
```

- [x] **Step 2: Run to verify tests fail**

Run: `cargo test --manifest-path apps/api/Cargo.toml --test requests`
Expected: FAIL — requests service and routes missing.

- [x] **Step 3: Implement `services/requests.rs`, `routes/requests.rs`, `Requests.tsx`, `AdminRequests.tsx`, and wire Locked Request card in `Review.tsx`**

Check `WHERE status = 'PENDING'` atomically when transitioning request status. Confirm is kiosk-device-gated; reject is available remotely. Lock request and items before sorted balances. Add a concurrent-confirm test: one request yields exactly one checkout and one movement set; an identical retry replays, while a second distinct-key attempt returns `409 STATE_CONFLICT`.

- [x] **Step 4: Run tests and typecheck to verify they pass**

Run: `cargo test --manifest-path apps/api/Cargo.toml --test requests && npm run typecheck`
Expected: PASS — remote request, stock preservation, atomic confirm, and overdue override verified.

- [x] **Step 5: Commit**

```bash
git add apps/api/src apps/api/tests apps/web/src
git commit -m "feat(requests): remote locked requests, atomic handover and overdue override"
```

### Task 16: Consumables, Unified Review Submit, Issues, Repairs & Disposals

**Files:**
- Create: `apps/api/src/services/consumption.rs`, `apps/api/src/services/issues.rs`, `apps/api/src/routes/consumption.rs`, `apps/api/src/routes/issues.rs`, `apps/api/tests/consumables_and_issues.rs`, `apps/web/src/pages/member/ReportIssue.tsx`, `apps/web/src/pages/admin/AdminReports.tsx`
- Modify: `apps/api/src/lib.rs`, `apps/web/src/pages/member/Review.tsx`, `apps/web/src/pages/member/MemberPortal.tsx`, `apps/web/src/App.tsx`

**Interfaces:**
- Consumes: `has_overdue_loans`, `adjust_stock`, `require_physical_custody_actor`, `require_active_auth`, `require_role(Role::Admin)` (Tasks 7–13).
- Produces:
  - `record_consumption(tx, member_id, component_id, qty, idempotency_key)` -> kiosk-gated (`403 KIOSK_REQUIRED`), `CONSUMABLE` only, `qty < consumption_threshold` -> `400 BELOW_THRESHOLD`, `409 OVERDUE_LOANS_BLOCK`, `available -N, owned -N`, `CON-…`
  - `report_issue(tx, member_id, { component_id, checkout_item_id?, description })` -> allowed anywhere, zero stock change; when `checkout_item_id` is provided, verify that line belongs to this member, references the supplied component, and has outstanding quantity
  - `GET /api/me/issues` -> own reports with current status, timestamps, and timestamped admin resolution notes; member portal displays open and resolved reports
  - `update_issue_status(tx, issue_id, actor, status, note)`, `record_repair(tx, component_id, qty, actor, note, idempotency_key)`, `record_disposal(tx, component_id, qty, bucket, actor, reason, idempotency_key)`
  - Complete `Review.tsx` sequential submit (`checkouts` -> `requests` -> `consumption`), clearing succeeded groups and retaining only any conflicted group.

- [x] **Step 1: Write failing consumables & issues tests**

```rust
// apps/api/tests/consumables_and_issues.rs
#[tokio::test]
async fn consumables_inclusive_threshold_overdue_block_and_kiosk_gate() {
    let app = common::spawn_test_app().await;
    let m = app.seed_member("Leo", "NB-90", Some("leo@club.edu")).await;
    let remote = app.login_member_via_magic_link("leo@club.edu").await;
    let kjar = app.authorized_kiosk_session_for(m).await;
    let cat = app.seed_category("Consumables").await;
    let zip = app.seed_component_with_stock(cat, "Zip ties", "CONSUMABLE", "OPEN", 20, Some(10), 200).await;

    // Remote blocked 403
    assert_eq!(app.post_with_cookie("/api/consumption", &remote, serde_json::json!({ "componentId": zip, "quantity": 10, "idempotencyKey": "c0" })).await.status(), 403);
    // Below threshold 9 -> 400 BELOW_THRESHOLD
    let below = app.post_with_jar_instance(&kjar, "/api/consumption", serde_json::json!({ "componentId": zip, "quantity": 9, "idempotencyKey": "c1" })).await;
    assert_eq!(below.status(), 400);
    assert_eq!(below.json()["error"]["code"], "BELOW_THRESHOLD");
    // At threshold 10 -> available 190, owned 190; above threshold 15 -> 175
    let at = app.post_with_jar_instance(&kjar, "/api/consumption", serde_json::json!({ "componentId": zip, "quantity": 10, "idempotencyKey": "c2" })).await;
    assert_eq!(at.status(), 201);
    assert_eq!(app.balance_of(zip).await.available, 190);
    let above = app.post_with_jar_instance(&kjar, "/api/consumption", serde_json::json!({ "componentId": zip, "quantity": 15, "idempotencyKey": "c3" })).await;
    assert_eq!(above.status(), 201);
    assert_eq!(app.balance_of(zip).await.owned, 175);
}

#[tokio::test]
async fn issue_report_leaves_loan_borrowed_and_repair_disposal_adjust_buckets_once() {
    let app = common::spawn_test_app().await;
    let m = app.seed_member("Mia", "NB-91", Some("mia@club.edu")).await;
    let remote = app.login_member_via_magic_link("mia@club.edu").await;
    let admin = app.login_seeded_admin().await;
    let cat = app.seed_category("Esc").await;
    let comp = app.seed_component_with_stock(cat, "ESC", "RETURNABLE", "OPEN", 1, None, 2).await;
    let chk = app.seed_checkout(m, comp, 1).await;
    let item_id = app.first_checkout_item(chk).await;

    let rep = app.post_with_cookie("/api/issues", &remote, serde_json::json!({ "componentId": comp, "checkoutItemId": item_id, "description": "Smoke" })).await;
    assert_eq!(rep.status(), 201);
    assert_eq!(app.balance_of(comp).await.borrowed, 1);
    assert_eq!(app.get_with_cookie("/api/me/issues", &remote).await.json()["issues"].as_array().unwrap().len(), 1);

    // A member cannot attach another member's loan line or mismatch the component.
    let other = app.seed_member("Other", "NB-92", Some("other@club.edu")).await;
    let other_cookie = app.login_member_via_magic_link("other@club.edu").await;
    let foreign = app.post_with_cookie("/api/issues", &other_cookie, serde_json::json!({ "componentId": comp, "checkoutItemId": item_id, "description": "Foreign line" })).await;
    assert_eq!(foreign.status(), 403);

    // Seed 2 damaged units directly via return, repair 1 -> available +1, damaged -1; dispose 1 -> owned -1
    app.seed_damaged_units(comp, 2).await;
    app.post_with_cookie("/api/admin/repairs", &admin, serde_json::json!({ "componentId": comp, "quantity": 1, "note": "Resoldered", "idempotencyKey": "rep-1" })).await;
    app.post_with_cookie("/api/admin/disposals", &admin, serde_json::json!({ "componentId": comp, "quantity": 1, "bucket": "damaged", "reason": "Burned MOSFET", "idempotencyKey": "dis-1" })).await;
    let bal = app.balance_of(comp).await;
    assert_eq!((bal.available, bal.damaged, bal.borrowed), (2, 0, 1));
}
```

- [x] **Step 2: Run to verify tests fail**

Run: `cargo test --manifest-path apps/api/Cargo.toml --test consumables_and_issues`
Expected: FAIL — consumption and issues modules missing.

- [x] **Step 3: Implement consumption service and basket group**

Add the kiosk-gated `POST /api/consumption`, lock balance rows in component-ID order, apply inclusive threshold and overdue checks, write the consumption entry/movement/idempotency receipt atomically, then wire the consumables group into `Review.tsx`. Keep the group key stable until a definitive response; retry uncertain outcomes with the same payload/key, replacing the key only after the member edits that group.

- [x] **Step 4: Implement issue reporting and member issue reads**

Add `POST /api/issues` and `GET /api/me/issues`. Enforce active-member ownership and component matching for optional checkout-line links. Add member report form and current status/resolution rendering to `/issues` and `/my`; keep issue submission stock-neutral.

- [x] **Step 5: Implement admin issue resolution, repair, and disposal**

Add admin issue status/note endpoints plus repair/disposal routes. Repair moves `damaged -> available` without changing `owned`; disposal removes units from `damaged` or `other_unavailable` and decreases `owned`. Validate positive integer quantity, bucket eligibility, reason, idempotency, sorted balance locks, movement and audit records.

- [x] **Step 6: Complete unified review and reports UI**

Ensure `Review.tsx` renders distinct references (`CHK-…`, `REQ-…`, `CON-…`) for each submitted group on the Confirmation view. `MemberPortal.tsx` and `/issues` show current status and admin resolution notes returned by `GET /api/me/issues`.

- [x] **Step 7: Run tests and typecheck to verify they pass**

Run: `cargo test --manifest-path apps/api/Cargo.toml --test consumables_and_issues && npm run typecheck`
Expected: PASS — exact inclusive consumable math (`200 - 10 = 190`), remote issue reporting, and repair/disposal movements green.

- [x] **Step 8: Commit**

```bash
git add apps/api/src apps/api/tests apps/web/src
git commit -m "feat(consumables,issues): threshold takes, unified review submit, issue/repair/disposal workflows"
```

---

## Phase 5 — History, Reconciliation, Overdue Follow-Up & Write-Offs

**Phase 5 Exit Gate:** Admins search transaction history (preserving deactivated members/components), verify balance-vs-movement reconciliation, manage overdue loans with contact notes and lost-loan write-offs, and export filtered CSVs.

### Task 17: Transaction History, Reconciliation, Overdue Follow-Up & Loan Write-Offs

**Files:**
- Create: `apps/api/src/services/history.rs`, `apps/api/src/routes/admin_history.rs`, `apps/api/tests/history_reconcile_writeoff.rs`, `apps/web/src/pages/admin/Transactions.tsx`, `apps/web/src/pages/admin/Reconciliation.tsx`, `apps/web/src/pages/admin/Overdue.tsx`
- Modify: `apps/api/src/routes/admin_dashboard.rs`, `apps/api/src/lib.rs`, `apps/web/src/App.tsx`

**Interfaces:**
- Consumes: `adjust_stock`, `with_idempotency`, `require_role(Role::Admin)` (Tasks 5–16).
- Produces:
  - `list_transactions(filters: { member_id?, component_id?, status?, overdue?, from?, to?, cursor? })` (left-joins members & components so deactivated records stay visible)
  - `reconcile_component(component_id) -> ReconciliationReport { balance: { available, borrowed, damaged, other_unavailable, owned }, movement_totals: { available, borrowed, damaged, other_unavailable, owned }, open_loan_outstanding, consistent, mismatches }`. Compare every balance bucket to its summed journal delta and verify `balance.borrowed == open_loan_outstanding`; `consistent` is true only when every comparison passes.
  - `list_overdue() -> Vec<OverdueLine>`, `add_overdue_contact_note(tx, member_id, actor, note)` (`AuditLog` `OVERDUE_CONTACT`)
  - `write_off_loan(tx, checkout_item_id, qty, reason, idempotency_key, actor)` -> locks checkout item, its pending return entries, then balance in global order; validates `qty <= outstanding - pending_locked_returns`, decrements `borrowed -N, owned -N`, increments `written_off_quantity +N`, writes `StockMovement(DISPOSAL, source_type='WRITE_OFF', reason)` + `AuditLog(LOAN_WRITE_OFF)`, closes `Checkout` when resolved, lifts `OVERDUE_LOANS_BLOCK`
  - Routes: `GET /api/admin/transactions`, `GET /api/admin/reconciliation/:componentId`, `GET /api/admin/overdue`, `POST /api/admin/overdue/notes`, `POST /api/admin/checkouts/:checkoutItemId/write-off`.

- [x] **Step 1: Write the failing history, reconciliation & write-off tests**

```rust
// apps/api/tests/history_reconcile_writeoff.rs
#[tokio::test]
async fn reconciliation_matches_after_write_off_and_unblocks_overdue_member() {
    let app = common::spawn_test_app().await;
    let admin = app.login_seeded_admin().await;
    let m = app.seed_member("Neil", "NB-95", None).await;
    let cat = app.seed_category("Tools").await;
    let comp = app.seed_component_with_stock(cat, "Multimeter", "RETURNABLE", "OPEN", 1, None, 10).await;
    let chk = app.seed_checkout(m, comp, 3).await;
    sqlx::query("UPDATE checkouts SET due_at = now() - interval '3 days' WHERE id = $1").bind(chk).execute(&app.pool).await.unwrap();
    let item_id = app.first_checkout_item(chk).await;

    // Write off 1 lost -> borrowed=2, owned=9, consistent=true
    let w1 = app.post_with_cookie(&format!("/api/admin/checkouts/{item_id}/write-off"), &admin, serde_json::json!({
        "quantity": 1, "reason": "Lost at competition", "idempotencyKey": "wo-1"
    })).await;
    assert_eq!(w1.status(), 200);
    let rec = app.get_with_cookie(&format!("/api/admin/reconciliation/{comp}"), &admin).await.json();
    assert_eq!((rec["balance"]["owned"], rec["balance"]["borrowed"], rec["openLoanOutstanding"], rec["consistent"]), (serde_json::json!(9), serde_json::json!(2), serde_json::json!(2), serde_json::json!(true)));
    assert_eq!(rec["mismatches"].as_array().unwrap().len(), 0);

    // Write off remaining 2 -> checkout CLOSED, member unblocked
    app.post_with_cookie(&format!("/api/admin/checkouts/{item_id}/write-off"), &admin, serde_json::json!({
        "quantity": 2, "reason": "Unrecoverable", "idempotencyKey": "wo-2"
    })).await;
    let ov = app.get_with_cookie("/api/admin/overdue", &admin).await.json();
    assert_eq!(ov["lines"].as_array().unwrap().len(), 0);
}
```

- [x] **Step 2: Run to verify tests fail**

Run: `cargo test --manifest-path apps/api/Cargo.toml --test history_reconcile_writeoff`
Expected: FAIL — history, reconciliation, and write-off endpoints missing.

- [x] **Step 3: Implement filtered transaction and overdue queries**

Implement cursor-paginated transaction search with bounded filters and left joins that preserve deactivated names; implement overdue lines and contact-note audit entries. Add tests for pagination, filters, deactivated records, and notes.

- [x] **Step 4: Implement full five-bucket reconciliation**

Every component starts with journaled `RECEIVE` movements. Verify all five movement sums (`available`, `borrowed`, `damaged`, `other_unavailable`, `owned`) equal their live balance values and `balance.borrowed == sum(open checkout item outstanding)`. Include a test that alters one journal delta in a fixture and confirms the correct bucket is reported inconsistent.

- [x] **Step 5: Implement write-off with the global lock order**

Lock the checkout item, pending return entries, and balance in the documented order; write off only non-pending outstanding quantity. Test idempotent replay, over-write-off, and parallel return/write-off so only one can settle each unit.

- [x] **Step 6: Build transaction, reconciliation, and overdue pages and wire exports**

Add filters, pagination, mismatch detail by bucket, contact notes, write-off actions, and CSV download controls.

- [x] **Step 7: Run tests and typecheck to verify they pass**

Run: `cargo test --manifest-path apps/api/Cargo.toml --test history_reconcile_writeoff && npm run typecheck`
Expected: PASS — exact reconciliation math across write-offs, overdue notes, and CSV exports green.

- [ ] **Step 8: Commit**

```bash
git add apps/api/src apps/api/tests apps/web/src
git commit -m "feat(history,overdue): reconciliation, transaction search, overdue notes and loan write-offs"
```

---

## Phase 6 — Hardware Reader Integration

**Phase 6 Exit Gate:** Physical RF/NFC reader behavior is documented from non-destructive university card testing in `docs/operations/reader-setup.md`; `CardReader` adapter passes unit tests and works with real cards on the lab PC alongside the permanent manual `studentId` fallback.

### Task 18: Lab Reader Diagnostic & `CardReader` Adapter Integration

**Files:**
- Create: `docs/operations/reader-setup.md`, `apps/web/src/reader/types.ts`, `apps/web/src/reader/normalize.ts`, `apps/web/src/reader/keyboardReader.ts`, `apps/web/tests/reader.test.ts`
- Modify: `apps/web/src/pages/kiosk/KioskWelcome.tsx`, `apps/web/src/pages/admin/Members.tsx`
- Create *(only if diagnostic proves serial/HID bridge needed)*: `apps/reader-bridge/`

**Interfaces:**
- Consumes: `POST /api/kiosk/identify` (Task 11), `POST /api/admin/members/:id/cards` (Task 10).
- Produces:
  - `normalizeIdentifier(raw: string): string` (mirrors Task 10 backend canonicalization: strips whitespace/control bytes/colons, uppercases ASCII, throws on empty or `> 128` chars)
  - `CardReader` interface (`start()`, `stop()`, `onRead(cb)`, `onDisconnect(cb)`) and `createKeyboardReader({ suffix, debounceMs: 1500, stallTimeoutMs })`
  - Wired into `KioskWelcome.tsx` (`mode: "card"`, keeping `mode: "studentId"` manual fallback) and `Members.tsx` card enrollment capture.

- [x] **Step 1: Write failing identifier & keyboard reader unit tests**

```ts
// apps/web/tests/reader.test.ts
import { describe, it, expect, vi } from "vitest";
import { normalizeIdentifier } from "../src/reader/normalize";
import { createKeyboardReader } from "../src/reader/keyboardReader";

describe("card reader adapter", () => {
  it("normalizes colons, control chars and case, rejecting empty/oversize", () => {
    expect(normalizeIdentifier("\u0002 04:a2:1b:f9 \u0003")).toBe("04A21BF9");
    expect(() => normalizeIdentifier("")).toThrow();
    expect(() => normalizeIdentifier("x".repeat(129))).toThrow();
  });

  it("emits one read per suffix and debounces duplicates within 1500ms", () => {
    vi.useFakeTimers();
    const reader = createKeyboardReader({ suffix: "Enter", debounceMs: 1500 });
    const reads: string[] = [];
    reader.onRead((id) => reads.push(id));
    reader.start();
    for (const ch of "04A21BF9") window.dispatchEvent(new KeyboardEvent("keydown", { key: ch }));
    window.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter" }));
    for (const ch of "04A21BF9") window.dispatchEvent(new KeyboardEvent("keydown", { key: ch }));
    window.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter" }));
    expect(reads).toEqual(["04A21BF9"]);
    vi.advanceTimersByTime(1600);
    reader.stop();
    vi.useRealTimers();
  });
});
```

- [x] **Step 2: Run to verify tests fail**

Run: `npm test --workspace apps/web`
Expected: FAIL — reader normalization and adapter missing.

- [ ] **Step 3: Perform physical hardware diagnostic on the lab PC and record findings in `docs/operations/reader-setup.md`**

Open a plain text editor on the lab PC and tap university cards on the connected reader without writing to any card. Record reader model, PC OS, emitted prefix/suffix/encoding, repeatability, and selected transport (`keyboardReader` vs origin-restricted `apps/reader-bridge`). *(If hardware is unavailable during automated execution, implement and test `normalize.ts` + `keyboardReader.ts` and stop cleanly at live hardware sign-off until the lab PC reader is tested.)*

- [x] **Step 4: Implement `normalize.ts`, `keyboardReader.ts`, wire `KioskWelcome.tsx` / `Members.tsx`, and run tests**

Run: `npm test --workspace apps/web && npm run typecheck`
Expected: PASS — adapter unit tests pass; manual live-PC tap verification passes when hardware is connected.

- [x] **Step 5: Commit**

```bash
git add docs/operations/reader-setup.md apps/web/src apps/web/tests
git commit -m "feat(reader): card identifier normalization, keyboard adapter and setup findings"
```

---

## Phase 7 — E2E Validation, Hosted Deployment & Pilot

**Phase 7 Exit Gate:** Full Playwright E2E suite, Cargo test suite, Vitest suite, TypeScript check, and production Vite build all pass with zero failures; production bundle contains zero dev simulation routes; TLS hosting, Gmail SMTP, Google OAuth, and verified `pg_dump` restore drill are complete. Backup encryption/retention, RPO/RTO, owner, and failure alerting are documented and tested.

### Task 19: Full-Stack Playwright E2E Suite & Production Hygiene

**Files:**
- Create: `e2e/playwright.config.ts`, `e2e/auth_onboarding.spec.ts`, `e2e/kiosk_inventory.spec.ts`, `e2e/admin_workflows.spec.ts`
- Modify: `package.json`

**Interfaces:**
- Consumes: Complete running `apps/api` + built `apps/web/dist` + PostgreSQL + Redis.

- [x] **Step 1: Write Playwright E2E specs covering all core browser journeys**

Cover: (a) email signup + verify + onboarding + admin reject/resubmit + approve; (b) invited ADMIN/USER activation and expired/replayed invite rejection; (c) CDP virtual WebAuthn Passkey register + sign-in; (d) remote portal viewing rentals/issues + submitting locked request + verifying remote `KIOSK_REQUIRED` block on open checkout, handover confirm, and locked-return accept; (e) admin authorizing lab-PC kiosk -> dev tap revoking lingering admin session -> open checkout -> partial return (working + damaged) -> consumable take -> 120 s timeout and no-store/back-navigation wipe; (f) kiosk admin handover, overdue override, write-off, full-bucket reconciliation, component photo upload, CSV download, light/dark themes, and keyboard navigation.

- [x] **Step 2: Run E2E against real running server and fix any defects in owning modules**

Run: `npm run test:e2e`
Expected: PASS — all browser flows pass end-to-end.

- [x] **Step 3: Run full release verification gate & check production build**

Run: `cargo test --manifest-path apps/api/Cargo.toml && npm test --workspace apps/web && npm run typecheck && npm run build --workspace apps/web && npm run test:e2e && ! grep -ri "simulate-tap" apps/web/dist`
Expected: zero failures across Rust, Vitest, TypeScript, production build, and Playwright; `simulate-tap` absent from `apps/web/dist`.

- [x] **Step 4: Commit**

```bash
git add e2e package.json
git commit -m "test(e2e): full browser specs covering auth, kiosk isolation, inventory and accessibility"
```

### Task 20: Hosted Production Deployment, Backup Verification & Club Pilot

**Current state:** The deployment, backup/restore, and member-guide procedures are documented. Hosting and pilot execution are blocked because the workspace contains no hosting provider, domain/DNS owner, production database/Redis plan, secret owner, production OAuth/Gmail credentials, or authorized lab-PC access.

**Files:**
- Create: `docs/operations/deployment.md`, `docs/operations/backup-restore.md`, `docs/operations/member-guide.md`

**Interfaces:**
- Consumes: Validated build (Task 19); target hosting provider & domain (`APP_BASE_URL`).

- [ ] **Step 1: Resolve hosting prerequisites and configure environment (`docs/operations/deployment.md`) — BLOCKED**

Before deployment, record the chosen provider, domain/DNS owner, managed PostgreSQL and Redis plan, secret owner, Google OAuth production credentials, Gmail App Password owner, and access to the authorized lab PC. Deploy the Rust binary + built `apps/web/dist` behind HTTPS (`APP_BASE_URL`), restrict database/Redis network access, set `APP_ENV=production`, session secret, Google OAuth redirect URI (`${APP_BASE_URL}/api/auth/google/callback`), and Gmail SMTP credentials. This step is explicitly blocked until those named prerequisites are supplied.

- [ ] **Step 2: Verify email, backups & restore drill (`docs/operations/backup-restore.md`) — RUNBOOK WRITTEN; PRODUCTION EXECUTION BLOCKED**

Run `POST /api/admin/test-email` from production `/admin/settings` to confirm Gmail SMTP delivery. Configure encrypted automated daily off-site `pg_dump` backups, retention and access controls; define RPO/RTO, restore owner and failure alerts. Perform a full restore into a clean verification database and record commands, elapsed time, recovered row/image checks, and result.

- [ ] **Step 3: Bootstrap initial admin, load verified stock & authorize lab PC — BLOCKED**

Create initial `ADMIN` via `create_admin` CLI, import verified physical stock counts (as reasoned `RECEIVE` movements after confirming each component's base unit), enroll initial members/cards (or let members self-register via Google OAuth + onboarding approval), remove any demo records, and authorize the lab PC browser (`nb_kiosk_device`).

- [ ] **Step 4: Run 1-week club pilot & member guide (`docs/operations/member-guide.md`) — BLOCKED**

Pilot with volunteer members, verify physical counts on `/admin/reconciliation` and overdue workflows, resolve discrepancies via reasoned adjustments, and record pilot acceptance in `docs/operations/deployment.md`.

- [x] **Step 5: Run final verification gate and commit operations docs**

Run: `cargo test --manifest-path apps/api/Cargo.toml && npm test --workspace apps/web && npm run typecheck && npm run build --workspace apps/web && npm run test:e2e`
Expected: PASS — all suites green on release commit.

```bash
git add docs/operations
git commit -m "docs(ops): hosted deployment, Gmail SMTP/OAuth config, backup restore and pilot guide"
```

---

## Self-Review & Spec Traceability

- **Spec Sections 1–4 (Purpose, Stack, Redis/Postgres Boundary, Roles, Google OAuth, Passkeys, Magic Links, Onboarding/Approval, Kiosk Device Isolation):** Tasks 1–6, 10, 11.
- **Spec Section 5 (Stock Invariants, `CONSUMABLE => OPEN`, Sequential Basket Review, Overdue Block + Override, Loan Write-Offs, Postgres Component Photos, Formula-Safe CSV, Idempotency):** Tasks 7–9, 12–17.
- **Spec Sections 6–9 (PostgreSQL Schema, Route Map, API Surface, Security, Reader Adapter, Hosted Deployment & Pilot):** Tasks 2–20.
- **All 5 Review Focus modes pinned:** Email squatting (Task 5), lingering `nb_session` on lab PC (Task 11), final-unit race & idempotency mismatch (Tasks 13 & 15), over-return & remote physical custody block (Tasks 13 & 14), image magic bytes & CSV formula escaping (Task 8).

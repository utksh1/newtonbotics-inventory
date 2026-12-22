# NewtonBotics Lab Inventory — Unified System Design Specification

**Date:** 2026-12-22
**Status:** Draft for final approval (consolidated across earlier drafts + brainstorming decisions)
**Scope:** Multi-surface hosted web application (React frontend + Rust backend + PostgreSQL + Redis), Gmail SMTP transactional email, Google OAuth + Passkeys + magic-link/password auth, authorized lab-PC kiosk mode, inventory & audit engine, and Phase 6 NFC/RF reader adapter boundary.

---

## 1. Purpose & Core Experience

Give a 40+ member robotics club an accurate, low-friction system to track lab components, active loans, overdue items, locked cabinet handovers, consumable estimates, and damage/repair reports.

The product serves two complementary workflows under one hosted application:

1. **Personal Web Portal (Anywhere — laptop, tablet, phone):** Members and admins sign in remotely to browse the catalog (availability, storage locations, photos), inspect their own active rentals, due dates, overdue alerts, request statuses, and history anytime, submit or cancel locked-component requests, report issues, and manage their profile (Passkeys, password).
2. **Lab PC Kiosk (Authorized Lab Browser Only):** Inside the lab, an admin-authorized browser runs a walk-up self-service mode where a card tap (or manual student-ID fallback) opens a short-lived 120-second auto-clearing session for physical open-shelf checkouts, qualifying consumable takes, and submitting returns, as well as locked requests and issue reports.

---

## 2. Goals, Non-Goals & Anti-Goals

### Goals
- **Remote visibility & requests:** Approved members can check their rentals, due dates, and catalog from anywhere, and request locked gear ahead of visiting the lab.
- **Fast lab self-service:** Card tap on the authorized lab PC opens a member's session immediately with zero personal form re-entry and clears personal details automatically after completion or inactivity.
- **Strict physical custody & stock integrity:** Every stock change runs in an atomic PostgreSQL transaction with row-level locks, nonnegative bucket invariants, idempotency replay protection, and append-only movement/audit logs.
- **Safe onboarding & auth:** Remote self-signup supports Google OAuth, Passkeys (WebAuthn), Gmail magic links, and email/password—gated by an onboarding page and explicit admin approval before granting access.
- **Calm, accessible UI:** Desktop mouse/keyboard-first layout that works cleanly on phones/tablets for remote rental checks, featuring light/dark themes, visible focus indicators, non-color status cues, and subtle robotics line art with a placeholder club logo slot.

### Non-Goals (Deferred beyond v1)
- Individual serialized asset tracking on expensive components (quantity tracking only in v1).
- Automatic overdue reminder emails to members (overdue is enforced in-app and tracked by admins with contact notes).
- Delegated cabinet handover permissions for non-admin core team (`USER` role exists in the schema/RBAC layer but denies all admin endpoints in v1).
- Offline checkout when internet connectivity is down (hosted online availability is an accepted trade-off).
- Writing to university-issued ID cards without explicit university authorization.

### Anti-Goals (Failure even if code compiles)
- Allowing an unauthorized internet browser to impersonate a member via the lab-PC manual student-ID fallback.
- Letting remote personal sessions perform open-shelf checkouts, consumable takes, or returns without being on the authorized lab PC.
- Allowing concurrent checkouts or double-clicks to oversell stock or double-record movements.
- Auto-linking an unverified self-signup `studentId` to an existing member's history without admin approval.

---

## 3. Architecture & Stack

> Items marked **`[Our call]`** represent concrete engineering selections made within your chosen stack (`React + Rust + PostgreSQL + Redis`) and remain open to override during design review.

```mermaid
flowchart TD
  Remote["Member / Admin Browser (Anywhere)"] -->|HTTPS| Api["Rust Backend (Axum)"]
  Kiosk["Authorized Lab PC Browser (Kiosk Cookie + Card/Keyboard)"] -->|HTTPS| Api
  Reader["RF/NFC Reader (Phase 6)"] -.->|Keyboard emulation or local bridge| Kiosk
  Api -->|ACID transactions, locks, images| Pg[("PostgreSQL 16")]
  Api -->|Sessions, kiosk TTL, WebAuthn, OAuth state, rate limits, read cache| Redis[("Redis 7")]
  Api -->|TLS SMTP / App Password| Gmail["Gmail SMTP"]
  Api -->|OIDC / OAuth2| Google["Google OAuth"]
```

| Layer | Choice | Responsibility |
| --- | --- | --- |
| **Frontend (`apps/web`)** | React + TypeScript + Vite + Tailwind CSS + `@simplewebauthn/browser` `[Our call]` | Remote member portal, authorized lab-PC kiosk flow, admin dashboard, dual light/dark themes, keyboard navigation, WebAuthn ceremonies, CSV export triggers. |
| **Backend (`apps/api`)** | Rust + `axum` + `tokio` + `sqlx` (`postgres`) + `redis` + `webauthn-rs` + `oauth2` + `lettre` + `argon2` + `tower-http` `[Our call]` | Serves REST API (`/api/*`) and built `apps/web/dist` static SPA under a single origin (`APP_BASE_URL`), enforces auth/RBAC/kiosk-device boundaries, runs atomic PostgreSQL transactions, manages Redis ephemeral state, sends Gmail SMTP mail. |
| **Primary Database** | PostgreSQL 16 | Source of truth for all durable domain entities, constraints, inventory balances, `component_images`, movement/audit journals, idempotency keys, passkeys, and kiosk device authorizations. |
| **Cache & Ephemeral Store** | Redis 7 | Personal auth sessions, 120 s sliding kiosk tap sessions, WebAuthn registration/auth challenges, Google OAuth state/PKCE verifiers, login/email rate-limit buckets, and short-TTL read cache for catalog/overview (explicitly invalidated on mutations). |
| **Email Transport** | Gmail SMTP via `lettre` (`smtp.gmail.com`) | Sends magic-link logins, password reset links, new-admin/user invites, onboarding approval/rejection emails, and admin test emails using a Gmail App Password (`SMTP_USER`, `SMTP_PASS`). |
| **Testing** | Vitest + Testing Library (`apps/web`), Cargo unit/integration tests against real Postgres + Redis (`apps/api`), Playwright (`e2e/`) `[Our call]` | Service invariants, concurrency races, RBAC/kiosk boundaries, UI flows, and production bundle checks. |

### Redis vs. PostgreSQL Boundary `[Our call]`
- **PostgreSQL owns durability & money/stock-equivalent invariants:** inventory balances, stock movements, checkouts, requests, returns, issues, consumption entries, idempotency records, audit logs, users, passkeys, members, cards, kiosk device tokens, magic-link/reset tokens, and `component_images`.
- **Redis owns ephemeral, TTL-bound & cache state:**
  - `sess:<token_hash>` — authenticated personal session (`user_id`, `role`, sliding/absolute expiry, e.g. 7 days for members / 8 hours for admins, or tracked in a per-user set `user_sess:<user_id>` so password resets and account disables revoke every active session immediately).
  - `kiosk_sess:<token_hash>` — walk-up lab kiosk session (`member_id`, `device_id`, default 120 s sliding TTL from `app_settings.kiosk_timeout_seconds`).
  - `webauthn:<ceremony_id>` — 5-minute single-use WebAuthn registration/authentication challenge state.
  - `oauth:<state>` — 10-minute Google OAuth CSRF state + PKCE verifier.
  - `rl:<bucket>:<key>` — sliding-window rate-limit counters for login, magic-link, password-reset, and kiosk identify endpoints.
  - `cache:catalog` & `cache:admin:overview` — optional short-TTL (e.g. 30 s) response cache invalidated synchronously after any inventory/component/checkout/request/return/issue write. Stock-checking paths always read locked rows directly from PostgreSQL—never from Redis.

---

## 4. Roles, Trust Boundaries & Authentication

### 4.1 User Roles & Account Lifecycle
Every personal login account (`user_accounts`) has:
- **Role:**
  - `MEMBER`: Approved standard club member (linked to a `members` record). Can browse catalog, check rentals/history anytime, submit/cancel locked requests, report issues, manage own Passkeys/password, and use physical actions when on the authorized lab PC.
  - `USER`: Reserved for future delegated core-team cabinet permissions. In v1, denied (`403 FORBIDDEN`) on all `/api/admin/*` endpoints; if linked to a `member_id`, retains `MEMBER` capabilities.
  - `ADMIN`: Inventory manager. Full access to `/admin/*` management APIs and dashboard, plus member capabilities if linked to a `member_id`.
- **Account Status:**
  - `INVITED`: An admin-created `ADMIN` or `USER` account awaiting one-time invitation redemption. It has no active session or admin access until redeemed.
  - `UNVERIFIED`: Created via email + password signup (`POST /api/auth/register`) and awaiting `EMAIL_VERIFY` link confirmation before entering `ONBOARDING` or matching a pre-enrolled member (`[Our call]`).
  - `ONBOARDING`: Verified email for the first time (Google OAuth, magic link, or verified password signup) with no matching pre-enrolled member; must complete `/onboarding` (`name`, `studentId`, optional Passkey).
  - `PENDING_APPROVAL`: Onboarding submitted; waiting for an `ADMIN` to approve/link or reject. Cannot access catalog, rentals, requests, or physical actions.
  - `ACTIVE`: Approved and active; full access per role.
  - `REJECTED`: Denied by an admin (sees `rejection_reason` and can edit and resubmit `/onboarding` -> `PENDING_APPROVAL` to fix typos, `[Our call]`).
  - `DISABLED`: Permanently deactivated (all Redis sessions revoked).
  - Allowed transitions are `INVITED -> ACTIVE | DISABLED`, `UNVERIFIED -> ONBOARDING | ACTIVE`, `ONBOARDING -> PENDING_APPROVAL`, `PENDING_APPROVAL -> ACTIVE | REJECTED`, `REJECTED -> PENDING_APPROVAL`, and `ACTIVE -> DISABLED`. Only `POST /api/auth/invite/redeem` may activate `INVITED`; Google OAuth, magic-link login, passkey login, password login, and public signup cannot bypass invitation redemption. Public signup cannot assign `ADMIN` or `USER`; `INVITED` has no authenticated API permissions.

### 4.2 Authentication Methods (Anywhere)
All new accounts use an institutional email address: the domain must be exactly `nst.rishihood.edu.in` or a non-empty subdomain of `rishihood.edu.in` (for example, `robotics.rishihood.edu.in`). The bare `rishihood.edu.in` domain and lookalike suffixes are not allowed. This applies to password, magic-link, and Google sign-up, administrator invitations, and `create_admin`. Email/password sign-up sends a single-use, 15-minute verification link; Google-verified email and redeemed magic/invitation links verify ownership through their provider or token. Existing account sign-in and password reset remain available for accounts created before this restriction.

1. **Google OAuth 2.0 (Authorization Code + PKCE):** Matches `google_sub` first, then verified `email` (replacing any unverified `UNVERIFIED` signup squatting on that email `[Our call]`). If an existing verified `user_accounts` row matches, `google_sub` links to it automatically; otherwise it checks `members.email` for a pre-enrolled `ACTIVE` member (auto-creating an `ACTIVE` `MEMBER` user) or creates an `ONBOARDING` user.
2. **Passkeys (WebAuthn via `webauthn-rs`):** Supported for login (`POST /api/auth/passkey/login/start` + `finish`) once registered. Users can register multiple Passkeys (laptop Touch ID, phone Face ID, USB key) from `/profile` or optionally during onboarding (stored in `passkey_credentials`).
3. **Email Magic Link (`POST /api/auth/magic-link`):** Generates a 32-byte cryptographically random token, stores its SHA-256 hash (`purpose = LOGIN`, 15-minute TTL, single-use) in `auth_tokens`, and emails `${APP_BASE_URL}/auth/magic?token=...` via Gmail SMTP. Because redeeming a magic link proves inbox ownership, a first-time signup matches pre-enrolled `members.email` to activate immediately (just like Google OAuth) or otherwise enters `ONBOARDING`.
4. **Email + Password:** Hashed with `argon2id`. `POST /api/auth/register` records an `UNVERIFIED` registration and emails a single-use 15-minute `EMAIL_VERIFY` token (`POST /api/auth/verify-email`) before activating pre-enrolled links or routing to `/onboarding` (`[Our call]`). Also includes `POST /api/auth/login` (requires `email_verified = true`), `POST /api/auth/forgot-password` (sends `purpose = PASSWORD_RESET` 15-minute single-use magic link via Gmail SMTP), `POST /api/auth/reset-password` (updates password hash and revokes all active `sess:*` entries for that user), and authenticated `POST /api/auth/change-password`.
5. **Anti-enumeration & Rate Limiting `[Our call]`:** `forgot-password` and `magic-link` always return `200 { ok: true }` regardless of whether the email exists. Login, magic-link, and reset endpoints are rate-limited in Redis (e.g. 10 attempts / 15 min per IP + email). In `APP_ENV=development` when `SMTP_PASS` is unset, emails are printed to server stdout instead of failing (tokens are never returned in HTTP responses).
6. **CLI Bootstrap / Emergency Recovery `[Our call]`:** A server CLI binary/command (`cargo run --bin create-admin`) creates or promotes an `ADMIN` account or triggers a reset without default hardcoded passwords.
7. **Admin Invitations `[Our call]`:** `POST /api/admin/users` creates an `INVITED` `ADMIN` or `USER` account and emails a cryptographically random, single-use `INVITE` link bound to that account, expiring after 24 hours. Resending invalidates older unused invite tokens. `POST /api/auth/invite/redeem { token, newPassword }` verifies and consumes the token, sets `email_verified = true`, stores an Argon2id password hash, transitions the account to `ACTIVE`, and issues a personal session. Expired, used, cancelled, or mismatched tokens return `400 INVALID_TOKEN`; invite redemption is rate-limited. Google OAuth or magic-link login matching an `INVITED` account returns `403 ACCOUNT_PENDING` without activating it or creating a duplicate account. An admin may revoke an unredeemed invite or disable an account created by invitation after redemption.

### 4.3 Lab-PC Kiosk Device Authorization & Walk-Up Sessions
- **Device Authorization (`nb_kiosk_device`):**
  - An `ADMIN` signs in on the shared lab PC browser, opens `/admin/settings` (or `/admin/kiosk-setup`), enters a device label (e.g. `"Lab PC Desk"`), and clicks **Authorize this browser as Lab Kiosk** (`POST /api/admin/kiosk-devices`).
  - The server creates a `kiosk_devices` row (storing SHA-256 hash of a 32-byte random device secret, label, `authorized_by_admin_id`, `last_seen_at`, `revoked_at`) and sets a long-lived `HttpOnly`, `SameSite=Lax` (or `Strict`), `Secure` (in HTTPS production) cookie `nb_kiosk_device` (e.g. 1-year expiry, revocable anytime in `/admin/settings`).
- **Walk-Up Identification (`POST /api/kiosk/identify`):**
  - Requires a valid, unrevoked `nb_kiosk_device` cookie (`403 KIOSK_REQUIRED` otherwise).
  - Accepts `{ identifier, mode: "card" | "studentId" }`:
    - `mode: "card"`: Looks up `cards` where `identifier` matches (normalized) and `cards.status = 'ACTIVE'` AND `members.status = 'ACTIVE'`. Replaced/revoked cards or inactive members fail with `404 CARD_NOT_RECOGNIZED`.
    - `mode: "studentId"`: Looks up `members` where `student_id` matches and `members.status = 'ACTIVE'` (works even if a member has no linked card yet or lost their card while active).
  - Starts a 120-second (configurable via `app_settings.kiosk_timeout_seconds`) sliding session in Redis (`kiosk_sess:<hash>`) and sets cookie `nb_kiosk`.
  - Ends immediately via `POST /api/kiosk/session/end` (or when the frontend inactivity timer fires on completion, cancel, or idle timeout), wiping all rendered member data from the lab PC screen.
  - A kiosk session **never** grants admin privileges (`401`/`403` on `/api/admin/*`) and `POST /api/kiosk/simulate-tap` exists **only** in non-production dev builds.
- **Coexistence & Cleanup of `nb_session` vs `nb_kiosk` `[Our call]`:**
  - Opening `/kiosk`, calling `POST /api/kiosk/identify`, calling `POST /api/kiosk/session/end`, or clicking "Return to Kiosk" from `/admin` **revokes and clears any active `nb_session`** on that browser so an admin's or member's personal session can never linger on the shared walk-up PC.
  - Because `identify` clears `nb_session`, `nb_kiosk` and `nb_session` never coexist during walk-up use. If an admin signs into `/admin/login` on the lab PC for maintenance, they use `nb_session` for `/admin/*` and click "Return to Kiosk" (revoking `nb_session`) when stepping away.
- **Physical Action Gate:**
  - `POST /api/checkouts`, `POST /api/consumption`, `POST /api/returns`, and `POST /api/returns/locked` **require** a valid `nb_kiosk_device` cookie alongside a valid acting member session (`nb_kiosk`, or an `ACTIVE` `nb_session` on that `nb_kiosk_device` browser with `nb_kiosk` taking precedence if both ever existed). Any call without `nb_kiosk_device` returns `403 KIOSK_REQUIRED`.
  - `POST /api/admin/requests/:id/confirm` and `POST /api/admin/returns/:id/accept` also require a valid `nb_kiosk_device` cookie because they confirm a physical transfer. They still require an active `ADMIN` session. Remote admins may inspect and reject requests/returns but cannot record a handover or physical acceptance remotely.
  - Remote browsers (without `nb_kiosk_device`) can call catalog reads, `GET /api/me/*` (rentals, requests, returns, history), `POST /api/requests`, `POST /api/requests/:id/cancel`, `POST /api/issues`, and `/api/auth/*` profile endpoints.

- **Kiosk privacy:** Kiosk pages and all `/api/kiosk/*` and member-specific kiosk responses use `Cache-Control: no-store`. Kiosk member data lives only in in-memory UI state, is cleared on navigation, logout, session end, failed refresh, and timeout, and is never written to local storage. After an action is submitted, cancelled, or explicitly finished, show a generic receipt only, end the member session, and return to `/kiosk`; another action requires a new tap/identification. Browser back/forward must not restore member data.

### 4.4 Onboarding, Admin Approval & Deactivation Rules
- When an `ONBOARDING` (or `REJECTED` resubmitting) user submits `POST /api/onboarding { name, studentId }`, the backend sets `pending_name`, `pending_student_id`, clears `rejection_reason`, and sets `account_status = 'PENDING_APPROVAL'`. It **never** auto-merges into an existing `members` row on unverified `studentId` input.
- In `/admin/members` ("Pending Signups"), an `ADMIN` views pending accounts (with a conflict flag if `pending_student_id` already exists on an enrolled `Member`):
  - **Approve as new member:** Creates `Member(name, student_id, email, status = ACTIVE)`, links `user_accounts.member_id`, sets `account_status = ACTIVE`, optional card link, sends Gmail approval email, writes `AuditLog`.
  - **Approve & link to existing unlinked member:** Links `user_accounts.member_id` to an existing `Member` (e.g. a member originally enrolled at the lab desk without an email), sets `Member.email`, sets `account_status = ACTIVE`, sends Gmail approval email, writes `AuditLog`.
  - **Reject:** Sets `account_status = REJECTED` with `rejection_reason`, sends Gmail rejection email, writes `AuditLog`.
- **Member Deactivation (`POST /api/admin/members/:id/deactivate`):**
  - Blocked (`409 STATE_CONFLICT`) if the member has any `OPEN` checkout with outstanding quantity or any `PENDING` locked return. An admin must accept/reject pending returns and settle loans first.
  - On success, deactivation sets `members.status = 'INACTIVE'`, revokes all active cards, cancels pending locked requests, disables linked accounts, revokes all personal and kiosk sessions, and writes an `AuditLog`. Auth middleware checks that the account remains `ACTIVE`; if Redis revocation fails, this database check denies access and revocation is retried.

---

## 5. Inventory Model, Workflows & Business Rules

### 5.1 Stock Buckets & Invariants
For every `RETURNABLE` component, PostgreSQL enforces:
- `available >= 0`, `borrowed >= 0`, `damaged >= 0`, `other_unavailable >= 0`, `owned >= 0`
- `owned = available + borrowed + damaged + other_unavailable`
- Every unit is counted in exactly one bucket.
- Every `CONSUMABLE` component must have `storage_type = OPEN` (`CHECK (tracking_mode != 'CONSUMABLE' OR storage_type = 'OPEN')`); only `RETURNABLE` components can use `LOCKED` storage.
- Integer quantities only, measured in each component's declared `unit` (e.g. `pieces`, `cm`, `m`).
- Every stock mutation writes `inventory_balances` and append-only `stock_movements` (plus `audit_logs` for admin actions) inside the **same** PostgreSQL transaction, locking balance rows in sorted `component_id` order (`SELECT ... FOR UPDATE`).
- Every checkout-item mutation (return submission/decision, write-off) locks affected `checkout_items` in sorted ID order before pending return rows and then locks inventory balances in sorted `component_id` order. This prevents concurrent operations from exceeding the loan quantity or counting pending returns twice.
- Stock changes have explicit meanings: `RECEIVE` increases `available` and `owned`; `RECLASSIFY` moves quantity between `available`, `damaged`, and `other_unavailable` without changing `owned`; `COUNT_CORRECTION` applies a signed quantity delta to one of those three buckets and applies the same delta to `owned`. Neither adjustment operation can mutate `borrowed`; lost borrowed items use loan write-off.
- New component stock enters through a `RECEIVE` movement. Physical count corrections use `COUNT_CORRECTION`; a production balance is never initialized or edited outside a journaled transaction.

| Operation | Effect on Buckets |
| --- | --- |
| **Receive stock** (Admin) | `available +N`, `owned +N` |
| **Admin adjustment / physical count reconciliation** (Admin, reason mandatory) | Adjusts `available`/`damaged`/`other_unavailable` + `owned` (preserving invariant; `borrowed` unchanged) |
| **Open checkout** (Authorized Lab PC) | `available -N`, `borrowed +N` |
| **Locked request submission** (Lab PC or Remote) | **No stock change** (requests do not reserve stock) |
| **Locked request handover confirmation** (Admin, whole request atomically) | `available -N`, `borrowed +N` |
| **Open working return** (Authorized Lab PC) | `borrowed -W`, `available +W` |
| **Open damaged return** (Authorized Lab PC) | `borrowed -D`, `damaged +D`, auto-creates `IssueReport(OPEN)` |
| **Locked return submission** (Authorized Lab PC) | **No stock change** (`ReturnEntry` created as `PENDING`; pending qty cannot be submitted twice) |
| **Locked return acceptance** (Admin, physical condition) | `borrowed -(W+D)`, `available +W`, `damaged +D` (+ auto `IssueReport(OPEN)` if `D > 0`) |
| **Locked return rejection** (Admin, reason mandatory) | **No stock change** (`ReturnEntry` marked `REJECTED`; member may resubmit) |
| **Loan write-off / lost settlement** (Admin, reason mandatory) | `borrowed -N`, `owned -N`, updates `written_off_quantity`, closes checkout when resolved |
| **Qualifying consumable take** (`>= consumption_threshold`, Authorized Lab PC) | `available -N`, `owned -N` (no loan created) |
| **Issue report** (Lab PC or Remote) | **No stock change** (does not return a borrowed item) |
| **Repair** (Admin, reason/note) | `damaged -N`, `available +N` (`owned` unchanged) |
| **Disposal** (Admin, reason mandatory) | `damaged` or `other_unavailable -N`, `owned -N` |

### 5.2 Unified Basket & Review Flow
- **Browse (`/` / `/browse`):** Search/filter active components by keyword, category, storage type (`OPEN` / `LOCKED`), and tracking mode (`RETURNABLE` / `CONSUMABLE`), showing thumbnail photo (or SVG category placeholder), available quantity + unit, storage location, and `Locked` / `Consumable (min N)` badges.
- **Unified Basket & Review:** Members add open returnables, locked returnables, and qualifying consumables (`quantity >= consumption_threshold`) into one basket. The Review screen renders them in up to three distinct cards:
  1. **Open Checkout** *(Lab PC only — disabled remotely with notice)*
  2. **Locked Requests** *(Available anywhere; explains "a request does not reserve stock or grant handover until confirmed by the inventory manager")*
  3. **Consumables** *(Lab PC only — disabled remotely with notice)*
- **Sequential Submission `[Our call]`:** Clicking **Submit** executes each enabled group sequentially with its own client-generated `idempotency_key` (`POST /api/checkouts`, `POST /api/requests`, `POST /api/consumption`). Any group that succeeds is removed from the basket and its reference (`CHK-…`, `REQ-…`, `CON-…`) appears on the Confirmation screen; if a group fails (e.g. `STOCK_CONFLICT`), only that group stays in the basket with the exact error so the member can correct quantities without losing or duplicating the others.
- A group keeps the same idempotency key until the server returns a definitive success or rejection. An uncertain network result is retried with the same key and payload; editing that group's payload creates a new key. Only the opaque key is retained for an in-progress kiosk submission, never member details or basket contents.

### 5.3 Overdue Tracking, Blocking & Write-Offs
- Every checkout stamps `due_at = now() + default_loan_days` (stored in `app_settings`, default `"14"`, admin-configurable 1–365 days).
- Overdue status is computed at read time (`checkout.status = 'OPEN'` AND `due_at < now()` AND `checked_out_quantity - returned_working_quantity - returned_damaged_quantity - written_off_quantity > 0`).
- **Overdue Block:** If a member has any overdue outstanding item, `POST /api/checkouts`, `POST /api/requests`, and `POST /api/consumption` reject with `409 OVERDUE_LOANS_BLOCK`. Returns (`POST /api/returns`, `POST /api/returns/locked`) and issue reports (`POST /api/issues`) remain permitted.
- **Overdue Check on Handover Confirmation:** `POST /api/admin/requests/:id/confirm` rechecks the requester's overdue status inside the transaction and rejects by default with `409 OVERDUE_LOANS_BLOCK`. The admin dashboard warns when a requester is overdue and lets an admin pass `{ overrideOverdue: true, overrideReason }` (non-empty reason logged in `audit_logs` as `OVERDUE_HANDOVER_OVERRIDE`).
- **Admin Loan Write-Off:** For lost or unrecoverable items, `POST /api/admin/checkouts/:checkoutItemId/write-off` (`{ quantity, reason, idempotencyKey }`) validates `quantity <= outstanding` (minus pending locked returns), reduces `borrowed` and `owned`, increments `written_off_quantity`, logs `StockMovement(type = 'DISPOSAL', source_type = 'WRITE_OFF')` + `AuditLog(action = 'LOAN_WRITE_OFF')`, and closes the `Checkout` when no outstanding units remain.
- **Solo Admin Self-Approval `[Our call]`:** An `ADMIN` who also holds a `member_id` is permitted to confirm or accept their own locked requests/returns (recorded in `audit_logs`) so a single-admin lab never deadlocks.
- **Admin Overdue View (`/admin/overdue`):** Lists all overdue lines (`member`, `student_id`, `email`, `checkout_reference`, `component`, `outstanding_qty`, `due_at`, `days_overdue`), supports CSV export, loan write-off, and logs admin contact notes into `audit_logs` (`action = 'OVERDUE_CONTACT'`). No automatic emails.

### 5.4 Component Photos & CSV Exports
- **Component Images (`component_images` in PostgreSQL `[Our call]`):**
  - `POST /api/admin/components/:id/image` accepts multipart upload (`PNG`, `JPEG`, or `WebP`, max 2 MB), verifies file magic bytes server-side (not just extension/Content-Type), computes SHA-256 `etag`, and upserts into `component_images`.
  - `DELETE /api/admin/components/:id/image` removes the photo so the component falls back to its placeholder.
  - `GET /api/components/:id/image` serves bytes with `Content-Type`, `ETag`, `Cache-Control`, and `X-Content-Type-Options: nosniff`.
  - Storing photos directly in PostgreSQL keeps deployments stateless (no S3 bucket or persistent host disk volume required) and ensures `pg_dump` backups automatically include images.
- **CSV Exports:**
  - `GET /api/admin/export/inventory.csv`, `GET /api/admin/export/transactions.csv`, and `GET /api/admin/export/overdue.csv` (`ADMIN` only).
  - Applies spreadsheet formula-injection protection (prefixing leading `=`, `+`, `-`, `@`, `\t`, `\r` values cleanly).

- **Component lifecycle:** Inactive categories/components disappear from browse and cannot be used in new checkouts, consumption, or requests. Deactivation is blocked while the component has outstanding loans or pending locked requests/returns. Historical records remain visible and referentially intact.

### 5.5 Idempotency, State Transitions & Error Contract
- **Idempotency (`idempotency_keys`):** Keyed by `(scope, key)` where `scope` identifies `(actor_type, actor_id, operation)`. Same `(scope, key)` + matching SHA-256 payload hash replays the stored status + JSON receipt; same `(scope, key)` + different payload hash returns `409 IDEMPOTENCY_CONFLICT`.
- **State Machines:**
  - `Request.status`: `PENDING -> CONFIRMED | REJECTED | CANCELLED` (only owning member cancels `PENDING`; admin confirms/rejects whole request atomically with `WHERE status = 'PENDING'`; insufficient stock leaves request `PENDING` and returns `409 STOCK_CONFLICT`).
  - `ReturnEntry.status`: Open returns enter directly as `ACCEPTED` (`decided_by_admin_id = null`, `decided_at = now()`); locked returns enter as `PENDING -> ACCEPTED | REJECTED` (admin accepts actual working/damaged counts or rejects with mandatory reason). Pending quantities count against outstanding returnable quantity so they cannot be submitted twice.
  - `Checkout.status`: `OPEN -> CLOSED` automatically when every `checkout_item` has `checked_out_quantity - returned_working_quantity - returned_damaged_quantity - written_off_quantity == 0`.
  - `IssueReport.status`: `OPEN -> UNDER_REVIEW -> RESOLVED` (retaining timestamped admin resolution notes).
- **Idempotent transactional ordering:** A mutation claims/replays its idempotency key in the same PostgreSQL transaction as its domain writes. A committed mutation and its stored receipt are atomic; a rolled-back mutation leaves no replay record. Multi-line operations lock checkout items by ID, then pending return entries by ID, then inventory balances by component ID. A repeated transition returns the original receipt where its idempotency key matches, otherwise the state conflict is returned.
- **Error Envelope:** All API errors return `{ error: { code, message } }` with HTTP `400` (validation, `BELOW_THRESHOLD`, `INVALID_TOKEN`), `401` (`UNAUTHENTICATED`, `SESSION_EXPIRED`, `INVALID_CREDENTIALS`), `403` (`FORBIDDEN`, `KIOSK_REQUIRED`, `ACCOUNT_PENDING`, `ACCOUNT_REJECTED`), `404` (`NOT_FOUND`, `CARD_NOT_RECOGNIZED`), `409` (`STOCK_CONFLICT`, `STATE_CONFLICT`, `IDEMPOTENCY_CONFLICT`, `OVERDUE_LOANS_BLOCK`, `RETURN_EXCEEDS_OUTSTANDING`), `429` (`RATE_LIMITED`).

---

## 6. Data Model (PostgreSQL)

- `user_accounts`: `id`, `email` (canonical lowercase trimmed value, unique), `email_verified` (`bool`), `name`, `role` (`MEMBER | USER | ADMIN`), `account_status` (`INVITED | UNVERIFIED | ONBOARDING | PENDING_APPROVAL | ACTIVE | REJECTED | DISABLED`), `password_hash?`, `google_sub?` (unique where not null), `pending_name?`, `pending_student_id?`, `rejection_reason?`, `member_id?` (unique FK -> `members.id`), `created_at`, `updated_at`.
- `passkey_credentials`: `id`, `user_id` (FK), `credential_id` (unique bytea), `public_key_cbor` (bytea), `counter`, `transports` (text[]), `label`, `created_at`, `last_used_at?`.
- `auth_tokens`: `id`, `purpose` (`EMAIL_VERIFY | LOGIN | PASSWORD_RESET | INVITE`), `email`, `user_id?`, `token_hash` (unique), `expires_at`, `used_at?`, `created_at`.
- `kiosk_devices`: `id`, `label`, `token_hash` (unique), `authorized_by_admin_id`, `created_at`, `last_seen_at?`, `revoked_at?`.
- `members`: `id`, `name`, `student_id` (trimmed canonical value, unique), `email?` (canonical lowercase trimmed value, unique where not null), `status` (`ACTIVE | INACTIVE`), `created_at`, `updated_at`.
- `cards`: `id`, `member_id` (FK), `identifier` (canonical uppercase value after trimming whitespace and removing colons/control bytes; 1–128 characters), `status` (`ACTIVE | REPLACED | REVOKED`), `enrolled_at`, `replaced_at?`. Partial unique index: `UNIQUE (identifier) WHERE status = 'ACTIVE'`. Enrollment and kiosk lookup call the same normalization function.
- `categories`: `id`, `name` (unique), `active`.
- `components`: `id`, `category_id` (FK), `name`, `description`, `location`, `unit`, `tracking_mode` (`RETURNABLE | CONSUMABLE`), `storage_type` (`OPEN | LOCKED`), `CHECK (tracking_mode != 'CONSUMABLE' OR storage_type = 'OPEN')`, `low_stock_threshold` (`>= 0`), `consumption_threshold?` (`> 0` when consumable), `active`, `created_at`, `updated_at`.
- `component_images`: `component_id` (PK/FK), `mime_type`, `bytes` (bytea), `sha256`, `updated_at`.
- `inventory_balances`: `component_id` (PK/FK), `available`, `borrowed`, `damaged`, `other_unavailable`, `owned` (`CHECK` all `>= 0` and `owned = available + borrowed + damaged + other_unavailable`).
- `requests` & `request_items`: `id`, `reference` (`REQ-…`, unique), `member_id`, `status`, `rejection_reason?`, `decided_by_admin_id?`, `decided_at?`, `linked_checkout_id?`, `created_at`; `request_items` (`request_id`, `component_id`, `quantity > 0`).
- `checkouts` & `checkout_items`: `id`, `reference` (`CHK-…`, unique), `member_id`, `status` (`OPEN | CLOSED`), `due_at`, `created_at`, `closed_at?`; `checkout_items` (`checkout_id`, `component_id`, `checked_out_quantity > 0`, `returned_working_quantity >= 0`, `returned_damaged_quantity >= 0`, `written_off_quantity >= 0`, check `returned_working_quantity + returned_damaged_quantity + written_off_quantity <= checked_out_quantity`).
- `return_entries`: `id`, `reference` (`RET-…`, unique), `checkout_item_id`, `working_quantity >= 0`, `damaged_quantity >= 0` (check `working + damaged > 0`), `accepted_working_quantity?`, `accepted_damaged_quantity?`, `status` (`PENDING | ACCEPTED | REJECTED`), `note?`, `rejection_reason?`, `submitted_by_actor`, `decided_by_admin_id?`, `created_at`, `decided_at?`. Accepted locked returns retain submitted quantities and record actual accepted working/damaged quantities separately so corrections do not rewrite the submission history.
- `issue_reports`: `id`, `component_id`, `member_id`, `checkout_item_id?`, `description`, `status` (`OPEN | UNDER_REVIEW | RESOLVED`), `resolution_notes` (JSONB array of `{ at, adminId, adminName, status, note }`), `created_at`, `updated_at`.
- `consumption_entries`: `id`, `reference` (`CON-…`, unique), `member_id`, `component_id`, `quantity > 0`, `unit`, `created_at`.
- `stock_movements`: `id`, `component_id`, `movement_type` (`RECEIVE | RECLASSIFY | COUNT_CORRECTION | CHECKOUT | RETURN | CONSUME | REPAIR | DISPOSAL`), `available_delta`, `borrowed_delta`, `damaged_delta`, `other_unavailable_delta`, `owned_delta`, `source_type?`, `source_id?`, `actor_type`, `actor_id`, `reason?`, `created_at`. Initial stock is represented by `RECEIVE`; physical count corrections use `COUNT_CORRECTION`.
- `audit_logs`: `id`, `actor_type`, `actor_id`, `action`, `target`, `reason?`, `metadata` (JSONB), `created_at`.
- `app_settings`: `key` (PK), `value` (`default_loan_days = "14"`, `kiosk_timeout_seconds = "120"`).
- `idempotency_keys`: `scope`, `key`, `payload_hash`, `status_code`, `response_json`, `created_at`, PK `(scope, key)`. Insert/replay and domain mutation commit or roll back together.

---

## 7. Surface & Route Map

### Public / Auth / Onboarding Routes (Anywhere)
- `/login` — Email+password sign-in, "Continue with Google", "Sign in with Passkey", "Email me a magic link", "Forgot password?", and "Create account".
- `/register`, `/auth/magic`, `/auth/reset-password`, `/auth/invite`, `/auth/google/callback` — Registration, token redemption, password reset, invited-account activation, OAuth callback.
- `/onboarding` — First-time `Name` + `Student ID` + optional Passkey registration; `/pending` waiting screen when `PENDING_APPROVAL`.

### Member Routes (Anywhere when signed in; Physical actions require Kiosk)
- `/my` (Member Portal home) — Rentals summary with due dates & overdue banner, pending/rejected locked requests, pending/rejected locked returns, issue reports, and quick links to Browse, Requests, Issues, Profile.
- `/browse` — Catalog search/filters, component photos/placeholders, storage/consumable badges, basket.
- `/review` — Grouped Open Checkout (Lab PC only), Locked Request (Anywhere), Consumables (Lab PC only) with sequential submission and confirmation references.
- `/requests` — View and cancel own pending locked requests.
- `/returns` — Lab PC only: submit open partial returns and pending locked returns with working/damaged counts and damage notes (remotely shows read-only status + lab PC instruction).
- `/issues` — Report component fault (optional link to the member's active borrowed item), and view own issue status and admin resolution notes.
- `/profile` — Manage Passkeys (add/rename/delete), change password, inspect linked card/member info.

### Lab-PC Kiosk Routes (Authorized Kiosk Browser Only)
- `/kiosk` — Welcome screen with NewtonBotics branding, card tap listener (plus dev-only simulate control), manual student-ID fallback, and theme toggle.
- `/kiosk/home` — Walk-up member overview (name, student ID, active rentals/overdue warning) with Take, Return, Report, and End Session controls on a 120 s inactivity reset timer.

### Admin Dashboard Routes (`/admin/*`, `ADMIN` role only)
- `/admin` (`Overview`) — Totals (available, borrowed, damaged), low stock, pending signups, pending locked requests, pending locked returns, overdue count, unresolved issues, recent activity.
- `/admin/inventory` — Category & component CRUD, image upload/removal, receive/adjust stock with mandatory reason, consumable estimate badges, CSV export.
- `/admin/members` — Enrolled members, card link/replace/revoke, member borrowing history, AND **Pending Account Approvals** queue (approve new / link existing / reject with reason).
- `/admin/requests` — Review pending locked requests; reject remotely or confirm the whole physical handover only on an authorized lab kiosk browser.
- `/admin/returns` — Inspect pending locked returns; reject remotely or accept actual physical condition only on an authorized lab kiosk browser.
- `/admin/overdue` — Overdue loans list, contact note logging, CSV export.
- `/admin/reports` — Filter issues, add notes, resolve, trigger repair/disposal movements.
- `/admin/transactions` & `/admin/reconciliation` — Full movement/checkout history (including deactivated members/components), CSV export, balance-vs-journal consistency check, reasoned physical count reconciliation.
- `/admin/settings` — `default_loan_days` & `kiosk_timeout_seconds`, authorized kiosk browser management (authorize this browser / revoke existing devices), admin/user accounts (`ADMIN` / `USER`) + Gmail SMTP invites, and **Send test email**.

---

## 8. API Endpoint Outline

| Group | Endpoints |
| --- | --- |
| **Health** | `GET /api/health` (checks DB + Redis reachability) |
| **Auth & Onboarding** | `POST /api/auth/register`, `POST /api/auth/verify-email`, `POST /api/auth/login`, `POST /api/auth/logout`, `GET /api/auth/me`, `POST /api/auth/magic-link`, `POST /api/auth/magic-link/redeem`, `POST /api/auth/forgot-password`, `POST /api/auth/reset-password`, `POST /api/auth/change-password`, `POST /api/auth/invite/redeem`, `GET /api/auth/google/start`, `GET /api/auth/google/callback`, `POST /api/auth/passkey/login/start`, `POST /api/auth/passkey/login/finish`, `POST /api/auth/passkey/register/start`, `POST /api/auth/passkey/register/finish`, `DELETE /api/auth/passkey/:id`, `POST /api/onboarding` |
| **Kiosk** | `GET /api/kiosk/status` (checks if browser holds valid `nb_kiosk_device`), `POST /api/kiosk/identify`, `POST /api/kiosk/session/end`, *(dev only)* `POST /api/kiosk/simulate-tap` |
| **Catalog & Member** | `GET /api/components`, `GET /api/components/:id/image`, `GET /api/me/borrowings`, `GET /api/me/requests`, `GET /api/me/returns`, `GET /api/me/issues`, `GET /api/me/history`, `POST /api/requests`, `POST /api/requests/:id/cancel`, `POST /api/issues`, *(kiosk-gated)* `POST /api/checkouts`, `POST /api/consumption`, `POST /api/returns`, `POST /api/returns/locked` |
| **Admin** | `GET /api/admin/overview`, `GET/POST/PATCH /api/admin/categories`, `GET/POST/PATCH /api/admin/components`, `POST/DELETE /api/admin/components/:id/image`, `POST /api/admin/stock-adjustments`, `POST /api/admin/checkouts/:checkoutItemId/write-off`, `GET/POST/PATCH /api/admin/members`, `POST /api/admin/members/:id/cards`, `POST /api/admin/cards/:id/replace`, `POST /api/admin/members/:id/deactivate`, `GET /api/admin/signups`, `POST /api/admin/signups/:id/approve`, `POST /api/admin/signups/:id/reject`, `GET /api/admin/requests`, `POST /api/admin/requests/:id/confirm`, `POST /api/admin/requests/:id/reject`, `GET /api/admin/returns`, `POST /api/admin/returns/:id/accept`, `POST /api/admin/returns/:id/reject`, `GET /api/admin/overdue`, `POST /api/admin/overdue/notes`, `GET/PATCH /api/admin/issues`, `POST /api/admin/repairs`, `POST /api/admin/disposals`, `GET /api/admin/transactions`, `GET /api/admin/reconciliation/:componentId`, `GET /api/admin/export/{inventory,transactions,overdue}.csv`, `GET/PATCH /api/admin/settings`, `GET/POST/DELETE /api/admin/kiosk-devices`, `GET/POST /api/admin/users`, `PATCH /api/admin/users/:id`, `POST /api/admin/users/:id/invite/{resend,cancel}`, `POST /api/admin/test-email` |

---

## 9. Security, Deployment & Phase 6 Hardware Boundary

- **Hosted Deployment (HTTPS required):** Production runs behind TLS (`APP_BASE_URL` sets WebAuthn `rpID`/origin and Google OAuth redirect URI). Cookies use `HttpOnly`, `Secure`, explicit `Path`, and bounded `Max-Age`; `nb_session` has a 7-day member / 8-hour admin absolute lifetime with a sliding Redis expiry capped by that lifetime. `nb_kiosk` uses the configured 30–600 second sliding timeout; `nb_kiosk_device` is long-lived but revocable. `SameSite=Lax` is used on `nb_session` for OAuth redirect compatibility; `SameSite=Strict` is used on kiosk cookies. `X-Requested-With` CSRF protection applies to cookie-authenticated state changes. Kiosk responses/pages use `Cache-Control: no-store`.
- **Secrets (`never committed`):** `DATABASE_URL`, `REDIS_URL`, `SESSION_SECRET`, `APP_BASE_URL`, `GOOGLE_CLIENT_ID`, `GOOGLE_CLIENT_SECRET`, `SMTP_HOST` (`smtp.gmail.com`), `SMTP_PORT`, `SMTP_USER`, `SMTP_PASS` (Gmail App Password), `SMTP_FROM`.
- **Backups & Verification:** Automated off-site PostgreSQL backups (`pg_dump`) include all inventory history and `component_images`; restore verification is part of Phase 7 pilot acceptance.
- **Operations targets:** Before production pilot, record backup encryption and retention, recovery point objective, recovery time objective, restore owner, alerting for backup failures, and a successful restore timestamp in `docs/operations/backup-restore.md`.
- **Phase 6 Reader Integration:** Run the read-only keyboard-emulation diagnostic first on the lab PC with real university cards (no unauthorized card writes). Implement `CardReader` adapter (`keyboardReader` or origin-restricted local bridge) delivering normalized identifiers to `POST /api/kiosk/identify`, keeping manual `studentId` entry on the authorized lab PC as the permanent fallback.

---

## 10. Resolved Decisions & What's Left to the Builder

### Settled in Brainstorming
1. **Stack:** React (Vite + Tailwind) frontend, Rust backend (`axum` + `sqlx` + `tokio`), PostgreSQL primary DB, Redis cache & ephemeral session/rate-limit/challenge store.
2. **Hosted + Remote + Lab PC split:** Remote logins anywhere can view rentals/due dates/catalog, submit/cancel locked requests, report issues, and manage Passkeys/password; physical open checkouts, consumable takes, and submitting returns require the admin-authorized lab-PC kiosk browser cookie.
3. **Onboarding & Auth:** Google OAuth, Passkeys (WebAuthn), Gmail SMTP magic links, and email/password. First-time signups complete Onboarding (`Name`, `Student ID`, optional Passkey) and wait in `PENDING_APPROVAL` until an admin approves/links or rejects. Pre-enrolled verified emails skip approval.
4. **Gmail SMTP:** Pre-configured for Gmail + App Password (`SMTP_USER`/`SMTP_PASS`), used for magic-link login, password reset, new-admin/user invites, approval/rejection notices, and admin test email.
5. **Images & Exports:** Direct component image file uploads stored in Postgres `component_images` (`<= 2 MB`), plus CSV exports on Inventory, Transactions, and Overdue.
6. **Consumables & Overdue:** `CONSUMABLE` items are `OPEN` storage only in v1; unified Browse -> Review basket submits open/locked/consumable groups sequentially with distinct references; overdue blocks checkouts, locked requests, and tracked consumables (`OVERDUE_LOANS_BLOCK`) while allowing returns and issue reports.
7. **Loan Write-Offs, Deactivation & Handover Overrides:** Admins can write off unrecoverable/lost loan lines (`borrowed -N, owned -N`) with a mandatory reason; member deactivation requires zero open loans (and cancels pending requests/returns + disables linked remote login); handover confirmation blocks overdue requesters by default with a logged admin override option.
8. **Core Inventory Rules:** Whole-request confirmation (no reservation), pending locked returns, quantity-only tracking in v1, 14-day default loan duration, 120 s kiosk timeout, light/dark themes, `ADMIN`/`USER`/`MEMBER` roles (`USER` denies admin routes in v1).

### Left to the Builder (when planning & implementing)
- Exact concrete Tailwind color palette and robotics SVG illustration assets within the calm, high-contrast direction.
- Exact Rust module layout, SQLx migration file organization, Docker Compose local development services (`postgres:16`, `redis:7`), and Playwright/Cargo test harness wiring.
- Exact pagination defaults, toast/banner copy, and email HTML/plain-text templates.

CREATE TYPE user_role AS ENUM ('MEMBER', 'USER', 'ADMIN');
CREATE TYPE account_status AS ENUM ('INVITED', 'UNVERIFIED', 'ONBOARDING', 'PENDING_APPROVAL', 'ACTIVE', 'REJECTED', 'DISABLED');
CREATE TYPE token_purpose AS ENUM ('EMAIL_VERIFY', 'LOGIN', 'PASSWORD_RESET', 'INVITE');
CREATE TYPE member_status AS ENUM ('ACTIVE', 'INACTIVE');
CREATE TYPE card_status AS ENUM ('ACTIVE', 'REPLACED', 'REVOKED');
CREATE TYPE tracking_mode AS ENUM ('RETURNABLE', 'CONSUMABLE');
CREATE TYPE storage_type AS ENUM ('OPEN', 'LOCKED');
CREATE TYPE request_status AS ENUM ('PENDING', 'CONFIRMED', 'REJECTED', 'CANCELLED');
CREATE TYPE checkout_status AS ENUM ('OPEN', 'CLOSED');
CREATE TYPE return_status AS ENUM ('PENDING', 'ACCEPTED', 'REJECTED');
CREATE TYPE issue_status AS ENUM ('OPEN', 'UNDER_REVIEW', 'RESOLVED');
CREATE TYPE movement_type AS ENUM ('RECEIVE', 'RECLASSIFY', 'COUNT_CORRECTION', 'CHECKOUT', 'RETURN', 'CONSUME', 'REPAIR', 'DISPOSAL');

CREATE TABLE members (
    id UUID PRIMARY KEY,
    name TEXT NOT NULL CHECK (length(btrim(name)) > 0),
    student_id TEXT NOT NULL UNIQUE CHECK (student_id = btrim(student_id) AND student_id <> ''),
    email TEXT CHECK (email IS NULL OR (email = lower(btrim(email)) AND email <> '')),
    status member_status NOT NULL DEFAULT 'ACTIVE',
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE UNIQUE INDEX members_email_uidx ON members (email) WHERE email IS NOT NULL;

CREATE TABLE user_accounts (
    id UUID PRIMARY KEY,
    email TEXT NOT NULL UNIQUE CHECK (email = lower(btrim(email)) AND email <> ''),
    email_verified BOOLEAN NOT NULL DEFAULT false,
    name TEXT NOT NULL DEFAULT '',
    role user_role NOT NULL DEFAULT 'MEMBER',
    account_status account_status NOT NULL DEFAULT 'UNVERIFIED',
    password_hash TEXT,
    google_sub TEXT,
    pending_name TEXT,
    pending_student_id TEXT,
    rejection_reason TEXT,
    member_id UUID UNIQUE REFERENCES members(id),
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    CHECK (pending_student_id IS NULL OR (pending_student_id = btrim(pending_student_id) AND pending_student_id <> ''))
);
CREATE UNIQUE INDEX user_accounts_google_sub_uidx ON user_accounts (google_sub) WHERE google_sub IS NOT NULL;

CREATE TABLE passkey_credentials (
    id UUID PRIMARY KEY,
    user_id UUID NOT NULL REFERENCES user_accounts(id) ON DELETE CASCADE,
    credential_id BYTEA NOT NULL UNIQUE,
    public_key_cbor BYTEA NOT NULL,
    counter BIGINT NOT NULL DEFAULT 0 CHECK (counter >= 0),
    transports TEXT[] NOT NULL DEFAULT '{}',
    label TEXT NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    last_used_at TIMESTAMPTZ
);
CREATE INDEX passkey_credentials_user_idx ON passkey_credentials (user_id);

CREATE TABLE auth_tokens (
    id UUID PRIMARY KEY,
    purpose token_purpose NOT NULL,
    email TEXT NOT NULL CHECK (email = lower(btrim(email)) AND email <> ''),
    user_id UUID REFERENCES user_accounts(id) ON DELETE CASCADE,
    token_hash TEXT NOT NULL UNIQUE,
    expires_at TIMESTAMPTZ NOT NULL,
    used_at TIMESTAMPTZ,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE INDEX auth_tokens_email_purpose_idx ON auth_tokens (email, purpose, expires_at);

CREATE TABLE kiosk_devices (
    id UUID PRIMARY KEY,
    label TEXT NOT NULL CHECK (length(btrim(label)) > 0),
    token_hash TEXT NOT NULL UNIQUE,
    authorized_by_admin_id UUID NOT NULL REFERENCES user_accounts(id),
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    last_seen_at TIMESTAMPTZ,
    revoked_at TIMESTAMPTZ
);

CREATE TABLE cards (
    id UUID PRIMARY KEY,
    member_id UUID NOT NULL REFERENCES members(id),
    identifier TEXT NOT NULL CHECK (
        identifier = upper(btrim(identifier))
        AND length(identifier) BETWEEN 1 AND 128
        AND position(':' IN identifier) = 0
        AND identifier !~ '[[:cntrl:]]'
    ),
    status card_status NOT NULL DEFAULT 'ACTIVE',
    enrolled_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    replaced_at TIMESTAMPTZ
);
CREATE UNIQUE INDEX cards_active_identifier_uidx ON cards (identifier) WHERE status = 'ACTIVE';
CREATE INDEX cards_member_status_idx ON cards (member_id, status);

CREATE TABLE categories (
    id UUID PRIMARY KEY,
    name TEXT NOT NULL UNIQUE CHECK (name = btrim(name) AND name <> ''),
    active BOOLEAN NOT NULL DEFAULT true
);

CREATE TABLE components (
    id UUID PRIMARY KEY,
    category_id UUID NOT NULL REFERENCES categories(id),
    name TEXT NOT NULL CHECK (length(btrim(name)) > 0),
    description TEXT NOT NULL DEFAULT '',
    location TEXT NOT NULL DEFAULT '',
    unit TEXT NOT NULL CHECK (length(btrim(unit)) > 0),
    tracking_mode tracking_mode NOT NULL,
    storage_type storage_type NOT NULL,
    low_stock_threshold INTEGER NOT NULL DEFAULT 0 CHECK (low_stock_threshold >= 0),
    consumption_threshold INTEGER,
    active BOOLEAN NOT NULL DEFAULT true,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    CHECK (tracking_mode <> 'CONSUMABLE' OR storage_type = 'OPEN'),
    CHECK (tracking_mode <> 'CONSUMABLE' OR (consumption_threshold IS NOT NULL AND consumption_threshold > 0))
);
CREATE INDEX components_category_active_idx ON components (category_id, active);

CREATE TABLE component_images (
    component_id UUID PRIMARY KEY REFERENCES components(id) ON DELETE CASCADE,
    mime_type TEXT NOT NULL CHECK (mime_type IN ('image/png', 'image/jpeg', 'image/webp')),
    bytes BYTEA NOT NULL CHECK (octet_length(bytes) BETWEEN 1 AND 2097152),
    sha256 CHAR(64) NOT NULL CHECK (sha256 ~ '^[0-9a-f]{64}$'),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE TABLE inventory_balances (
    component_id UUID PRIMARY KEY REFERENCES components(id),
    available INTEGER NOT NULL DEFAULT 0,
    borrowed INTEGER NOT NULL DEFAULT 0,
    damaged INTEGER NOT NULL DEFAULT 0,
    other_unavailable INTEGER NOT NULL DEFAULT 0,
    owned INTEGER NOT NULL DEFAULT 0,
    CHECK (
        available >= 0 AND borrowed >= 0 AND damaged >= 0 AND other_unavailable >= 0 AND owned >= 0
        AND owned = available + borrowed + damaged + other_unavailable
    )
);

CREATE TABLE checkouts (
    id UUID PRIMARY KEY,
    reference TEXT NOT NULL UNIQUE,
    member_id UUID NOT NULL REFERENCES members(id),
    status checkout_status NOT NULL DEFAULT 'OPEN',
    due_at TIMESTAMPTZ NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    closed_at TIMESTAMPTZ
);
CREATE INDEX checkouts_member_status_idx ON checkouts (member_id, status);
CREATE INDEX checkouts_status_due_idx ON checkouts (status, due_at);

CREATE TABLE checkout_items (
    id UUID PRIMARY KEY,
    checkout_id UUID NOT NULL REFERENCES checkouts(id),
    component_id UUID NOT NULL REFERENCES components(id),
    checked_out_quantity INTEGER NOT NULL,
    returned_working_quantity INTEGER NOT NULL DEFAULT 0,
    returned_damaged_quantity INTEGER NOT NULL DEFAULT 0,
    written_off_quantity INTEGER NOT NULL DEFAULT 0,
    CHECK (
        checked_out_quantity > 0
        AND returned_working_quantity >= 0
        AND returned_damaged_quantity >= 0
        AND written_off_quantity >= 0
        AND returned_working_quantity + returned_damaged_quantity + written_off_quantity <= checked_out_quantity
    ),
    UNIQUE (checkout_id, component_id)
);
CREATE INDEX checkout_items_component_idx ON checkout_items (component_id);

CREATE TABLE requests (
    id UUID PRIMARY KEY,
    reference TEXT NOT NULL UNIQUE,
    member_id UUID NOT NULL REFERENCES members(id),
    status request_status NOT NULL DEFAULT 'PENDING',
    rejection_reason TEXT,
    decided_by_admin_id UUID REFERENCES user_accounts(id),
    decided_at TIMESTAMPTZ,
    linked_checkout_id UUID REFERENCES checkouts(id),
    created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE INDEX requests_status_created_idx ON requests (status, created_at);
CREATE INDEX requests_member_status_idx ON requests (member_id, status);

CREATE TABLE request_items (
    id UUID PRIMARY KEY,
    request_id UUID NOT NULL REFERENCES requests(id) ON DELETE CASCADE,
    component_id UUID NOT NULL REFERENCES components(id),
    quantity INTEGER NOT NULL CHECK (quantity > 0),
    UNIQUE (request_id, component_id)
);
CREATE INDEX request_items_component_idx ON request_items (component_id);

CREATE TABLE return_entries (
    id UUID PRIMARY KEY,
    reference TEXT NOT NULL UNIQUE,
    checkout_item_id UUID NOT NULL REFERENCES checkout_items(id),
    working_quantity INTEGER NOT NULL DEFAULT 0 CHECK (working_quantity >= 0),
    damaged_quantity INTEGER NOT NULL DEFAULT 0 CHECK (damaged_quantity >= 0),
    accepted_working_quantity INTEGER CHECK (accepted_working_quantity IS NULL OR accepted_working_quantity >= 0),
    accepted_damaged_quantity INTEGER CHECK (accepted_damaged_quantity IS NULL OR accepted_damaged_quantity >= 0),
    status return_status NOT NULL DEFAULT 'PENDING',
    note TEXT,
    rejection_reason TEXT,
    submitted_by_actor TEXT NOT NULL,
    decided_by_admin_id UUID REFERENCES user_accounts(id),
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    decided_at TIMESTAMPTZ,
    CHECK (working_quantity + damaged_quantity > 0),
    CHECK ((accepted_working_quantity IS NULL) = (accepted_damaged_quantity IS NULL)),
    CHECK (accepted_working_quantity IS NULL OR accepted_working_quantity <= working_quantity),
    CHECK (accepted_damaged_quantity IS NULL OR accepted_damaged_quantity <= damaged_quantity)
);
CREATE INDEX return_entries_checkout_status_idx ON return_entries (checkout_item_id, status);

CREATE TABLE issue_reports (
    id UUID PRIMARY KEY,
    component_id UUID NOT NULL REFERENCES components(id),
    member_id UUID NOT NULL REFERENCES members(id),
    checkout_item_id UUID REFERENCES checkout_items(id),
    description TEXT NOT NULL CHECK (length(btrim(description)) > 0),
    status issue_status NOT NULL DEFAULT 'OPEN',
    resolution_notes JSONB NOT NULL DEFAULT '[]'::jsonb CHECK (jsonb_typeof(resolution_notes) = 'array'),
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE INDEX issue_reports_status_updated_idx ON issue_reports (status, updated_at);

CREATE TABLE consumption_entries (
    id UUID PRIMARY KEY,
    reference TEXT NOT NULL UNIQUE,
    member_id UUID NOT NULL REFERENCES members(id),
    component_id UUID NOT NULL REFERENCES components(id),
    quantity INTEGER NOT NULL CHECK (quantity > 0),
    unit TEXT NOT NULL CHECK (length(btrim(unit)) > 0),
    created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE INDEX consumption_entries_component_created_idx ON consumption_entries (component_id, created_at);

CREATE TABLE stock_movements (
    id UUID PRIMARY KEY,
    component_id UUID NOT NULL REFERENCES components(id),
    movement_type movement_type NOT NULL,
    available_delta INTEGER NOT NULL DEFAULT 0,
    borrowed_delta INTEGER NOT NULL DEFAULT 0,
    damaged_delta INTEGER NOT NULL DEFAULT 0,
    other_unavailable_delta INTEGER NOT NULL DEFAULT 0,
    owned_delta INTEGER NOT NULL DEFAULT 0,
    source_type TEXT,
    source_id UUID,
    actor_type TEXT NOT NULL,
    actor_id TEXT NOT NULL,
    reason TEXT,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE INDEX stock_movements_component_created_idx ON stock_movements (component_id, created_at);
CREATE INDEX stock_movements_source_idx ON stock_movements (source_type, source_id);

CREATE TABLE audit_logs (
    id UUID PRIMARY KEY,
    actor_type TEXT NOT NULL,
    actor_id TEXT NOT NULL,
    action TEXT NOT NULL,
    target TEXT NOT NULL,
    reason TEXT,
    metadata JSONB NOT NULL DEFAULT '{}'::jsonb,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE INDEX audit_logs_target_created_idx ON audit_logs (target, created_at);
CREATE INDEX audit_logs_created_idx ON audit_logs (created_at);

CREATE TABLE app_settings (
    key TEXT PRIMARY KEY,
    value TEXT NOT NULL
);

CREATE TABLE idempotency_keys (
    scope TEXT NOT NULL,
    key TEXT NOT NULL,
    payload_hash CHAR(64) NOT NULL CHECK (payload_hash ~ '^[0-9a-f]{64}$'),
    status_code SMALLINT NOT NULL CHECK (status_code BETWEEN 100 AND 599),
    response_json JSONB NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (scope, key)
);

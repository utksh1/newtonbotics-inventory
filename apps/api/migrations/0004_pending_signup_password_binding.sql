-- A pending sign-up's password is bound to the verification link that was emailed for it,
-- not to the shared UNVERIFIED account row. Re-registering an unverified address therefore
-- cannot replace the password chosen by whoever holds an earlier link.
ALTER TABLE auth_tokens ADD COLUMN password_hash TEXT;

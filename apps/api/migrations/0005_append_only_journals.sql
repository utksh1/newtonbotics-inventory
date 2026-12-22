-- stock_movements and audit_logs are journals: rows are only ever appended.
-- A deliberate correction (data repair, test-fixture cleanup) must opt in per transaction:
--     BEGIN; SET LOCAL nb.journal_maintenance = 'on'; ...; COMMIT;
-- The setting is transaction-local, so it cannot be left switched on by accident.
CREATE FUNCTION reject_journal_change() RETURNS trigger
LANGUAGE plpgsql AS $$
BEGIN
    IF current_setting('nb.journal_maintenance', true) = 'on' THEN
        IF TG_OP = 'DELETE' THEN
            RETURN OLD;
        END IF;
        RETURN NEW;
    END IF;
    RAISE EXCEPTION '% is an append-only journal; % is not allowed', TG_TABLE_NAME, TG_OP
        USING ERRCODE = 'restrict_violation';
END;
$$;

CREATE TRIGGER stock_movements_append_only
    BEFORE UPDATE OR DELETE ON stock_movements
    FOR EACH ROW EXECUTE FUNCTION reject_journal_change();
CREATE TRIGGER stock_movements_no_truncate
    BEFORE TRUNCATE ON stock_movements
    FOR EACH STATEMENT EXECUTE FUNCTION reject_journal_change();
CREATE TRIGGER audit_logs_append_only
    BEFORE UPDATE OR DELETE ON audit_logs
    FOR EACH ROW EXECUTE FUNCTION reject_journal_change();
CREATE TRIGGER audit_logs_no_truncate
    BEFORE TRUNCATE ON audit_logs
    FOR EACH STATEMENT EXECUTE FUNCTION reject_journal_change();

-- Every movement must account for its change in owned stock. NOT VALID enforces this for new
-- rows without re-checking history that may predate the rule.
ALTER TABLE stock_movements
    ADD CONSTRAINT stock_movements_owned_delta_balance_check
    CHECK (owned_delta = available_delta + borrowed_delta + damaged_delta + other_unavailable_delta)
    NOT VALID;

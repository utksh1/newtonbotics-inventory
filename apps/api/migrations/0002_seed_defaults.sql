INSERT INTO app_settings (key, value)
VALUES
    ('default_loan_days', '14'),
    ('kiosk_timeout_seconds', '120')
ON CONFLICT (key) DO NOTHING;

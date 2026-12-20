-- The first sign-in of an AI account may switch an untouched `echo`
-- default to that account's provider (engine/src/ai/data.rs,
-- `login_succeeded`). That chance exists once per engine; the setting
-- `ai.first_sign_in` (engine/src/settings.rs) records that it was used.
-- Metadata only; no credentials.

-- When the account was first seen signed in; NULL while it never was.
ALTER TABLE croffle.ai_accounts ADD COLUMN signed_in_at timestamptz;

-- Accounts created before this migration may hold login data from an
-- earlier sign-in that no column records, so a cancelled login never
-- erases their profile directory. Existing rows take `true`, new ones
-- `false`.
ALTER TABLE croffle.ai_accounts ADD COLUMN legacy boolean NOT NULL DEFAULT true;
ALTER TABLE croffle.ai_accounts ALTER COLUMN legacy SET DEFAULT false;

-- Only an account last seen signed in counts as signed in before; failed
-- or abandoned attempts do not use up the first sign-in.
UPDATE croffle.ai_accounts SET signed_in_at = last_check WHERE status = 'signed_in';

-- Inserted once by the engine, like the seeded default: no device and no
-- event. It outlives removed accounts.
INSERT INTO croffle.settings (key, value)
SELECT 'ai.first_sign_in', 'true'::jsonb
WHERE EXISTS (SELECT 1 FROM croffle.ai_accounts WHERE signed_in_at IS NOT NULL)
ON CONFLICT (key) DO NOTHING;

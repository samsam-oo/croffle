-- Default-off Vault use notices (ADR 0382). Audit activity is never filtered.
-- A NULL stamp means the use happened without the workspace's opt-in,
-- including activity from before this upgrade. Preserve opted-in occurrences
-- and their read marks across changes of the preference.
ALTER TABLE croffle.vault_activity ADD COLUMN notice_at timestamptz;

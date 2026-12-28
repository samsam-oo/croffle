-- Invalidate pending decisions made with a second factor, without changing
-- whether the workspace is locked. Serialize with any final enrollment.
LOCK TABLE croffle.vault_control, croffle.vault_passkey IN ACCESS EXCLUSIVE MODE;
UPDATE croffle.vault_control SET epoch = epoch + 1
WHERE EXISTS (SELECT 1 FROM croffle.vault_passkey WHERE credential IS NOT NULL);
DROP TABLE croffle.vault_passkey;

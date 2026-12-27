-- Keep the record of who decided, but no request can be answered after
-- upgrade. Account access continues to use the existing bot assignments.
DROP INDEX croffle.integration_choices_open;
DROP INDEX croffle.inbox_answered_choice;
UPDATE croffle.integration_choices SET closed_at = now() WHERE closed_at IS NULL;
ALTER TABLE croffle.integration_choices RENAME TO integration_choice_history;
ALTER TABLE croffle.integration_accounts DROP COLUMN confirm_bot_ids;
DELETE FROM croffle.inbox_reads WHERE starts_with(id, 'choice:');

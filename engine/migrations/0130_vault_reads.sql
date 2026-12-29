-- A bot read values of a saved item that are no secrets, such as an email.
-- Nothing is sent to a browser or node, so there is no dispatch time either.
ALTER TABLE croffle.vault_activity
    DROP CONSTRAINT vault_activity_outcome_check,
    ADD CHECK (outcome IN
        ('dispatched', 'submitted', 'failed', 'cancelled', 'expired', 'denied', 'read'));

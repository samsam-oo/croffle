DROP INDEX croffle.asking_session;
-- What the end of a turn still has to close or forget.
CREATE INDEX asking_session ON croffle.asking (session_id)
    WHERE status = 'pending' OR answers IS NOT NULL;

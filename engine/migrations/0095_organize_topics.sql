-- Organize's local summary of a chat, not a transcript. Events are
-- append-only, so the last user cursor identifies the whole input history.
-- An empty list records that none of the sampled messages yielded a topic.
CREATE TABLE croffle.organize_topics (
    session_id bigint PRIMARY KEY REFERENCES croffle.sessions (id) ON DELETE CASCADE,
    user_cursor bigint NOT NULL REFERENCES croffle.events (cursor) ON DELETE CASCADE,
    topics text[] NOT NULL CHECK (cardinality(topics) <= 6)
);

-- Find the last user cursor even for a chat with a long run of bot events.
-- On a cache miss, select a sample by position without reading every message.
CREATE INDEX events_user_cursor ON croffle.events (session_id, cursor)
    WHERE kind = 'user';

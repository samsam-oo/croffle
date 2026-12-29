-- What this account has seen, on any of its devices (engine/src/chat/read.rs).
-- A mark only moves forward, and each move appends one `chat_read` event in
-- the same transaction. No row means that nothing was marked yet.
CREATE TABLE croffle.chat_reads (
    session_id bigint PRIMARY KEY REFERENCES croffle.session_records (id),
    -- Every event of the chat up to this position of the log was seen.
    cursor bigint NOT NULL CHECK (cursor > 0)
);

CREATE TABLE croffle.room_reads (
    room text PRIMARY KEY REFERENCES croffle.people_rooms (id),
    -- The first messages of this workspace's copy of the timeline.
    count bigint NOT NULL CHECK (count > 0)
);

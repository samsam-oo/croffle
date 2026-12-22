-- Notes the user wants kept for one direct chat only
-- (engine/src/ai/tools/thread.rs): one short text on the chat's own row.
-- They are no document, so document search, links, versions, and the
-- documents API never reach them. Only the chat's bot reads and changes
-- them, in turns of that chat; group chats and conversations of a channel
-- connection never have any.
--
-- `notes_version` is 0 until the chat gets its first note, grows with every
-- change, clearing included, and is never reset: from the first note on,
-- the chat is left out of every automatic review for good
-- (engine/src/documents.rs), so nothing said around such a note ends up in
-- what the bot keeps for other chats.
ALTER TABLE croffle.sessions
    ADD COLUMN notes text NOT NULL DEFAULT '',
    ADD COLUMN notes_version bigint NOT NULL DEFAULT 0,
    ADD CONSTRAINT sessions_notes CHECK (
        octet_length(notes) <= 4096
        AND notes_version >= 0
        AND (notes_version > 0 OR notes = '')
        AND (notes_version = 0 OR (cardinality(members) = 0 AND NOT channel_only))
    );

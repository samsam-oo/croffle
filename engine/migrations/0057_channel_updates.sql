-- Channel messages nobody triggers the bot with are kept as background while
-- an answer is being written, and edits reach what is already stored
-- (engine/src/channels/runtime.rs, engine/src/channels/conversation.rs).

-- Who wrote an accepted message, also once it is claimed: for the limit per
-- user, and so that only its author's edit changes it. NULL for messages
-- claimed before this; edits of those are ignored.
ALTER TABLE croffle.channel_inbox
    ADD COLUMN sender text CHECK (octet_length(sender) BETWEEN 1 AND 128);

UPDATE croffle.channel_inbox SET sender = message ->> 'sender'
WHERE octet_length(message ->> 'sender') BETWEEN 1 AND 128;

ALTER TABLE croffle.channel_history
    -- When its author last edited it; NULL if never.
    ADD COLUMN changed_at timestamptz,
    -- Posted by an app or bot of the platform that is not one of croffle's
    -- (`bot_id`), or by a webhook there.
    ADD COLUMN external_bot boolean NOT NULL DEFAULT false,
    ADD COLUMN webhook boolean NOT NULL DEFAULT false;

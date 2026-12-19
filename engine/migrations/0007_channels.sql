-- Optional chat channels (Slack, Discord, Telegram), one linked room per
-- platform. engine/src/channels.rs receives messages from the linked room
-- into the default session and sends replies and reactions back to it.

-- Room a channel command was requested for, fixed with the approval so an
-- approved command can only reach that room, even after the linked room is
-- reconfigured or the engine restarts. NULL for node actions.
ALTER TABLE croffle.approvals
    ADD COLUMN room text CHECK (room IS NULL OR octet_length(room) BETWEEN 1 AND 256);

CREATE OR REPLACE FUNCTION croffle.approvals_decide_once() RETURNS trigger
LANGUAGE plpgsql AS $$
BEGIN
    IF TG_OP = 'DELETE'
        OR OLD.state <> 'pending'
        OR NEW.state = 'pending'
        OR (NEW.id, NEW.session_id, NEW.requested_by, NEW.action, NEW.created_at, NEW.room)
            IS DISTINCT FROM
           (OLD.id, OLD.session_id, OLD.requested_by, OLD.action, OLD.created_at, OLD.room)
    THEN
        RAISE EXCEPTION 'approvals are decided once' USING ERRCODE = '55000';
    END IF;
    RETURN NEW;
END;
$$;

-- Provider messages already stored as `channel` events, so a redelivered
-- or replayed message is stored once.
CREATE TABLE croffle.channel_messages (
    platform text NOT NULL CHECK (platform IN ('slack', 'discord', 'telegram')),
    room text NOT NULL CHECK (octet_length(room) BETWEEN 1 AND 256),
    message_id text NOT NULL CHECK (message_id ~ '^[A-Za-z0-9._:-]{1,128}$'),
    received_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (platform, room, message_id)
);

-- Provider resume position per linked room, advanced only in the same
-- transaction as the messages it covers.
CREATE TABLE croffle.channel_cursors (
    platform text NOT NULL CHECK (platform IN ('slack', 'discord', 'telegram')),
    room text NOT NULL CHECK (octet_length(room) BETWEEN 1 AND 256),
    cursor text NOT NULL CHECK (octet_length(cursor) BETWEEN 1 AND 256),
    updated_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (platform, room)
);

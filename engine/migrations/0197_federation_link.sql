-- What the other server said it supports when our link to it last opened.
-- Null means that it gave no answer or has no links: an older version. Asking
-- alone queues no delivery.
ALTER TABLE croffle.federation_sent
    ADD COLUMN features text[] COLLATE "C",
    ADD COLUMN asked_at timestamptz,
    DROP CONSTRAINT federation_sent_last_sent_check,
    ADD CONSTRAINT federation_sent_last_sent_check CHECK (last_sent >= 0);

-- `needs` names what a server must support to be sent this delivery at all.
-- A held one waits for that without blocking the deliveries behind it. It has
-- a new number by the time it goes out, unless it was already sent under the
-- old one (`proof` or `attempts`): then the other server is asked first
-- whether it has it.
ALTER TABLE croffle.federation_outbox
    ADD COLUMN needs text[] COLLATE "C" NOT NULL DEFAULT '{}',
    ADD COLUMN held boolean NOT NULL DEFAULT false;

-- The author's own words, kept until the ordering server numbers them. A post
-- whose audience changed first stays here for its author to send or discard.
ALTER TABLE croffle.room_approvals
    ADD COLUMN post jsonb,
    ADD COLUMN state text NOT NULL DEFAULT 'sending'
        CHECK (state = 'sending' OR (state = 'not_sent' AND post IS NOT NULL)),
    ADD COLUMN created_at timestamptz NOT NULL DEFAULT clock_timestamp();

-- A closed room must not wait for the next look at the queue.
CREATE OR REPLACE FUNCTION croffle.queue_room_close() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    INSERT INTO croffle.room_closures (room) VALUES (NEW.id);
    PERFORM pg_notify('croffle_federation', '');
    RETURN NULL;
END
$$;

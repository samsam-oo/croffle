-- Shared chat: one bot roster, one session per bot, and approvals of risky
-- node actions. Every active device sees and acts on all of it; the
-- conversation itself lives only in croffle.events.

CREATE TABLE croffle.bots (
    id bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    name text NOT NULL CHECK (char_length(name) BETWEEN 1 AND 64),
    -- TRUE for the bootstrapped default bot, NULL for every other bot. The
    -- unique constraint allows at most one default.
    is_default boolean UNIQUE CHECK (is_default),
    created_by bigint NOT NULL REFERENCES croffle.devices (id),
    created_at timestamptz NOT NULL DEFAULT now()
);

CREATE SEQUENCE croffle.session_leases;

CREATE TABLE croffle.sessions (
    id bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    bot_id bigint NOT NULL UNIQUE REFERENCES croffle.bots (id),
    -- Reply lease: one chat turn per session at a time, across engine
    -- instances. An expired lease is free again.
    lease bigint,
    lease_expires timestamptz,
    created_at timestamptz NOT NULL DEFAULT now(),
    CHECK ((lease IS NULL) = (lease_expires IS NULL))
);

CREATE TABLE croffle.approvals (
    id bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    session_id bigint NOT NULL REFERENCES croffle.sessions (id),
    requested_by bigint NOT NULL REFERENCES croffle.devices (id),
    -- The original action text, dispatched only after approval.
    action text NOT NULL CHECK (octet_length(action) BETWEEN 1 AND 16384),
    state text NOT NULL DEFAULT 'pending'
        CHECK (state IN ('pending', 'approved', 'denied')),
    decided_by bigint REFERENCES croffle.devices (id),
    decided_at timestamptz,
    created_at timestamptz NOT NULL DEFAULT now(),
    CHECK ((state = 'pending') = (decided_by IS NULL)),
    CHECK ((decided_by IS NULL) = (decided_at IS NULL))
);

-- A decision is final: only a pending approval may change, only into a
-- decision, and approvals are never deleted.
CREATE FUNCTION croffle.approvals_decide_once() RETURNS trigger
LANGUAGE plpgsql AS $$
BEGIN
    IF TG_OP = 'DELETE'
        OR OLD.state <> 'pending'
        OR NEW.state = 'pending'
        OR (NEW.id, NEW.session_id, NEW.requested_by, NEW.action, NEW.created_at)
            IS DISTINCT FROM
           (OLD.id, OLD.session_id, OLD.requested_by, OLD.action, OLD.created_at)
    THEN
        RAISE EXCEPTION 'approvals are decided once' USING ERRCODE = '55000';
    END IF;
    RETURN NEW;
END;
$$;

CREATE TRIGGER approvals_decide_once
BEFORE UPDATE OR DELETE ON croffle.approvals
FOR EACH ROW EXECUTE FUNCTION croffle.approvals_decide_once();

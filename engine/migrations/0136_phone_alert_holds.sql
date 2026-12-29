-- Phones stay quiet while a computer of the same workspace is in use
-- (engine/src/notifications/hold.rs). One choice for all of its devices: how
-- many minutes without input at a computer until phones are alerted again.
CREATE TABLE croffle.phone_alerts (
    singleton boolean PRIMARY KEY DEFAULT true CHECK (singleton),
    after_minutes smallint NOT NULL DEFAULT 3 CHECK (after_minutes IN (1, 3, 5, 10))
);
INSERT INTO croffle.phone_alerts DEFAULT VALUES;

-- Short-lived, like alert_views: a crash of the database may discard both.
-- Phones are then alerted at once.
CREATE UNLOGGED TABLE croffle.computer_inputs (
    device_id bigint PRIMARY KEY REFERENCES croffle.devices (id) ON DELETE CASCADE,
    input_at timestamptz NOT NULL,
    -- When its last WebSocket closed, NULL while one is open or unknown.
    disconnected_at timestamptz
);
-- The last input on any device while it showed a chat or the Inbox.
CREATE UNLOGGED TABLE croffle.view_inputs (
    device_id bigint NOT NULL REFERENCES croffle.devices (id) ON DELETE CASCADE,
    view text NOT NULL,
    input_at timestamptz NOT NULL,
    PRIMARY KEY (device_id, view)
);

-- What a phone was not told yet. It holds references only, never text.
CREATE TABLE croffle.phone_alert_holds (
    device_id bigint NOT NULL,
    web_push boolean NOT NULL,
    -- The chat of a reply, so that the newest one replaces the others;
    -- otherwise the event or Inbox item itself.
    slot text NOT NULL,
    -- Of the registration it was meant for; a later one gets nothing old.
    generation text NOT NULL,
    cursor bigint,
    item text,
    chat text,
    category text NOT NULL CHECK (category IN ('important', 'replies', 'scheduled')),
    -- When the event or Inbox item happened.
    at_ms bigint NOT NULL,
    held_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (device_id, web_push, slot),
    FOREIGN KEY (device_id, web_push)
        REFERENCES croffle.notifications (device_id, web_push) ON DELETE CASCADE,
    CHECK (num_nonnulls(cursor, item) = 1)
);

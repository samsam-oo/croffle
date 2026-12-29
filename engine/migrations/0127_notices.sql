-- Notices: a chat's AI tells another private chat one fact
-- (engine/src/chat/notice.rs, the AI's `/notify` tool). A notice without
-- `wake` is shown in the target chat as it is sent and given to that chat's
-- model once, in front of its next turn that may take one. One with `wake`
-- waits until the chat is free and starts a turn of its own.
--
-- Revoking the sponsor deletes its notices, read or not.
CREATE TABLE croffle.notices (
    id bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    -- The chat, bot, and AI turn (cursor of `ai_started`) that sent it.
    source_session_id bigint NOT NULL REFERENCES croffle.session_records (id),
    source_bot_id bigint NOT NULL REFERENCES croffle.bot_records (id),
    source_turn bigint NOT NULL REFERENCES croffle.events (cursor),
    -- The chat that gets it, and its bot.
    session_id bigint NOT NULL REFERENCES croffle.session_records (id),
    bot_id bigint NOT NULL REFERENCES croffle.bot_records (id),
    -- The device it was sent for, the actor of its events and wake turn:
    -- the source turn's, or the one that approved it.
    device_id bigint NOT NULL REFERENCES croffle.devices (id) ON DELETE CASCADE,
    -- NULL only between chats of one bot, which need no approval.
    approval_id bigint UNIQUE REFERENCES croffle.approvals (id),
    text text NOT NULL CHECK (octet_length(text) BETWEEN 1 AND 1024),
    wake boolean NOT NULL,
    -- 'pending' until its wake turn starts, or 'delivered' while only shown
    -- in the chat; then 'read' by the model, or 'dropped' unread.
    state text NOT NULL CHECK (state IN ('pending', 'delivered', 'read', 'dropped')),
    -- The one turn (cursor of its `ai_started`) whose model gets it.
    turn bigint REFERENCES croffle.events (cursor),
    created_at timestamptz NOT NULL DEFAULT now(),
    CHECK (session_id <> source_session_id),
    CHECK (approval_id IS NOT NULL OR bot_id = source_bot_id),
    CHECK (state NOT IN ('pending', 'delivered') OR wake = (state = 'pending')),
    CHECK ((state = 'read') = (turn IS NOT NULL))
);

-- What a chat's next turn takes, and what counts towards its limit.
CREATE INDEX notices_unread ON croffle.notices (session_id, id)
    WHERE state IN ('pending', 'delivered');
-- Read on every pass of the scheduler.
CREATE INDEX notices_pending ON croffle.notices (id) WHERE state = 'pending';
CREATE INDEX notices_wake ON croffle.notices (session_id, created_at) WHERE wake;
CREATE INDEX notices_source_turn ON croffle.notices (source_turn);
CREATE INDEX notices_turn ON croffle.notices (turn) WHERE turn IS NOT NULL;
-- Serves the cascade when a device is revoked.
CREATE INDEX notices_device ON croffle.notices (device_id);

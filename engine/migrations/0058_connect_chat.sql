-- `questions:ask` now lets a connected app chat with its bot like the user
-- does (engine/src/connect/tools.rs): with the bot's whole context, its
-- tools, and its actions. Until now it covered one isolated answer, so no
-- approval given before this holds for it.
--
-- The order matters while an earlier engine still answers, as in 0056: a
-- request turns into a code and a code into a grant.

-- Sign-ins not decided yet: the app has to ask again.
DELETE FROM croffle.connect_requests
WHERE 'questions:ask' = ANY (scopes);

-- Codes not redeemed yet. A used one stays, so using it again still revokes
-- the grant it created.
DELETE FROM croffle.connect_codes
WHERE grant_id IS NULL AND 'questions:ask' = ANY (scopes);

-- Connections stay, tokens and exchanged items included. `allowed_scopes`
-- keeps the permission, so the user can turn it on again.
UPDATE croffle.connect_grants
SET scopes = array_remove(scopes, 'questions:ask')
WHERE 'questions:ask' = ANY (scopes);

-- Unique, so that a connection can only name a chat of its own bot.
DROP INDEX croffle.sessions_bot;
CREATE UNIQUE INDEX sessions_bot ON croffle.sessions (bot_id, id);

-- `session_id` is the direct chat the connection talks in, made on its
-- first message (engine/src/chat/tree.rs) and its own for good; the chat
-- outlives the connection. `chat_epoch` grows whenever `questions:ask` is
-- turned off, so that what the app started before stops even when the
-- permission is back at once.
ALTER TABLE croffle.connect_grants
    ADD COLUMN session_id bigint UNIQUE,
    ADD COLUMN chat_epoch bigint NOT NULL DEFAULT 0,
    ADD CONSTRAINT connect_grants_session
        FOREIGN KEY (bot_id, session_id) REFERENCES croffle.sessions (bot_id, id);

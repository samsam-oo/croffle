-- Chats with several bots stand alone (engine/src/chat/tree.rs): a session
-- no longer belongs to a group. Its own `members` and lead `bot_id` are all
-- that make it a group chat, so chats with the same bots are independent of
-- each other.
--
-- Every chat stays, with its bots, history, folder, order, and flags. A
-- group's name goes with the group; only a chat still carrying the
-- automatic title "General" takes it, so that it does not lose the name it
-- was listed under. "New chat" is no name but the placeholder of an untitled
-- chat, and is never taken over.
--
-- The rules of `members` (0026) are unchanged: 2 to 64 distinct bots, the
-- lead among them, fixed for good.

UPDATE croffle.sessions s SET title = r.group_title
FROM croffle.sessions r
WHERE r.id = coalesce(s.group_id, s.id)
    AND s.title = 'General'
    AND r.group_title NOT IN ('General', 'New chat');

DROP TRIGGER sessions_group_insert ON croffle.sessions;
DROP TRIGGER sessions_group_fixed ON croffle.sessions;
DROP FUNCTION croffle.sessions_group();

-- The index `sessions_group` and the check `sessions_group_root` go with
-- the columns.
ALTER TABLE croffle.sessions
    DROP COLUMN group_id,
    DROP COLUMN group_title;

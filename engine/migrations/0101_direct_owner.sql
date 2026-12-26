-- The answering worker needs a full replica, but a change in its post count
-- is not activity in the owner's account. Keep idle room and Inbox validators
-- independent of the (potentially toasted) timeline, even during a review.
DROP INDEX croffle.inbox_active_rooms;
ALTER TABLE croffle.people_rooms ADD COLUMN direct_owner boolean GENERATED ALWAYS AS (
    bot_id IS NOT NULL AND timeline @> '{"direct":true}'::jsonb
) STORED;
CREATE INDEX inbox_active_rooms ON croffle.people_rooms (me, id) INCLUDE (version, direct_owner)
    WHERE status = 'active';

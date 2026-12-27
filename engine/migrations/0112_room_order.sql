-- A private key for this workspace's copy, never part of the shared timeline.
-- Number existing rooms in creation order, independent of physical row order.
ALTER TABLE croffle.people_rooms ADD COLUMN roster_id bigint;
WITH numbered AS (
    SELECT id, row_number() OVER (ORDER BY created_at, id) AS roster_id
    FROM croffle.people_rooms
)
UPDATE croffle.people_rooms r SET roster_id = n.roster_id
FROM numbered n WHERE n.id = r.id;

ALTER TABLE croffle.people_rooms ALTER COLUMN roster_id SET NOT NULL;
ALTER TABLE croffle.people_rooms
    ALTER COLUMN roster_id ADD GENERATED ALWAYS AS IDENTITY,
    ADD UNIQUE (roster_id);
SELECT setval(pg_get_serial_sequence('croffle.people_rooms', 'roster_id'),
              coalesce(max(roster_id), 0) + 1, false)
FROM croffle.people_rooms;

-- A bot's worker copy is never a chat for its owner, even during a review.
-- Closed rooms belong only to history. Keep both out of reads and reorders.
CREATE VIEW croffle.roster_rooms AS
SELECT roster_id, id, created_at FROM croffle.people_rooms
WHERE NOT direct_owner AND status <> 'closed';
CREATE INDEX people_rooms_listed ON croffle.people_rooms (roster_id) INCLUDE (id, created_at)
WHERE NOT direct_owner AND status <> 'closed';

ALTER TABLE croffle.chat_order
    ADD COLUMN room_id bigint UNIQUE REFERENCES croffle.people_rooms (roster_id) ON DELETE CASCADE,
    DROP CONSTRAINT chat_order_check,
    ADD CONSTRAINT chat_order_check CHECK (num_nonnulls(chat_id, folder_id, room_id) = 1);

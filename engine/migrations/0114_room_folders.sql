-- A room's folder belongs to this workspace, not to the shared conversation.
ALTER TABLE croffle.people_rooms
    ADD COLUMN folder_id bigint REFERENCES croffle.chat_folders (id) ON DELETE SET NULL;

CREATE OR REPLACE VIEW croffle.roster_rooms AS
SELECT roster_id, id, created_at, folder_id FROM croffle.people_rooms
WHERE NOT direct_owner AND status <> 'closed';

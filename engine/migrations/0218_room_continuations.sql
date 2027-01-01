-- A one-use provider session pointer, private to this workspace, room and bot.
ALTER TABLE croffle.people_sessions ADD COLUMN continuation jsonb;

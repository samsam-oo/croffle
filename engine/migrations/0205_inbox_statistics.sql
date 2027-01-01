-- The views `events` and `sessions` filter on columns that migrations 0196 and
-- 0201 added. Adding a column does not make autovacuum analyze its table, so
-- the planner had no statistics on them and took the whole event log for one
-- row: it read all of it once per reply in the Inbox.
ANALYZE croffle.event_records;
ANALYZE croffle.session_records;

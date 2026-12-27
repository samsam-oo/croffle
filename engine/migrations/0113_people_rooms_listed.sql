CREATE INDEX people_rooms_listed ON croffle.people_rooms (roster_id) INCLUDE (id, created_at)
WHERE NOT direct_owner AND status <> 'closed';

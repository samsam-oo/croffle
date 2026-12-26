-- Bots that may use a node, as for an MCP server: NULL for every bot,
-- including bots created later, else the listed bots in ascending order
-- (none when empty). Existing grants stay open to every bot. The engine
-- writes only distinct IDs of existing bots (engine/src/nodes.rs).
ALTER TABLE croffle.node_grants
    ADD COLUMN bot_ids bigint[]
    CHECK (cardinality(bot_ids) <= 128 AND array_position(bot_ids, NULL) IS NULL);

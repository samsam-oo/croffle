-- Grants may hold scope bit 16, the MCP servers a node reaches (`MCP` in
-- node_wire.rs). Existing grants keep their scopes: no node gets it until a
-- device or the operator grants it.
ALTER TABLE croffle.node_grants
    DROP CONSTRAINT node_grants_scopes_check,
    ADD CONSTRAINT node_grants_scopes_check CHECK (scopes BETWEEN 0 AND 31);

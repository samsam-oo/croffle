-- Grants may hold scope bit 8, the bots' own browsers (`BROWSER` in
-- node_wire.rs). Existing grants keep their scopes: no node gets the
-- browser until a device or the operator grants it.
ALTER TABLE croffle.node_grants
    DROP CONSTRAINT node_grants_scopes_check,
    ADD CONSTRAINT node_grants_scopes_check CHECK (scopes BETWEEN 0 AND 15);

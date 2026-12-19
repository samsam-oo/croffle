-- Approval of paired nodes. A node may use only the scopes granted here
-- (bit 1 shell, 2 files, 4 screen). A node without a row is pending and
-- may use nothing; 0 withdraws every scope. Grants are per node ID, so a
-- node that pairs again starts pending. engine/src/nodes.rs writes rows
-- only for active devices of kind 'node'.
CREATE TABLE croffle.node_grants (
    node_id bigint PRIMARY KEY REFERENCES croffle.devices (id),
    scopes integer NOT NULL CHECK (scopes BETWEEN 0 AND 7),
    -- Device that approved in the app, NULL for the operator CLI.
    granted_by bigint REFERENCES croffle.devices (id),
    granted_at timestamptz NOT NULL DEFAULT now()
);

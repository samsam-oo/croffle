-- OAuth sign-in for registered MCP servers (engine/src/mcp/oauth.rs).
-- Metadata only: no token, code, verifier, state, client credential, or
-- other secret is ever stored here.
--
-- `mcp_oauth_grants` holds one grant per server. The grant itself (access
-- and refresh token, expiry, endpoints, client ID) is a file
-- `<CROFFLE_AI_HOME>/mcp-oauth/<generation>` sealed with AES-256-GCM under
-- the external key `CROFFLE_MCP_OAUTH_KEY` (engine/src/mcp/oauth/store.rs).
-- `generation` is 32 random bytes as lowercase hex, new on every sign-in
-- and kept across token refreshes, so it names the file and identifies the
-- grant an approval was given under. `status` is `reconnect` once the
-- grant can no longer be used (refresh refused, token rejected without a
-- refresh token, file missing or unreadable) until the next sign-in.
-- Server IDs are the registry's (settings key `mcp`); removing a server
-- deletes its rows in the same transaction.
CREATE TABLE croffle.mcp_oauth_grants (
    server_id text PRIMARY KEY,
    generation text NOT NULL UNIQUE CHECK (generation ~ '^[0-9a-f]{64}$'),
    status text NOT NULL CHECK (status IN ('connected', 'reconnect')),
    updated_at timestamptz NOT NULL DEFAULT now()
);

-- At most one sign-in in progress per server, started by `device_id`. The
-- flow's verifier and other details stay in the engine process; only the
-- SHA-256 of the one-time `state` is stored here, so a callback is accepted
-- once, before `expires_at`, and never after the flow was replaced,
-- cancelled, or the server removed.
CREATE TABLE croffle.mcp_oauth_pending (
    server_id text PRIMARY KEY,
    state_hash bytea NOT NULL UNIQUE CHECK (octet_length(state_hash) = 32),
    device_id bigint NOT NULL REFERENCES croffle.devices (id) ON DELETE CASCADE,
    expires_at timestamptz NOT NULL
);

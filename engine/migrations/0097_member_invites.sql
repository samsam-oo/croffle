-- The control database holds invitations, never usable as workspace tokens.
-- Keep existing accounts, reservations and workspace credentials untouched.
CREATE TABLE croffle.member_invites (
    hash bytea PRIMARY KEY CHECK (octet_length(hash) = 32),
    invited_by text NOT NULL REFERENCES croffle.users (id),
    expires_at timestamptz NOT NULL
);
CREATE INDEX member_invites_expiry ON croffle.member_invites (expires_at);

-- CREATE DATABASE cannot participate in a transaction. Keep one stable name
-- for the next empty workspace so interrupted setup can resume even after a
-- link expires. Rotate it in the transaction that publishes the new user.
CREATE TABLE croffle.member_setup (
    singleton boolean PRIMARY KEY DEFAULT true CHECK (singleton),
    id text NOT NULL DEFAULT replace(gen_random_uuid()::text, '-', '')
        CHECK (id ~ '^[0-9a-f]{32}$')
);
INSERT INTO croffle.member_setup DEFAULT VALUES;

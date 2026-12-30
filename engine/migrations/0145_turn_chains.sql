-- What bounds work that AI turns start by themselves (engine/src/chat/chain.rs).
--
-- A turn that a schedule, another bot, a notice, or the end of a command
-- started has a row: how many such steps lie between it and the turn a person
-- started, or the schedule that began it, and which turn that was. A turn that
-- a person started has none. `root` is no event of the same chat in general.
CREATE TABLE croffle.turn_chains (
    turn bigint PRIMARY KEY REFERENCES croffle.events (cursor) ON DELETE CASCADE,
    root bigint NOT NULL REFERENCES croffle.events (cursor) ON DELETE CASCADE,
    depth smallint NOT NULL CHECK (depth >= 0)
);
CREATE INDEX turn_chains_root ON croffle.turn_chains (root);

-- How much the automatic turns of one root have started. Never lowered, so
-- that what ended does not make room for more.
CREATE TABLE croffle.chain_roots (
    root bigint PRIMARY KEY REFERENCES croffle.events (cursor) ON DELETE CASCADE,
    started integer NOT NULL CHECK (started > 0)
);

-- Concurrent replies in group chats (engine/src/chat.rs). A group message
-- that addresses several members starts one AI turn per member at once.
-- `ai_turn` stays the first live turn of a session; `parallel_turns` holds
-- the cursors of its other live `ai_started` events, in start order. When
-- a turn ends it leaves the list, and when `ai_turn` ends the first
-- remaining turn takes its place, so a session with parallel turns always
-- has an `ai_turn`. `cancel_requested` covers every live turn of the
-- session. A direct chat runs one turn at a time and never has parallel
-- turns; a group has fewer parallel turns than members.
--
-- Existing sessions get no parallel turns.
ALTER TABLE croffle.sessions
    ADD COLUMN parallel_turns bigint[] NOT NULL DEFAULT '{}',
    ADD CONSTRAINT sessions_parallel_turns CHECK (
        cardinality(parallel_turns) = 0
        OR (
            ai_turn IS NOT NULL
            AND array_ndims(parallel_turns) = 1
            AND cardinality(parallel_turns) < cardinality(members)
            AND array_position(parallel_turns, NULL) IS NULL
            AND NOT ai_turn = ANY (parallel_turns)
        )
    );

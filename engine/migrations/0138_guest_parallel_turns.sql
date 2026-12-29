-- Guests answer beside a chat's own bots (docs/adr/0288): a direct chat runs
-- its bot's turn and those of the guests named with it at once, and a group
-- may run more turns than it has members. So `parallel_turns`
-- (0031_parallel_replies.sql) is no longer bounded by `members` but by the
-- 64 bots an account may have, one turn each.
ALTER TABLE croffle.session_records
    DROP CONSTRAINT sessions_parallel_turns,
    ADD CONSTRAINT sessions_parallel_turns CHECK (
        cardinality(parallel_turns) = 0
        OR (
            ai_turn IS NOT NULL
            AND array_ndims(parallel_turns) = 1
            AND cardinality(parallel_turns) < 64
            AND array_position(parallel_turns, NULL) IS NULL
            AND NOT ai_turn = ANY (parallel_turns)
        )
    );

-- Which tool call an outcome answers: calls of one turn may run at the same
-- time, so the order of their events no longer tells (docs/adr/0302). The
-- cursor of the "ai_tool" event for the "result" or "error" of a call that
-- needed no approval, and zero for every other event.
--
-- The constant default fills existing events without rewriting the table or
-- touching the append-only trigger.
ALTER TABLE croffle.events
    ADD COLUMN call_id bigint NOT NULL DEFAULT 0 CHECK (call_id >= 0);

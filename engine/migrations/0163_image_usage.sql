-- A picture made for a bot is a run of its own (engine/src/ai/draw.rs,
-- docs/adr/0358).
ALTER TABLE croffle.ai_usage
    DROP CONSTRAINT ai_usage_kind_check,
    ADD CONSTRAINT ai_usage_kind_check CHECK (kind IN (
        'chat', 'group', 'guest', 'connected', 'scheduled', 'automatic', 'channel',
        'people', 'capture', 'learning', 'dream', 'helper', 'compaction', 'image'));

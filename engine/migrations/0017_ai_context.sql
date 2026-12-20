-- Which SOUL and MEMORY revision each provider session last received:
-- `[soul_id, soul_version, memory_id, memory_version]`, or NULL when
-- unknown (sessions stored before this migration). A chat turn sends the
-- documents again on a resumed session only when this differs from the
-- current revision (engine/src/ai/context.rs). Metadata only.
ALTER TABLE croffle.ai_sessions ADD COLUMN context bigint[];

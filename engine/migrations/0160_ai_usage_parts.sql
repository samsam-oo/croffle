-- What a run's tokens are priced by (engine/src/ai/ledger.rs,
-- docs/adr/0357): its counts by model, speed and prompt length, with the
-- calls a CLI makes beside the conversation apart. They add up to the counts
-- of croffle.ai_usage. Only counts and names of settings, as there.
CREATE TABLE croffle.ai_usage_parts (
    run_id bigint NOT NULL REFERENCES croffle.ai_usage (id) ON DELETE CASCADE,
    -- From 0; a run without counts has no part.
    part smallint NOT NULL CHECK (part >= 0),
    -- Calls beside the conversation: a summary during a turn, reading and
    -- searching the web. False for a run that only compacts.
    side boolean NOT NULL,
    -- As billed, without a release date or context size; '' if unknown.
    model text NOT NULL,
    fast boolean NOT NULL,
    -- Calls whose prompt is past the size from which the model costs more.
    long boolean NOT NULL,
    input_tokens bigint CHECK (input_tokens >= 0),
    cache_write_tokens bigint CHECK (cache_write_tokens >= 0),
    -- The part of cache_write_tokens kept for an hour; NULL if not reported.
    cache_write_1h_tokens bigint CHECK (cache_write_1h_tokens >= 0),
    cache_read_tokens bigint CHECK (cache_read_tokens >= 0),
    output_tokens bigint CHECK (output_tokens >= 0),
    reasoning_tokens bigint CHECK (reasoning_tokens >= 0),
    PRIMARY KEY (run_id, part)
);

-- Whether the counts include every call of the run; NULL for older rows,
-- whose calls beside the conversation were not counted.
ALTER TABLE croffle.ai_usage ADD COLUMN complete boolean;

INSERT INTO croffle.ai_usage_parts
    (run_id, part, side, model, fast, long, input_tokens, cache_write_tokens,
     cache_read_tokens, output_tokens, reasoning_tokens)
SELECT id, 0, false,
       regexp_replace(regexp_replace(model, '\[[^]]*\]$', ''),
                      '-([0-9]{8}|[0-9]{4}-[0-9]{2}-[0-9]{2})$', ''),
       false, false, input_tokens, cache_write_tokens, cache_read_tokens,
       output_tokens, reasoning_tokens
FROM croffle.ai_usage
WHERE COALESCE(input_tokens, cache_write_tokens, cache_read_tokens, output_tokens,
               reasoning_tokens) IS NOT NULL;

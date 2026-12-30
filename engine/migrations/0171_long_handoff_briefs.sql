-- Keep exact approved bot briefs in full. The engine also checks that the
-- combined approval (recipients, names, framing, and every brief) fits the
-- existing 16384-byte chat-event ceiling before asking for approval.
ALTER TABLE croffle.handoff_jobs
    DROP CONSTRAINT handoff_jobs_brief_check,
    ADD CONSTRAINT handoff_jobs_brief_check
        CHECK (octet_length(brief) BETWEEN 1 AND 16384);

-- A report that could not show the successful reply in full offers the
-- paired app a scoped reread. Brief previews do not set this result flag.
ALTER TABLE croffle.handoff_jobs
    ADD COLUMN reply_truncated boolean NOT NULL DEFAULT false;

-- Recover the flag for reports emitted by older engines, without treating a
-- send, an unreported job, a failed partial reply, or neighbouring history as
-- a truncated report result. The original report kept 2048 raw reply bytes
-- and quoted each line within 3072 bytes, reserving six bytes for a cut line.
WITH completed AS (
    SELECT j.id, j.session_id, j.bot_id, j.turn, j.ended
    FROM croffle.handoff_jobs j
    JOIN croffle.handoffs h ON h.id = j.handoff_id
    JOIN croffle.event_records t
      ON t.cursor = j.turn AND t.session_id = j.session_id
     AND t.bot_id = j.bot_id AND t.kind = 'ai_started'
    JOIN croffle.event_records a
      ON a.cursor = j.ended AND a.session_id = j.session_id
     AND a.bot_id = j.bot_id AND a.kind = 'assistant'
    WHERE j.state = 'done' AND h.mode = 'delegate'
      AND (h.report_turn IS NOT NULL OR h.cut_turn IS NOT NULL)
      AND j.ended > j.turn
      AND NOT EXISTS (
          SELECT 1 FROM croffle.event_records n
          WHERE n.session_id = j.session_id AND n.bot_id = j.bot_id
            AND n.kind = 'ai_started' AND n.cursor > j.turn AND n.cursor < j.ended
      )
), parts AS (
    SELECT j.id, e.cursor, e.text
    FROM completed j
    JOIN croffle.event_records e
      ON e.session_id = j.session_id AND e.bot_id = j.bot_id
     AND e.cursor > j.turn AND e.cursor <= j.ended
     AND e.kind IN ('assistant_part', 'assistant')
), sizes AS (
    SELECT id, sum(octet_length(text)) AS bytes FROM parts GROUP BY id
), short_replies AS (
    SELECT p.id, string_agg(p.text, '' ORDER BY p.cursor) AS reply
    FROM parts p JOIN sizes s ON s.id = p.id AND s.bytes <= 2048
    GROUP BY p.id
), quote_lines AS (
    SELECT r.id, line.ordinality,
           max(line.ordinality) OVER (PARTITION BY r.id) AS last_line,
           sum(octet_length(regexp_replace(line.text, E'\r$', '')) + 3)
               OVER (PARTITION BY r.id ORDER BY line.ordinality) AS bytes
    FROM short_replies r
    CROSS JOIN LATERAL regexp_split_to_table(
        rtrim(r.reply, E' \t\n\r\f\013\u0085\u00a0\u1680\u2000\u2001\u2002\u2003\u2004\u2005\u2006\u2007\u2008\u2009\u200a\u2028\u2029\u202f\u205f\u3000'),
        E'\n'
    ) WITH ORDINALITY AS line(text, ordinality)
), truncated AS (
    SELECT id FROM sizes WHERE bytes > 2048
    UNION
    SELECT id FROM quote_lines
    WHERE bytes + CASE WHEN ordinality < last_line THEN 6 ELSE 0 END > 3072
)
UPDATE croffle.handoff_jobs j SET reply_truncated = true
FROM truncated t WHERE j.id = t.id;

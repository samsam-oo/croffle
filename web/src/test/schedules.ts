/** A schedule as the engine answers it, for tests. */
export function answered(fields: Record<string, unknown> = {}) {
  return {
    id: 7,
    kind: "prompt",
    text: "Sum up the news.",
    at: "2026-12-31T09:00:00",
    zone: Intl.DateTimeFormat().resolvedOptions().timeZone,
    repeat: "daily",
    every_seconds: null,
    wake: true,
    new_chat: false,
    bot_id: 1,
    session_id: 11,
    due_at_ms: new Date(2026, 11, 31, 9).getTime(),
    paused: false,
    requested: false,
    revision: 3,
    last_run: null,
    ...fields,
  };
}

export function ran(fields: Record<string, unknown> = {}) {
  return {
    id: 40,
    at_ms: new Date(2026, 11, 30, 9).getTime(),
    session_id: 11,
    cursor: 205,
    outcome: "done",
    manual: false,
    ...fields,
  };
}

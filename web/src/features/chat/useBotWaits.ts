import { useEffect, useMemo, useRef, useState } from "react";

import type { Engine } from "../connection";
import { RequestError } from "../connection/http";
import type { BotWait } from "./botWaits";

/** Only unfinished delegation needs a fallback when no chat event arrives. */
export const BOT_WAITS_REFRESH_MS = 10_000;
/** Fold a burst of tool outcomes into one snapshot, never one per token. */
export const BOT_WAITS_EVENT_MS = 250;

const EMPTY: readonly BotWait[] = [];
const CHANGES: Readonly<Record<string, true>> = {
  user: true,
  assignment: true,
  bot_message: true,
  check_back: true,
  result: true,
  error: true,
  assistant: true,
  ai_started: true,
  ai_failed: true,
  ai_cancelled: true,
  approval_requested: true,
  approval_denied: true,
  report: true,
};

interface Entry {
  readonly wait: BotWait;
  /** The server cursor used to read this row, for targeted refreshes. */
  readonly before: string | null;
}

interface Held {
  readonly scope: object;
  readonly waits: readonly BotWait[];
}

interface Refresh {
  event: bigint;
  revision: bigint;
  run: (reset: boolean) => void;
}

/** A visible chat's delegation snapshot, independent of streamed reply text. */
export function useBotWaits(
  engine: Engine,
  sessionId: bigint,
  visible: boolean,
  revision: bigint,
): readonly BotWait[] {
  const { key, botWaits: load } = engine;
  const log = engine.log ?? 0;
  const online = engine.status === "online";
  // Reopening or reconnecting must revalidate every page: access to old jobs
  // may have changed even when neither the pairing nor the log changed.
  const scope = useMemo(
    () => ({ key, log, sessionId, visible, online, load }),
    [key, log, sessionId, visible, online, load],
  );
  const [held, setHeld] = useState<Held>({ scope, waits: EMPTY });
  const waits = held.scope === scope ? held.waits : EMPTY;
  const targets = useMemo(() => {
    const ids = new Set<bigint>();
    for (const wait of waits) {
      if (wait.handoff_state === "open")
        ids.add(BigInt(wait.target_session_id));
    }
    return ids;
  }, [waits]);
  const event = useMemo(() => {
    for (let index = engine.events.length - 1; index >= 0; index -= 1) {
      const item = engine.events[index];
      if (
        item !== undefined &&
        CHANGES[item.kind] === true &&
        (item.sessionId === sessionId || targets.has(item.sessionId))
      ) {
        return item.cursor;
      }
    }
    return 0n;
  }, [engine.events, sessionId, targets]);
  const observed = useRef({ event, revision });
  const refresh = useRef<Refresh | null>(null);
  useEffect(() => {
    observed.current = { event, revision };
  }, [event, revision]);

  useEffect(() => {
    const { key, sessionId, visible, online, load } = scope;
    if (
      !visible ||
      !online ||
      key === "" ||
      load === undefined ||
      sessionId <= 0n
    )
      return undefined;
    const entries = new Map<number, Entry>();
    let shown: readonly BotWait[] = EMPTY;
    const lifetime = new AbortController();
    const work = { busy: false, dirty: false };
    let disabled = false;
    let timer: number | undefined;
    let controller: AbortController | undefined;

    const finish = (retry: boolean) => {
      work.busy = false;
      if (!lifetime.signal.aborted && !disabled && (work.dirty || retry)) {
        timer = window.setTimeout(
          () => {
            void run();
          },
          work.dirty ? BOT_WAITS_EVENT_MS : BOT_WAITS_REFRESH_MS,
        );
      }
    };
    const run = async () => {
      if (lifetime.signal.aborted || disabled) return;
      window.clearTimeout(timer);
      work.busy = true;
      work.dirty = false;
      const request = new AbortController();
      controller = request;
      // Stage only the changed rows; a failed page must not partially replace
      // the snapshot or require copying the complete history before each read.
      const updates = new Map<number, Entry>();
      const removed = new Set<number>();
      const fetched = new Set<string | null>();
      const head = new Set<number>();
      const initial = entries.size === 0;
      let retry = false;
      try {
        const groups = new Map<string | null, Set<number>>([[null, new Set()]]);
        for (const [id, { wait, before }] of entries) {
          if (wait.handoff_state !== "open" || wait.source_rewound) continue;
          let jobs = groups.get(before);
          if (jobs === undefined) {
            jobs = new Set();
            groups.set(before, jobs);
          }
          jobs.add(id);
        }
        // Discover new handoffs at the head, then refresh only the pages that
        // hold open work. Follow server cursors through split handoffs.
        for (const [start, pending] of groups) {
          if (start !== null && pending.size === 0) continue;
          let before = start;
          let known = false;
          for (;;) {
            if (fetched.has(before)) break;
            fetched.add(before);
            const page = await load(sessionId, before, request.signal);
            request.signal.throwIfAborted();
            if (BigInt(page.session_id) !== sessionId)
              throw new RequestError(0, "invalid");
            for (const wait of page.waits) {
              known ||= entries.has(wait.job_id);
              for (const jobs of groups.values()) jobs.delete(wait.job_id);
              const previous =
                updates.get(wait.job_id)?.wait ??
                entries.get(wait.job_id)?.wait;
              const same =
                previous !== undefined &&
                (Object.keys(wait) as (keyof BotWait)[]).every(
                  (field) => previous[field] === wait[field],
                );
              updates.set(wait.job_id, {
                wait: same ? previous : wait,
                before,
              });
              if (start === null) head.add(wait.job_id);
            }
            const oldest = page.waits.at(-1)?.handoff_id;
            for (const jobs of groups.values()) {
              for (const id of jobs) {
                const missing = entries.get(id);
                if (
                  page.next_before === null ||
                  (oldest !== undefined &&
                    missing !== undefined &&
                    missing.wait.handoff_id > oldest)
                ) {
                  jobs.delete(id);
                  removed.add(id);
                }
              }
            }
            const cursor = page.next_before;
            if (start === null && cursor === null) {
              for (const id of entries.keys()) {
                if (!head.has(id)) removed.add(id);
              }
            }
            if (
              cursor === null ||
              (pending.size === 0 && (start !== null || (!initial && known)))
            )
              break;
            if (fetched.has(cursor)) throw new RequestError(0, "invalid");
            before = cursor;
          }
        }
        for (const id of removed) entries.delete(id);
        for (const [id, entry] of updates) entries.set(id, entry);
        const updated: BotWait[] = [];
        // Head order is the server's ascending position within a handoff, not
        // job-id order. Existing historical positions stay in their old order.
        for (const id of head) {
          const wait = entries.get(id)?.wait;
          if (
            wait !== undefined &&
            !wait.source_rewound &&
            wait.handoff_state !== "cancelled"
          )
            updated.push(wait);
        }
        let open = false;
        for (const [id, { wait }] of entries) {
          if (wait.source_rewound || wait.handoff_state === "cancelled")
            continue;
          open ||= wait.handoff_state === "open";
          if (!head.has(id)) updated.push(wait);
        }
        updated.sort((a, b) => b.handoff_id - a.handoff_id);
        if (
          updated.length !== shown.length ||
          updated.some((wait, index) => wait !== shown[index])
        )
          shown = updated;
        setHeld((previous) =>
          previous.scope === scope && previous.waits === shown
            ? previous
            : { scope, waits: shown },
        );
        retry = open;
      } catch (error) {
        if (request.signal.aborted) return;
        disabled =
          error instanceof RequestError &&
          (error.status === 401 ||
            error.status === 403 ||
            error.status === 404 ||
            error.code === "unauthorized" ||
            error.code === "forbidden" ||
            error.code === "stale");
        if (disabled) {
          entries.clear();
          shown = EMPTY;
          setHeld({ scope, waits: EMPTY });
        } else retry = true;
      } finally {
        finish(retry);
      }
    };
    refresh.current = {
      ...observed.current,
      run: (reset) => {
        if (disabled) return;
        if (reset) {
          controller?.abort();
          entries.clear();
          shown = EMPTY;
          setHeld({ scope, waits: EMPTY });
        }
        if (work.busy) work.dirty = true;
        else {
          window.clearTimeout(timer);
          timer = window.setTimeout(() => {
            void run();
          }, BOT_WAITS_EVENT_MS);
        }
      },
    };
    void run();
    return () => {
      lifetime.abort();
      controller?.abort();
      window.clearTimeout(timer);
      refresh.current = null;
    };
  }, [scope]);

  useEffect(() => {
    const current = refresh.current;
    if (
      current === null ||
      (current.event === event && current.revision === revision)
    )
      return;
    const reset = current.revision !== revision;
    current.event = event;
    current.revision = revision;
    current.run(reset);
  }, [event, revision]);

  return visible && online ? waits : EMPTY;
}

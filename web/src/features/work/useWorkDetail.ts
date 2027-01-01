import { useEffect, useRef, useState } from "react";

import { RpcMethod } from "../../generated/croffle/v1/rpc_pb";
import { watch } from "../connection/changes";
import { RequestError } from "../connection/http";
import { readFiles, readOlder, readWork } from "./api";
import { paced } from "./store";
import { useWorkHere } from "./useWork";
import type { Body, ChangedFile, WorkDetail } from "./work";

/** Steps kept while more come in; the ones before are asked for again. */
const MAX_STEPS = 1000;

export type Problem = "failed" | "gone";

const problemOf = (error: unknown): Problem =>
  error instanceof RequestError && error.status === 400 ? "gone" : "failed";

/** `next` after the steps already held, where nothing is missing between. */
function joined(held: WorkDetail | null, next: WorkDetail): WorkDetail {
  const first = next.steps[0];
  if (held === null || !next.more || first === undefined) return next;
  const at = held.steps.findIndex(({ id }) => id === first.id);
  if (at < 0) return next;
  const steps = [...held.steps.slice(0, at), ...next.steps];
  const kept = steps.slice(-MAX_STEPS);
  return {
    ...next,
    steps: kept,
    more: held.more || kept.length < steps.length,
  };
}

export interface DetailState {
  /** Null until it is first read; what was read stays when that fails. */
  readonly detail: WorkDetail | null;
  readonly problem: Problem | null;
  readonly refresh: () => void;
  readonly older: {
    readonly loading: boolean;
    readonly failed: boolean;
    readonly load: () => void;
  };
}

/**
 * One session with its latest steps, for as long as it is on the page: read
 * once, and again when the engine says that something changed or the
 * connection is back.
 */
export function useWorkDetail(id: number): DetailState {
  const { store, online } = useWorkHere();
  const { key } = store;
  const [state, setState] = useState<{
    readonly detail: WorkDetail | null;
    readonly problem: Problem | null;
  }>({ detail: null, problem: null });
  const [older, setOlder] = useState({ loading: false, failed: false });
  const ask = useRef<() => void>(() => undefined);
  const life = useRef<AbortController | null>(null);

  useEffect(() => {
    if (!online) return undefined;
    const controller = new AbortController();
    life.current = controller;
    const read = paced(async (signal) => {
      try {
        const next = await readWork(key, id, signal);
        if (signal.aborted) return;
        setState(({ detail }) => ({
          detail: joined(detail, next),
          problem: null,
        }));
        store.told(next.work);
      } catch (error) {
        if (!signal.aborted) {
          setState(({ detail }) => ({ detail, problem: problemOf(error) }));
        }
        throw error;
      }
    }, controller.signal);
    ask.current = read;
    const unwatch = watch(key, [RpcMethod.ACP_DETAIL], read);
    read();
    return () => {
      controller.abort();
      unwatch();
      setOlder({ loading: false, failed: false });
    };
  }, [store, key, id, online]);

  const first = state.detail?.steps[0]?.id;
  return {
    ...state,
    refresh: () => {
      ask.current();
    },
    older: {
      ...older,
      load: () => {
        const signal = life.current?.signal;
        if (older.loading || first === undefined || signal === undefined) {
          return;
        }
        setOlder({ loading: true, failed: false });
        readOlder(key, id, first, signal).then(
          ({ steps, more }) => {
            if (signal.aborted) return;
            setOlder({ loading: false, failed: false });
            setState(({ detail, problem }) => ({
              detail:
                detail?.steps[0]?.id === first
                  ? { ...detail, steps: [...steps, ...detail.steps], more }
                  : detail,
              problem,
            }));
          },
          () => {
            if (!signal.aborted) setOlder({ loading: false, failed: true });
          },
        );
      },
    },
  };
}

export interface FilesState {
  /** Null until they are first read. */
  readonly files: readonly ChangedFile[] | null;
  readonly more: boolean;
  readonly failed: boolean;
  readonly retry: () => void;
}

/**
 * The first `pages` pages of the files session `id` changed, read while they
 * are on the page and `wanted`, and again with each change.
 */
export function useFiles(
  id: number,
  pages: number,
  wanted: boolean,
): FilesState {
  const { store, online } = useWorkHere();
  const { key } = store;
  const [state, setState] = useState<Omit<FilesState, "retry">>({
    files: null,
    more: false,
    failed: false,
  });
  const ask = useRef<() => void>(() => undefined);
  useEffect(() => {
    if (!online || !wanted) return undefined;
    const controller = new AbortController();
    const read = paced(async (signal) => {
      try {
        const files = new Map<string, ChangedFile>();
        let more = true;
        for (let page = 0; more && page < pages; page += 1) {
          const answer = await readFiles(key, id, files.size, signal);
          for (const file of answer.files) files.set(file.file, file);
          more = answer.more && answer.files.length > 0;
        }
        if (signal.aborted) return;
        setState({ files: [...files.values()], more, failed: false });
      } catch (error) {
        if (!signal.aborted) {
          setState((current) => ({ ...current, failed: true }));
        }
        throw error;
      }
    }, controller.signal);
    ask.current = read;
    const unwatch = watch(key, [RpcMethod.ACP_DETAIL], read);
    read();
    return () => {
      controller.abort();
      unwatch();
    };
  }, [key, id, pages, wanted, online]);
  return {
    ...state,
    retry: () => {
      ask.current();
    },
  };
}

export interface BodyState {
  readonly body: Body | null;
  readonly failed: boolean;
  readonly retry: () => void;
}

/** The body of step `stepId`, asked for once this is on the page. */
export function useBody(workId: number, stepId: number): BodyState {
  const { store, online } = useWorkHere();
  const [state, setState] = useState<{
    readonly of: number;
    readonly body: Body | null;
    readonly failed: boolean;
  }>({ of: stepId, body: null, failed: false });
  const [attempt, setAttempt] = useState(0);
  const current =
    state.of === stepId ? state : { of: stepId, body: null, failed: false };
  useEffect(() => {
    if (!online) return undefined;
    let gone = false;
    store.body(workId, stepId).then(
      (body) => {
        if (!gone) setState({ of: stepId, body, failed: false });
      },
      () => {
        if (!gone) setState({ of: stepId, body: null, failed: true });
      },
    );
    return () => {
      gone = true;
    };
  }, [store, online, workId, stepId, attempt]);
  return {
    body: current.body,
    failed: current.failed,
    retry: () => {
      setState({ of: stepId, body: null, failed: false });
      setAttempt((count) => count + 1);
    },
  };
}

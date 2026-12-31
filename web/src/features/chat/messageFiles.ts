/**
 * The files of a chat message: what they are, read from the engine once a
 * message with some comes near the view, and their originals, only when the
 * user asks to save one. The names stay in the memory of this page.
 */
import { useEffect, useState } from "react";

import type { ChatFile, Engine } from "../connection";
import { chatFiles } from "../connection/chatRpc";
import { RequestError } from "../connection/http";
import { whenThere } from "./images";

/** The lists read so far, of one device and event log at a time. */
let known = {
  scope: "",
  lists: new Map<bigint, readonly ChatFile[]>(),
};

function listsOf(scope: string): Map<bigint, readonly ChatFile[]> {
  if (known.scope !== scope) known = { scope, lists: new Map() };
  return known.lists;
}

/**
 * The `count` files of the event at `cursor`, read while `active`: null while
 * on their way, also from another server, `failed` when they could not be
 * read or that takes long.
 */
export function useMessageFiles(
  { key, log = 0 }: Pick<Engine, "key" | "log">,
  cursor: bigint,
  count: number,
  active: boolean,
): {
  readonly files: readonly ChatFile[] | null;
  readonly failed: boolean;
  readonly retry: () => void;
} {
  const scope = `${key}:${String(log)}`;
  const [failures, setFailures] = useState(0);
  const [tries, setTries] = useState(0);
  // The list itself is in `known`; this only shows it.
  const [, setRead] = useState(0);
  const files =
    known.scope === scope ? (known.lists.get(cursor) ?? null) : null;
  const wanted = active && key !== "" && files === null;

  useEffect(() => {
    if (!wanted) return;
    let current = true;
    const controller = new AbortController();
    const fail = () => {
      if (current) setFailures(tries + 1);
    };
    whenThere(
      async () => {
        const list = await chatFiles(key, cursor, controller.signal);
        // The others have yet to come.
        if (list.length < count) throw new RequestError(409, "conflict");
        return list;
      },
      controller.signal,
      fail,
    ).then((list) => {
      if (!current) return;
      listsOf(scope).set(cursor, list);
      setRead((reads) => reads + 1);
    }, fail);
    return () => {
      current = false;
      controller.abort();
    };
  }, [wanted, scope, key, cursor, count, tries]);

  return {
    files,
    failed: files === null && failures > tries,
    retry: () => {
      setTries(failures);
    },
  };
}

/** Lets the browser save `blob` as `name`. */
export function saveFile(blob: Blob, name: string): void {
  const link = document.createElement("a");
  link.href = URL.createObjectURL(blob);
  link.download = name;
  link.click();
  // The browser has taken it over by then.
  window.setTimeout(() => {
    URL.revokeObjectURL(link.href);
  }, 60_000);
}

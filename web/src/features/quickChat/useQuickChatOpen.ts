import { useLayoutEffect, useRef, type RefObject } from "react";

import type { Engine } from "../connection";
import { navigate, newChatPage } from "../shell/navigation";

interface Destination {
  readonly chatId: number | null;
  readonly botIds: readonly number[];
}

interface Pending extends Destination {
  key: string;
  refreshed: boolean;
}

function destination(value: unknown): Destination | null {
  if (typeof value !== "object" || value === null) return null;
  const { chatId, botIds } = value as Record<string, unknown>;
  const id = (n: unknown): n is number =>
    typeof n === "number" && Number.isSafeInteger(n) && n > 0;
  if (chatId !== null && !id(chatId)) return null;
  if (!Array.isArray(botIds) || !botIds.every(id)) return null;
  return { chatId, botIds };
}

/** Called only by a native event or after an engine snapshot commits. */
function tryOpen(held: RefObject<Pending | null>, engine: Engine): void {
  const pending = held.current;
  if (pending === null) return;
  // Native can foreground the main window before its stored key finishes
  // loading. Accept that first key, never a later replacement pairing.
  if (pending.key === "") {
    if (engine.key === "") {
      if (engine.status !== "connecting") held.current = null;
      return;
    }
    pending.key = engine.key;
  }
  if (pending.key !== engine.key) {
    held.current = null;
    return;
  }
  if (
    pending.chatId !== null &&
    !engine.tree?.chats.some((chat) => chat.id === pending.chatId)
  ) {
    if (!pending.refreshed) {
      pending.refreshed = true;
      engine.refresh();
    }
    return;
  }
  held.current = null;
  navigate(
    "workspace",
    pending.chatId === null
      ? newChatPage(pending.botIds)
      : String(pending.chatId),
  );
}

/** Wait for a newly-created quick chat rather than routing to a fallback. */
export function useQuickChatOpen(engine: Engine): void {
  const pending = useRef<Pending | null>(null);
  const current = useRef(engine);
  useLayoutEffect(() => {
    current.current = engine;
    tryOpen(pending, engine);
  }, [engine]);
  useLayoutEffect(() => {
    const open = (event: Event) => {
      const target = destination((event as CustomEvent<unknown>).detail);
      const latest = current.current;
      if (
        target === null ||
        (latest.key === "" && latest.status !== "connecting")
      )
        return;
      pending.current = { ...target, key: latest.key, refreshed: false };
      tryOpen(pending, latest);
    };
    window.addEventListener("croffle-open-quick-chat", open);
    return () => {
      window.removeEventListener("croffle-open-quick-chat", open);
    };
  }, []);
}

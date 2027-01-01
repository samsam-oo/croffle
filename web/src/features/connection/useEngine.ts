import { useEffect, useMemo, useState, useSyncExternalStore } from "react";

import type { Engine } from "./types";

import { useLocale } from "../../i18n";
import { EngineClient, MESSAGES, type Snapshot } from "./client";
import { RequestError } from "./http";

type Actions = Omit<Required<Engine>, keyof Snapshot | "live" | "roomSignals">;

/**
 * An async handler (upload, approval, notification reply, etc.) can outlive
 * its component. Never run its next step on a replacement key's socket or
 * interpret an ID from the previous workspace in the new one.
 */
function forPairing(client: EngineClient, key: string): Actions {
  const current = () => client.getSnapshot().key === key;
  const stale = () => Promise.reject(new RequestError(0, "stale"));
  return {
    pair: (input) => {
      if (current()) client.pair(input);
    },
    disconnect: () => {
      if (current()) client.logout();
    },
    send: (...args) => current() && client.send(...args),
    holdSend: (...args) => {
      if (current()) client.holdSend(...args);
    },
    retrySend: (id) =>
      current() ? client.retrySend(id) : Promise.resolve(false),
    discardSend: (id) => {
      if (current()) client.discardSend(id);
    },
    decide: (...args) => {
      if (current()) client.decide(...args);
    },
    cancel: (...args) =>
      current() ? client.cancel(...args) : Promise.resolve(false),
    grant: (...args) =>
      current() ? client.grant(...args) : Promise.resolve(false),
    renameNode: (...args) =>
      current() ? client.renameNode(...args) : Promise.resolve(false),
    revoke: (id) => {
      if (current()) client.revoke(id);
    },
    createBot: (name, onCreated, ai, imported) => {
      if (current()) return client.createBot(name, onCreated, ai, imported);
      if (imported === undefined) return undefined;
      return Promise.resolve(MESSAGES.notConnected);
    },
    refresh: () => {
      if (current()) client.refresh();
    },
    changeTree: (...args) => (current() ? client.changeTree(...args) : stale()),
    history: (...args) => (current() ? client.history(...args) : stale()),
    botWaits: (...args) => (current() ? client.botWaits(...args) : stale()),
    botReply: (...args) => (current() ? client.botReply(...args) : stale()),
    searchMessages: (...args) =>
      current() ? client.searchMessages(...args) : stale(),
    uploadImage: (image) => (current() ? client.uploadImage(image) : stale()),
    uploadFile: (file) => (current() ? client.uploadFile(file) : stale()),
    quotes: (...args) => (current() ? client.quotes(...args) : stale()),
    react: (...args) => (current() ? client.react(...args) : stale()),
    posts: (...args) => (current() ? client.posts(...args) : stale()),
    adjacent: (...args) => (current() ? client.adjacent(...args) : stale()),
    branches: {
      fork: (...args) => (current() ? client.fork(...args) : stale()),
      rewind: (...args) => (current() ? client.rewind(...args) : stale()),
      restore: (...args) => (current() ? client.restore(...args) : stale()),
    },
    markRead: (mark) => {
      if (current()) client.markRead(mark);
    },
  };
}

/**
 * The engine connection of this app: one client per mounted component,
 * started on mount and closed on unmount. Remounting (StrictMode) reuses the
 * same client, so a pairing in flight is never redeemed twice. A piece of a
 * reply renders nothing here: see `useLive`.
 */
export function useEngine(): Engine {
  const [client] = useState(() => new EngineClient());
  const snapshot = useSyncExternalStore(client.subscribe, client.getSettled);

  useEffect(() => {
    client.start();
    return client.stop;
  }, [client]);

  // Another language makes it another text, and so another engine.
  useLocale();
  const { key, error } = snapshot;
  const actions = useMemo(() => {
    const { uploadImage, uploadFile, quotes, branches, ...base } = forPairing(
      client,
      key,
    );
    const live = {
      subscribe: client.subscribe,
      events: () => client.getSnapshot().events,
    };
    return {
      base: {
        ...base,
        live,
        roomSignals: { subscribe: client.subscribeRooms },
      },
      uploadImage,
      uploadFile,
      quotes,
      branches,
    };
  }, [client, key]);

  return useMemo(() => {
    const { tree, chatImages, chatFiles, chatReplies, chatBranches, ...rest } =
      snapshot;
    return {
      ...rest,
      error,
      ...actions.base,
      ...(tree === null ? {} : { tree }),
      ...(chatImages ? { uploadImage: actions.uploadImage } : {}),
      ...(chatFiles ? { uploadFile: actions.uploadFile } : {}),
      ...(chatReplies ? { quotes: actions.quotes } : {}),
      branches: chatBranches ? actions.branches : null,
    };
  }, [snapshot, error, actions]);
}

const never = () => () => undefined;

/** `engine` with its events up to date, also with the pieces of a reply. */
export function useLive(engine: Engine): Engine {
  const { live } = engine;
  const events = useSyncExternalStore(
    live?.subscribe ?? never,
    live?.events ?? (() => engine.events),
  );
  return useMemo(
    () => (events === engine.events ? engine : { ...engine, events }),
    [engine, events],
  );
}

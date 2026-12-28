import { useEffect, useEffectEvent, useRef, useState } from "react";

import type { BotModel, Engine } from "../connection";
import type { BotImport } from "./botImport";

/** One use of `create`, for the engine paired then. */
interface Request {
  readonly key: string;
}

/** Creates bots, and tells which one to open. */
export interface CreateBot {
  /** Without `ai`, the engine's default account and model apply. */
  readonly create: (
    name: string,
    ai?: BotModel,
    imported?: BotImport,
  ) => Promise<string | null> | undefined;
  /** Leaves the bot being created alone, as the user went elsewhere. */
  readonly forget: () => void;
}

/**
 * Creates bots through the engine and calls `onListed` once with the ID of
 * the bot created last from here, as soon as the engine created it, `bots`
 * holds it, and `ready` is true, in whatever order that happens. A bot is
 * told by its primary session, so none added elsewhere is taken for it, nor
 * is one of an engine paired before.
 */
export function useCreateBot(
  engine: Pick<Engine, "key" | "bots" | "createBot">,
  ready: boolean,
  onListed: (botId: number) => void,
): CreateBot {
  const { key, bots, createBot } = engine;
  const wanted = useRef<Request | null>(null);
  const [created, setCreated] = useState<{
    readonly request: Request;
    readonly sessionId: bigint;
  } | null>(null);
  const listedId =
    ready && created?.request.key === key
      ? bots.find((bot) => bot.sessionId === created.sessionId)?.id
      : undefined;
  const open = useEffectEvent(onListed);

  useEffect(() => {
    if (listedId === undefined || wanted.current !== created?.request) {
      return;
    }
    wanted.current = null;
    open(listedId);
  }, [created, listedId]);

  return {
    create(name, ai, imported) {
      const request = { key };
      wanted.current = request;
      const onCreated = (sessionId: bigint) => {
        // A late answer must not overwrite a newer bot waiting for the list.
        if (wanted.current === request) setCreated({ request, sessionId });
      };
      if (imported !== undefined) {
        return createBot(name, onCreated, ai, imported);
      }
      return ai === undefined
        ? createBot(name, onCreated)
        : createBot(name, onCreated, ai);
    },
    forget() {
      wanted.current = null;
    },
  };
}

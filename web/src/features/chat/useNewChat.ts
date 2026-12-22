import { useRef, useState } from "react";

import type { ChatModels } from "../ai/ChatAiModel";
import { NEW_CHAT_TITLE, type Engine, type ModelOverride } from "../connection";
import { RequestError } from "../connection/http";
import type { Recipients } from "./recipients";

/** Stands for the chat not created yet; no engine session has this ID. */
export const NEW_SESSION = 0n;

/** Why the chat could not be created; nothing was sent. */
function createProblem(error: unknown): string {
  if (error instanceof RequestError) {
    switch (error.status) {
      case 400:
      case 404:
      case 409:
        return "Not sent. The engine refused this chat. Check who it is to and try again.";
      case 429:
        return "Not sent. Too many requests at once. Wait a moment and try again.";
    }
  }
  return "Not sent. Check the connection and try again.";
}

/** The one unsent new chat of this page. */
export interface NewChatDraft {
  /** Who it was last to; null before it was first opened. */
  readonly to: Recipients | null;
  /** The chat is being created for the message. */
  readonly sending: boolean;
  /** Why the last try created nothing. */
  readonly problem: string | null;
  /** Opens it to bot `botId`, unless its text waits for who it was to. */
  readonly begin: (botId: number) => void;
  readonly choose: (to: Recipients) => void;
  /** Creates the chat, then sends `text` as its first message. */
  readonly send: (
    to: Recipients,
    text: string,
    override: ModelOverride | undefined,
  ) => void;
}

interface State {
  readonly key: string;
  readonly to: Recipients | null;
  readonly sending: boolean;
  readonly problem: string | null;
}

const BLANK = { to: null, sending: false, problem: null };

/**
 * The new chat before its first message: who it is to, kept in memory with
 * its text (`drafts` under `NEW_SESSION`) and model picks. The chat is
 * created only when its first message is sent, one at a time; both go on
 * while the user looks at another chat. A failure to create keeps
 * everything. Once created, the text and picks belong to the new chat:
 * `onCreated` gets its ID and whether the engine took the message; if it did
 * not, the text waits there, so trying again never creates a second chat.
 */
export function useNewChat({
  engine,
  drafts,
  models,
  onCreated,
}: {
  readonly engine: Engine;
  readonly drafts: Map<bigint, string>;
  readonly models: ChatModels;
  readonly onCreated: (id: number, sent: boolean) => void;
}): NewChatDraft {
  const { key } = engine;
  const [held, setHeld] = useState<State>({ key, ...BLANK });
  if (held.key !== key) {
    setHeld({ key, ...BLANK });
  }
  const running = useRef(false);
  /** Changes the draft unless another engine's took its place. */
  const change = (patch: Partial<State>) => {
    setHeld((current) =>
      current.key === key ? { ...current, ...patch } : current,
    );
  };

  return {
    to: held.to,
    sending: held.sending,
    problem: held.problem,
    begin(botId) {
      if (!held.sending && !drafts.has(NEW_SESSION)) {
        change({ to: [botId], problem: null });
      }
    },
    choose(to) {
      change({ to, problem: null });
    },
    send(to, text, override) {
      const { changeTree } = engine;
      const lead = to[0];
      if (running.current || lead === undefined || changeTree === undefined) {
        return;
      }
      running.current = true;
      change({ to, sending: true, problem: null });
      // Always a chat of its own, also to bots another chat is with.
      changeTree({
        op: "chat",
        bot_id: lead,
        members: to.length > 1 ? to : [],
        title: NEW_CHAT_TITLE,
        folder_id: null,
      }).then(
        (id) => {
          running.current = false;
          const sessionId = BigInt(id);
          const sent =
            override === undefined
              ? engine.send(sessionId, text)
              : engine.send(sessionId, text, override);
          for (const bot of engine.bots) {
            const draft = { ...bot, sessionId: NEW_SESSION };
            const pick = models.get(draft);
            if (pick === undefined) continue;
            models.set(draft, null);
            if (to.includes(bot.id)) {
              models.set({ ...bot, sessionId }, pick);
            }
          }
          drafts.delete(NEW_SESSION);
          if (!sent) drafts.set(sessionId, text);
          change({ to: null, sending: false });
          onCreated(id, sent);
        },
        (error: unknown) => {
          running.current = false;
          change({ sending: false, problem: createProblem(error) });
        },
      );
    },
  };
}

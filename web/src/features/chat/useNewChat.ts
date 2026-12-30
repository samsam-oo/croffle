import { useRef, useState } from "react";

import { useT, type PlainKey } from "../../i18n";
import { haptic } from "../../ios";
import type { ChatModels } from "../ai/ChatAiModel";
import {
  type Attachments,
  NEW_CHAT_TITLE,
  type Engine,
  type ModelOverride,
  type SentFile,
  type SentImage,
} from "../connection";
import { RequestError } from "../connection/http";
import { attachmentsOf, uploadAll, uploadProblem } from "./attachments";
import type { Recipients } from "./recipients";

/** Stands for the chat not created yet; no engine session has this ID. */
export const NEW_SESSION = 0n;

/** Why the chat could not be created; nothing was sent. */
function createProblem(error: unknown): PlainKey {
  if (error instanceof RequestError) {
    switch (error.status) {
      case 400:
      case 404:
      case 409:
        return "composer.new.refused";
      case 429:
        return "composer.send.limited";
    }
  }
  return "composer.send.failed";
}

/** The first message, shown while its chat is being created. */
export interface FirstMessage {
  readonly text: string;
  readonly images: readonly SentImage[];
  readonly files: readonly SentFile[];
  readonly sentAtMs: number;
}

/** The unsent private chat. A shared chat never takes over this draft. */
export interface NewChatDraft {
  /** Who it is to, or was last; null before it was first opened. */
  readonly to: Recipients | null;
  /** The chat is being created for the message. */
  readonly sending: boolean;
  /** That message, whose draft is kept until then; null while there is none. */
  readonly message: FirstMessage | null;
  /** Why the last try created nothing. */
  readonly problem: string | null;
  /** Changes who it is to; several bots drop every model pick made for it. */
  readonly choose: (to: Recipients) => void;
  /**
   * Creates the chat, then sends `text` as its first message, with the
   * images and files attached to the draft, which are uploaded before.
   */
  readonly send: (
    to: Recipients,
    text: string,
    override: ModelOverride | undefined,
  ) => void;
}

interface State {
  readonly key: string;
  readonly to: Recipients | null;
  readonly message: FirstMessage | null;
  readonly problem: PlainKey | null;
}

const BLANK = { to: null, message: null, problem: null };

/**
 * The new chat before its first message: who it is to, kept in memory with
 * its text, images and files (`drafts` under `NEW_SESSION`) and model picks. While
 * its page is open the address names who it is to, which the workspace
 * chooses here. The chat is created only when its first message is sent, one
 * at a time; both go on while the user looks at another chat. A failure to
 * create keeps everything. Once created, the text, attachments, and picks
 * belong to the new chat: `onCreated` gets its ID and whether the engine took
 * the message; if it did not, the text and attachments wait there, so trying
 * again never creates a second chat.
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
  const t = useT();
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

  const choose = (to: Recipients) => {
    // A group's bots answer with their saved models, so no pick is kept
    // for it, nor comes back once it is to one bot again.
    if (to.length > 1) {
      for (const bot of engine.bots) {
        models.set({ ...bot, sessionId: NEW_SESSION }, null);
      }
    }
    change({ to, problem: null });
  };

  return {
    to: held.to,
    sending: held.message !== null,
    message: held.message,
    problem: held.problem === null ? null : t(held.problem),
    choose,
    send(to, text, override) {
      const { changeTree } = engine;
      const lead = to[0];
      const attachments = attachmentsOf(drafts);
      const { images, files } = attachments.get(NEW_SESSION);
      const attached = images.length + files.length > 0;
      if (running.current || lead === undefined || changeTree === undefined) {
        return;
      }
      running.current = true;
      change({
        to,
        message: { text, images, files, sentAtMs: Date.now() },
        problem: null,
      });
      // Always a chat of its own, also to bots another chat is with.
      const create = () =>
        changeTree({
          op: "chat",
          bot_id: lead,
          members: to.length > 1 ? to : [],
          title: NEW_CHAT_TITLE,
          folder_id: null,
        });
      let uploaded: Attachments | undefined;
      let describe = createProblem;
      let created: Promise<number>;
      if (attached) {
        // First, so an upload that fails leaves no empty chat behind.
        describe = uploadProblem;
        created = uploadAll({ images, files }, engine).then((done) => {
          uploaded = done;
          describe = createProblem;
          return create();
        });
      } else {
        created = create();
      }
      created.then(
        (id) => {
          running.current = false;
          const sessionId = BigInt(id);
          const sent =
            uploaded !== undefined
              ? engine.send(sessionId, text, override, uploaded)
              : override === undefined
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
          if (sent) haptic("impact");
          else drafts.set(sessionId, text);
          if (attached) {
            if (sent) attachments.clear(NEW_SESSION);
            else attachments.move(NEW_SESSION, sessionId);
          }
          change({ to: null, message: null });
          onCreated(id, sent);
        },
        (error: unknown) => {
          running.current = false;
          change({ message: null, problem: describe(error) });
        },
      );
    },
  };
}

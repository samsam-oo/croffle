import { useCallback, useEffect, useMemo, useSyncExternalStore } from "react";
import { flushSync } from "react-dom";
import type { RefObject } from "react";

import type { PlainKey } from "../../i18n";
import { haptic } from "../../ios";
import type { Engine, ModelOverride } from "../connection";
import { RequestError } from "../connection/http";
import { adopt, attachmentsOf } from "./attachments";
import type { ComposerHandle, Returned } from "./Composer";
import { copiesOf, type Copies } from "./copies";
import {
  readersOf,
  shownMentions,
  wireText,
  type Participant,
} from "./mention";
import { repliesOf } from "./replies";
import { takeBacksOf, type TakeBack } from "./takeBacks";
import type { Item } from "./timeline";

type Message = Extract<Item, { type: "user" }>;

/** Why the engine took nothing back, or brought nothing back. */
function problemOf(error: unknown): PlainKey {
  const code = error instanceof RequestError ? error.code : null;
  return code === "conflict"
    ? "chat.takeBack.conflict"
    : code === "limited"
      ? "chat.takeBack.limited"
      : "chat.takeBack.failed";
}

/** Stays the same while the message being edited changes. */
export interface TakeBackActions {
  readonly start: (kind: TakeBack["kind"], message: Message) => void;
  /** Changes the text of an edit. */
  readonly write: (text: string) => void;
  readonly cancel: () => void;
  /** Takes the message back and sends `text`, as the engine gets it. */
  readonly resend: (
    message: Message,
    text: string,
    override: ModelOverride | undefined,
  ) => void;
  /** Takes the message back and puts it in the message field. */
  readonly rewind: (message: Message) => void;
  /** Brings back what rewind `id` took; why it could not, if so. */
  readonly undo: (id: bigint) => Promise<PlainKey | null>;
}

export interface Taking {
  /** The message about to be taken back. */
  readonly open: TakeBack | null;
  readonly actions: TakeBackActions;
}

/**
 * Editing a message of the chat `sessionId` and going back to before one.
 * Both go on at the engine whatever shows meanwhile. Until it took the message
 * back, nothing changed and the text stays where it is; from then on the new
 * text is a message on its way or one not sent, or it is in the draft.
 */
export function useTakeBack({
  engine,
  sessionId,
  drafts,
  composer,
  participants,
  gone,
}: {
  readonly engine: Pick<Engine, "key" | "branches" | "send" | "holdSend">;
  readonly sessionId: bigint;
  readonly drafts: Map<bigint, string>;
  readonly composer: RefObject<ComposerHandle | null>;
  readonly participants: readonly Participant[];
  /** Whether the message at that cursor shows no longer. */
  readonly gone: (cursor: bigint) => boolean;
}): Taking {
  const store = takeBacksOf(drafts);
  const open = useSyncExternalStore(store.subscribe, () =>
    store.get(sessionId),
  );
  useEffect(
    () => store.show(sessionId, composer),
    [store, sessionId, composer],
  );
  const { key, branches, send, holdSend } = engine;

  /** Takes `message` back; null, with the reason shown, when it could not. */
  const takeBack = useCallback(
    async (message: Message) => {
      const cursor = BigInt(message.key);
      if (
        branches === undefined ||
        branches === null ||
        store.get(sessionId)?.busy !== false
      ) {
        return null;
      }
      store.change(sessionId, { busy: true, problem: null });
      let copies: Copies;
      try {
        copies = await copiesOf(key, cursor, message.images, message.files);
      } catch {
        store.change(sessionId, {
          busy: false,
          problem: "chat.takeBack.attachments",
        });
        return null;
      }
      try {
        return { rewound: await branches.rewind(sessionId, cursor), copies };
      } catch (error) {
        store.change(sessionId, { busy: false, problem: problemOf(error) });
        return null;
      }
    },
    [store, sessionId, key, branches],
  );

  const resend = useCallback(
    (message: Message, text: string, override: ModelOverride | undefined) => {
      void takeBack(message).then((taken) => {
        if (taken === null) return;
        const { rewound, copies } = taken;
        const sent = [
          sessionId,
          text,
          override,
          {
            imageIds: rewound.images.map(({ id }) => id),
            images: copies.images,
            fileIds: rewound.files.map(({ id }) => id),
            files: copies.files,
          },
          message.replyTo,
        ] as const;
        store.close(sessionId);
        if (send(...sent)) {
          haptic("impact");
        } else {
          holdSend?.(...sent);
        }
      });
    },
    [store, sessionId, takeBack, send, holdSend],
  );

  /** Puts `message` before the draft, also while its field does not show. */
  const giveBack = useCallback(
    (message: Returned) => {
      const field = store.field(sessionId);
      if (field !== null) {
        field.restore(message);
        return;
      }
      const { text, images, files = [], replyTo = 0n } = message;
      const draft = drafts.get(sessionId) ?? "";
      const apart = text === "" || draft === "" ? "" : "\n\n";
      drafts.set(sessionId, text + apart + draft);
      attachmentsOf(drafts).restore(sessionId, { images, files });
      if (replyTo !== 0n) repliesOf(drafts).set(sessionId, replyTo);
    },
    [store, sessionId, drafts],
  );

  const rewind = useCallback(
    (message: Message) => {
      void takeBack(message).then((taken) => {
        if (taken === null) return;
        const { rewound, copies } = taken;
        // Sent within minutes, they need no upload.
        rewound.images.forEach(({ id }, index) => {
          const image = copies.images[index]?.image;
          if (image !== undefined) adopt(image, id);
        });
        rewound.files.forEach(({ id }, index) => {
          const file = copies.files[index]?.data;
          if (file !== undefined) adopt(file, id);
        });
        const returned = {
          text: message.text,
          ...copies,
          replyTo: message.replyTo,
        };
        store.give(sessionId, {
          rewind: rewound.id,
          message: returned,
          replyTo: repliesOf(drafts).get(sessionId),
        });
        // The field is there to be focused before the text goes in.
        flushSync(() => {
          store.close(sessionId);
        });
        giveBack(returned);
      });
    },
    [store, sessionId, drafts, takeBack, giveBack],
  );

  const undo = useCallback(
    async (id: bigint): Promise<PlainKey | null> => {
      if (branches === undefined || branches === null) {
        return "chat.takeBack.failed";
      }
      try {
        await branches.restore(sessionId, id);
      } catch (error) {
        return error instanceof RequestError && error.code === "conflict"
          ? "chat.rewound.conflict"
          : "chat.rewound.failed";
      }
      const given = store.take(sessionId, id);
      if (given !== null) store.field(sessionId)?.withdraw(given);
      return null;
    },
    [store, sessionId, branches],
  );

  // Another device took it back, or this one did and never heard of it.
  const lost = open !== null && !open.busy && gone(open.cursor) ? open : null;
  useEffect(() => {
    if (lost === null || store.get(sessionId) !== lost) return;
    store.close(sessionId);
    const { text, original, problem } = lost;
    if (text !== original || problem !== null) {
      // Once the field is no longer held for it.
      queueMicrotask(() => {
        giveBack({ text: wireText(text, participants), images: [], files: [] });
      });
    }
  }, [lost, store, sessionId, participants, giveBack]);

  const actions = useMemo<TakeBackActions>(
    () => ({
      start: (kind, message) => {
        store.open(
          sessionId,
          kind,
          BigInt(message.key),
          shownMentions(
            message.text,
            readersOf(message.text, message.botId, participants),
          ),
        );
      },
      write: (text) => {
        store.change(sessionId, { text, problem: null });
      },
      cancel: () => {
        if (store.get(sessionId)?.busy === false) store.close(sessionId);
      },
      resend,
      rewind,
      undo,
    }),
    [store, sessionId, participants, resend, rewind, undo],
  );
  return { open, actions };
}

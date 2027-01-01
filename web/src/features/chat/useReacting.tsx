import { SmilePlus } from "lucide-react";
import { useCallback, useMemo, useState, type ReactNode } from "react";

import { t, useT } from "../../i18n";
import { DialogExit, type Anchor, type Strip } from "../../ui";
import { EmojiPicker, type EmojiLimit } from "./EmojiPicker";
import { noteEmoji } from "./emojiChoices";
import type { MessageAction } from "./MessageFoot";
import {
  AskedReactions,
  givenBy,
  MAX_OWN_REACTIONS,
  withGiven,
  type Reaction,
} from "./reactionState";
import { ReactionStrip, type Reacting } from "./Reactions";

/** How the messages of a chat get reactions; stable. */
export interface ReactionSource {
  /** The user, as `Reaction.by` names them. */
  readonly me: string;
  /** Whether one can react here; else the reactions only show. */
  readonly open: boolean;
  /**
   * The reactions of the message with that key, as the log has them; null
   * where it can have none.
   */
  readonly of: (key: string) => readonly Reaction[] | null;
  /** Why nobody can react now; null when one can. */
  readonly blocked: () => string | null;
  /** Where not every emoji can be given. */
  readonly limit?: (() => EmojiLimit | undefined) | undefined;
  readonly send: (key: string, emoji: string, on: boolean) => Promise<void>;
  /** What to say where `send` was refused. */
  readonly explain: (error: unknown) => string;
}

/** What the picker is open for. */
interface Picking {
  readonly key: string;
  readonly own: ReadonlySet<string>;
  readonly limit: EmojiLimit | undefined;
  readonly anchor: Anchor;
  readonly opener: Element | null;
}

/** What a menu or a bar offers for a message: the reactions, or why not. */
type Offer = { readonly strip: Strip } | { readonly action: MessageAction };

/**
 * Reactions to the messages of a chat: what its rows need of them, what its
 * menus offer, and the picker, `overlay`, to render once. Each shows from the
 * press on; `tell` says why one was taken back.
 */
export function useReacting(
  source: ReactionSource | undefined,
  tell: (problem: () => string) => void,
): {
  readonly reacting: Reacting;
  readonly offer: (key: string | undefined) => Offer | null;
  readonly overlay: ReactNode;
} {
  const say = useT();
  const [asked] = useState(() => new AskedReactions());
  const [picking, setPicking] = useState<Picking | null>(null);
  const me = source?.me ?? "";
  const open = source?.open === true;

  const react = useCallback(
    (key: string, emoji: string, on: boolean) => {
      if (source === undefined) return;
      const blocked = source.blocked();
      if (blocked !== null) {
        tell(() => blocked);
        return;
      }
      const own = givenBy(
        withGiven(source.of(key) ?? [], asked.of(key), source.me),
        source.me,
      );
      if (on && own.size >= MAX_OWN_REACTIONS) {
        tell(() => t("chat.react.full", { count: MAX_OWN_REACTIONS }));
        return;
      }
      if (on) noteEmoji(emoji);
      asked.ask(
        key,
        emoji,
        on,
        (now) => source.send(key, emoji, now),
        (error) => {
          tell(() => source.explain(error));
        },
      );
    },
    [source, asked, tell],
  );

  const offer = useCallback(
    (key: string | undefined): Offer | null => {
      const known = key === undefined ? null : (source?.of(key) ?? null);
      if (source?.open !== true || key === undefined || known === null) {
        return null;
      }
      const blocked = source.blocked();
      if (blocked !== null) {
        return {
          action: {
            id: "react",
            label: say("chat.react"),
            icon: SmilePlus,
            run: () => {
              tell(() => blocked);
            },
          },
        };
      }
      const own = givenBy(
        withGiven(known, asked.of(key), source.me),
        source.me,
      );
      return {
        strip: {
          label: say("chat.react"),
          content: (
            <ReactionStrip
              own={own}
              onPick={(emoji, on) => {
                react(key, emoji, on);
              }}
              onMore={(anchor) => {
                setPicking({
                  key,
                  own,
                  limit: source.limit?.(),
                  anchor,
                  opener: document.activeElement,
                });
              }}
            />
          ),
        },
      };
    },
    [source, asked, react, say, tell],
  );

  const reacting = useMemo<Reacting>(
    () => ({ asked, me, onReact: open ? react : undefined }),
    [asked, me, open, react],
  );
  const overlay = (
    <DialogExit>
      {picking === null ? null : (
        <EmojiPicker
          anchor={picking.anchor}
          opener={picking.opener}
          own={picking.own}
          limit={picking.limit}
          onPick={(emoji) => {
            setPicking(null);
            react(picking.key, emoji, !picking.own.has(emoji));
          }}
          onClose={() => {
            setPicking(null);
          }}
        />
      )}
    </DialogExit>
  );
  return { reacting, offer, overlay };
}

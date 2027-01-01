import {
  Copy,
  GitFork,
  Link2,
  Pencil,
  Reply,
  TextSelect,
  Trash2,
  Undo2,
} from "lucide-react";
import { useCallback, type ReactNode } from "react";

import { useT } from "../../i18n";
import { useQuickActions, type QuickAction } from "../../ui";
import { forkProblem } from "../roster/TreeDialogModel";
import type { MessageAction, MessageBar } from "./MessageFoot";
import type { MessageMenuEvent } from "./MessageText";
import { exactTime } from "./messageTime";
import type { Reacting } from "./Reactions";
import { reveal } from "./text";
import { useMessageLink } from "./useMessageLink";
import { useReacting, type ReactionSource } from "./useReacting";

/** A message, as far as what can be done with it goes. */
export interface MessageTarget {
  /** Its key where messages have links or can be answered. */
  readonly key?: string;
  /** The text as shown, mentions named; empty for images alone. */
  readonly text: string;
  /** When it was sent, in milliseconds; undefined when not known. */
  readonly at?: number | undefined;
  /**
   * It was not sent: the ways out, in place of answering it. Without `edit`
   * where this page lacks what it came with.
   */
  readonly unsent?:
    | {
        readonly edit: (() => void) | undefined;
        readonly discard: () => void;
      }
    | undefined;
}

/**
 * A message as it is copied: the Markdown as written, with leading mentions
 * named and hidden characters spelled out as code points the way the bubble
 * shows them.
 */
function copyOf(shown: string): string {
  return reveal(shown)
    .map((segment) => (segment.hidden ? segment.code : segment.text))
    .join("");
}

/** What else a chat with bots can do with the messages whose keys it `takes`. */
export interface Branching {
  readonly forks: (key: string) => boolean;
  /** Copies the chat up to the message into a new one. */
  readonly onFork: (key: string) => Promise<void>;
  /** Whether it is one of the user's, to edit and to go back to. */
  readonly takes: (key: string) => boolean;
  readonly onEdit: (key: string) => void;
  readonly onRewind: (key: string) => void;
}

function entryOf({ label, icon, run }: MessageAction): QuickAction {
  return { label, icon, onSelect: run };
}

/** Room between the bar and the reactions that open under it, in px. */
const STRIP_GAP = 4;

/** What takes a message, or what follows it, away. */
const TAKES_BACK = new Set(["rewind", "delete", "discard"]);

/**
 * The menu of a message, what takes it back set apart. Reactions are a strip
 * of their own, or first where they only tell why there are none now. A bot's
 * chat is edited from the bar, which a finger has not.
 */
function entriesOf(
  actions: readonly MessageAction[],
  touch: boolean,
): readonly QuickAction[] {
  const offered = touch
    ? actions
    : actions.filter(({ id, bar }) => !(id === "edit" && bar === true));
  return offered.map((action) => ({
    ...entryOf(action),
    apart: !touch && TAKES_BACK.has(action.id),
  }));
}

/**
 * What can be done with a chat's messages. Render `overlays` once. `open`
 * takes what a message's bubble reports and opens the menu, and `barOf` is
 * the bar below that message; both stay the same while the options do. One
 * list makes the two, in the same order. `copy` does what "Copy" does with a
 * text, and says so. `reacting` is what the rows need to show reactions.
 */
export function useMessageActions<T extends MessageTarget>({
  urlOf,
  answers,
  onReply,
  branching,
  reactions,
  others,
}: {
  /** The link to the message with that key; null, or left out, for none. */
  readonly urlOf?: (key: string) => string | null;
  /** Whether the message with that key can be answered; left out, all can. */
  readonly answers?: (key: string) => boolean;
  /** Answers it; undefined while nothing can be answered. */
  readonly onReply?: ((target: T) => void) | undefined;
  /** Left out where the chat can neither be forked nor go back. */
  readonly branching?: Branching | undefined;
  /** Left out where no message gets reactions. */
  readonly reactions?: ReactionSource | undefined;
  /** What else a kind of chat offers for a message, stable. */
  readonly others?: ((target: T) => readonly MessageAction[]) | undefined;
}): {
  readonly open: (event: MessageMenuEvent, target: T) => void;
  readonly barOf: (target: T) => MessageBar;
  readonly copy: (shown: string) => void;
  readonly reacting: Reacting;
  readonly overlays: ReactNode;
} {
  const t = useT();
  const { open: openActions, menu } = useQuickActions();
  const { copyLink, copyMessage, tell, feedback } = useMessageLink();
  const { reacting, offer, overlay } = useReacting(reactions, tell);
  const copy = useCallback(
    (shown: string) => {
      copyMessage(copyOf(shown));
    },
    [copyMessage],
  );
  /**
   * All of them. `held` is the bubble a finger rests on. In a menu `beside`
   * the copying of something in the message, the names say what is copied, as
   * that of the text always does on a right click (`clicked`).
   */
  const actionsOf = useCallback(
    (
      target: T,
      {
        held = null,
        beside = false,
        clicked = false,
      }: {
        readonly held?: HTMLElement | null;
        readonly beside?: boolean;
        readonly clicked?: boolean;
      } = {},
    ): readonly MessageAction[] => {
      const { key, text, unsent } = target;
      const url = key === undefined ? null : (urlOf?.(key) ?? null);
      return [
        ...(onReply !== undefined &&
        key !== undefined &&
        unsent === undefined &&
        answers?.(key) !== false
          ? [
              {
                id: "reply",
                label: t("chat.message.reply"),
                icon: Reply,
                bar: true,
                run: () => {
                  onReply(target);
                },
              },
            ]
          : []),
        ...(unsent?.edit === undefined
          ? []
          : [
              {
                id: "restore",
                label: t("chat.send.edit"),
                icon: Pencil,
                bar: true,
                run: unsent.edit,
              },
            ]),
        ...(text === ""
          ? []
          : [
              {
                id: "copy",
                label: t(
                  beside || clicked ? "menu.copyMessage" : "chat.message.copy",
                ),
                icon: Copy,
                bar: true,
                run: () => {
                  copy(text);
                },
              },
            ]),
        ...(held === null
          ? []
          : [
              {
                id: "select",
                label: t("chat.message.selectText"),
                icon: TextSelect,
                run: () => {
                  // Out of the message field first: while it has the focus,
                  // the browser may not treat the selection as the page's.
                  held.focus({ preventScroll: true });
                  document.getSelection()?.selectAllChildren(held);
                },
              },
            ]),
        ...(url === null
          ? []
          : [
              {
                id: "link",
                label: t(
                  beside ? "menu.copyMessageLink" : "chat.message.copyLink",
                ),
                icon: Link2,
                run: () => {
                  copyLink(url);
                },
              },
            ]),
        ...(unsent === undefined ? (others?.(target) ?? []) : []).map(
          (action) => {
            const { blocked } = action;
            return blocked === undefined
              ? action
              : {
                  ...action,
                  run: () => {
                    tell(() => blocked);
                  },
                };
          },
        ),
        ...(branching === undefined ||
        key === undefined ||
        !branching.forks(key)
          ? []
          : [
              {
                id: "fork",
                label: t("chat.message.fork"),
                hint: t("chat.message.forkHint"),
                icon: GitFork,
                bar: true,
                run: () => {
                  branching.onFork(key).catch((error: unknown) => {
                    tell(() => forkProblem(error));
                  });
                },
              },
            ]),
        ...(branching === undefined ||
        key === undefined ||
        !branching.takes(key)
          ? []
          : [
              {
                id: "edit",
                label: t("chat.message.edit"),
                hint: t("chat.message.editHint"),
                icon: Pencil,
                bar: true,
                run: () => {
                  branching.onEdit(key);
                },
              },
              {
                id: "rewind",
                label: t("chat.message.rewind"),
                icon: Undo2,
                run: () => {
                  branching.onRewind(key);
                },
              },
            ]),
        ...(unsent === undefined
          ? []
          : [
              {
                id: "discard",
                label: t("chat.send.discard"),
                icon: Trash2,
                bar: true,
                final: true,
                run: unsent.discard,
              },
            ]),
      ];
    },
    [t, urlOf, answers, onReply, branching, others, copy, copyLink, tell],
  );
  const open = useCallback(
    (event: MessageMenuEvent, target: T) => {
      // A long press takes the place of the browser's own, which selects
      // text; a button, as an image or a file is, has none to select.
      const touch = "touches" in event;
      const held =
        touch && !(event.currentTarget instanceof HTMLButtonElement)
          ? event.currentTarget
          : null;
      const react = target.unsent === undefined ? offer(target.key) : null;
      openActions(
        event,
        (beside) =>
          entriesOf(
            [
              ...(react !== null && "action" in react ? [react.action] : []),
              ...actionsOf(target, { held, beside, clicked: !touch }),
            ],
            touch,
          ),
        {
          strip: react !== null && "strip" in react ? react.strip : undefined,
          // A mouse has it at the time below the message.
          heading:
            touch && target.at !== undefined ? exactTime(target.at) : undefined,
          lift:
            event.currentTarget.closest("li[data-mine]") === null
              ? "start"
              : "end",
        },
      );
    },
    [openActions, actionsOf, offer],
  );
  const barOf = useCallback(
    (target: T): MessageBar => {
      const all = actionsOf(target);
      const others = all.filter(({ bar }) => bar !== true);
      const react = target.unsent === undefined ? offer(target.key) : null;
      return {
        onReact:
          react === null
            ? undefined
            : (event, onClose) => {
                if ("action" in react) {
                  react.action.run();
                  onClose();
                  return;
                }
                openActions(event, () => [], {
                  strip: react.strip,
                  gap: STRIP_GAP,
                  onClose,
                });
              },
        actions: all.filter(({ bar }) => bar === true),
        onMore:
          others.length === 0
            ? undefined
            : (event, onClose) => {
                openActions(event, () => others.map(entryOf), { onClose });
              },
      };
    },
    [openActions, actionsOf, offer],
  );
  return {
    open,
    barOf,
    copy,
    reacting,
    overlays: (
      <>
        {menu}
        {overlay}
        {feedback}
      </>
    ),
  };
}

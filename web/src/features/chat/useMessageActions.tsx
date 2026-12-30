import { Copy, Link2, MessageSquareQuote, TextSelect } from "lucide-react";
import { useCallback, type ReactNode } from "react";

import { t } from "../../i18n";
import { useQuickActions } from "../../ui";
import type { MessageMenuEvent } from "./MessageText";
import { reveal } from "./text";
import { useMessageLink } from "./useMessageLink";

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

/**
 * The Quick actions of a chat's messages. Render `overlays` once, and call
 * `open`, which stays the same while the options do, with what a message's
 * bubble reports, its text, and its key where messages have links. `copy`
 * does what "Copy message" does with a text, and says so.
 */
export function useMessageActions({
  urlOf,
  onQuote,
}: {
  /** The link to the message with that key; null, or left out, for none. */
  readonly urlOf?: (key: string) => string | null;
  /** Puts a text in the message field as a quote; left out without one. */
  readonly onQuote?: ((text: string) => void) | undefined;
}): {
  readonly open: (event: MessageMenuEvent, shown: string, key?: string) => void;
  readonly copy: (shown: string) => void;
  readonly overlays: ReactNode;
} {
  const { open: openActions, menu } = useQuickActions();
  const { copyLink, copyMessage, feedback } = useMessageLink();
  const open = useCallback(
    (event: MessageMenuEvent, shown: string, key?: string) => {
      // A long press takes the place of the browser's own, which selects text.
      const held = "touches" in event ? event.currentTarget : null;
      openActions(event, () => {
        const text = copyOf(shown);
        const url = key === undefined ? null : (urlOf?.(key) ?? null);
        return [
          { label: t("menu.copyMessage"), icon: Copy, copy: text },
          ...(url === null
            ? []
            : [
                {
                  label: t("menu.copyMessageLink"),
                  icon: Link2,
                  onSelect: () => {
                    copyLink(url);
                  },
                },
              ]),
          ...(held === null
            ? []
            : [
                {
                  label: t("menu.selectText"),
                  icon: TextSelect,
                  onSelect: () => {
                    // Out of the message field first: while it has the focus,
                    // the browser may not treat the selection as the page's.
                    held.focus({ preventScroll: true });
                    document.getSelection()?.selectAllChildren(held);
                  },
                },
              ]),
          ...(onQuote === undefined
            ? []
            : [
                {
                  label: t("menu.quoteReply"),
                  icon: MessageSquareQuote,
                  onSelect: () => {
                    onQuote(text);
                  },
                },
              ]),
        ];
      });
    },
    [openActions, copyLink, urlOf, onQuote],
  );
  return {
    open,
    copy: (shown) => {
      copyMessage(copyOf(shown));
    },
    overlays: (
      <>
        {menu}
        {feedback}
      </>
    ),
  };
}

import {
  ChevronRight,
  MessageCircleQuestionMark,
  ShieldAlert,
} from "lucide-react";
import { useMemo } from "react";

import { t } from "../../i18n";
import { Button } from "../../ui";
import { PlainText } from "../chat/PlainText";
import type { Bot, ChatTree } from "../connection";
import { botLabels, labelText } from "../labels";
import type { Item } from "./api";
import { botChatLabel, senderName } from "./label";

const decisions = {
  approval: { Icon: ShieldAlert, label: "inbox.critical.approval" },
  question: {
    Icon: MessageCircleQuestionMark,
    label: "inbox.critical.question",
  },
} as const;

type Decision = Item & { readonly kind: keyof typeof decisions };

function needsDecision(item: Item): item is Decision {
  return item.pending && item.kind in decisions;
}

function nextDecision(items: readonly Item[]) {
  let best: Decision | null = null;
  for (const item of items) {
    if (!needsDecision(item)) continue;
    if (
      best === null ||
      (best.read && !item.read) ||
      (best.read === item.read && item.at > best.at)
    ) {
      best = item;
    }
  }
  return best;
}

/** A decision's chat as its Inbox row names it, else as the engine does. */
function whereOf(
  item: Item,
  bots: readonly Bot[],
  tree: ChatTree | undefined,
): string {
  const label = botChatLabel(
    item,
    senderName(item, botLabels(bots)),
    tree?.chats.find(({ id }) => String(id) === item.session),
  );
  return label === null ? item.title : labelText(label);
}

export function CriticalCard({
  items,
  bots,
  tree,
  onOpen,
}: {
  readonly items: readonly Item[];
  readonly bots: readonly Bot[];
  /** Undefined until loaded. */
  readonly tree: ChatTree | undefined;
  readonly onOpen: (item: Item) => void;
}) {
  const item = useMemo(() => nextDecision(items), [items]);
  const where = useMemo(
    () => (item === null ? null : whereOf(item, bots, tree)),
    [item, bots, tree],
  );
  if (item === null || where === null) return null;
  const { Icon, label } = decisions[item.kind];
  return (
    <div className="shrink-0 px-3 py-1">
      <Button
        variant="ghost"
        className="
          w-full justify-start rounded-xl bg-sidebar-raised px-3 py-2 text-left
          text-foreground
        "
        onClick={() => {
          onOpen(item);
        }}
      >
        <Icon aria-hidden="true" className="size-5 shrink-0" />
        <span className="min-w-0 flex-1 font-normal">
          <span className="block font-semibold">{t(label)}</span>{" "}
          <bdi className="block truncate text-xs text-muted-foreground">
            <PlainText text={where} strict />
          </bdi>
        </span>
        <ChevronRight
          aria-hidden="true"
          className="size-4 shrink-0 text-muted-foreground"
        />
      </Button>
    </div>
  );
}

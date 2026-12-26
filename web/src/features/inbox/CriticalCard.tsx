import {
  ChevronRight,
  MessageCircleQuestionMark,
  ShieldAlert,
  Users,
} from "lucide-react";
import { useMemo } from "react";

import { Button } from "../../ui";
import { PlainText } from "../chat/PlainText";
import type { Item } from "./api";

const decisions = {
  approval: { Icon: ShieldAlert, label: "Approval waiting" },
  question: { Icon: MessageCircleQuestionMark, label: "Question waiting" },
  choice: { Icon: Users, label: "Choose an account" },
};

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

export function CriticalCard({
  items,
  onOpen,
}: {
  readonly items: readonly Item[];
  readonly onOpen: (item: Item) => void;
}) {
  const item = useMemo(() => nextDecision(items), [items]);
  if (item === null) return null;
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
          <span className="block font-semibold">{label}</span>{" "}
          <bdi className="block truncate text-xs text-muted-foreground">
            <PlainText text={item.title} strict />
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

import { Eye, EyeOff } from "lucide-react";
import { useState } from "react";

import { t } from "../../i18n";
import { Button, type QuickAction } from "../../ui";
import type { ChatRoom, Engine } from "../connection";
import { changeProblem } from "../roster/TreeDialogModel";
import { DetailList } from "./ChatDetails";

/** Whether the open chat is in the chat list, and the way to change that. */
export interface ChatListing {
  readonly hidden: boolean;
  /** Null while it cannot be changed. */
  readonly change: (() => void) | null;
  readonly problem: string | null;
}

/** `onChanged` learns what became of the chat, also after it was left. */
export function useChatListing(
  { status, changeTree }: Pick<Engine, "status" | "changeTree">,
  room: ChatRoom | undefined,
  onChanged: ((hidden: boolean) => void) | undefined,
): ChatListing {
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);
  const hidden = room?.hidden === true;
  if (
    room === undefined ||
    changeTree === undefined ||
    status !== "online" ||
    busy
  ) {
    return { hidden, change: null, problem };
  }
  const change = () => {
    setBusy(true);
    setProblem(null);
    void changeTree({ op: "hide", id: room.id, hidden: !hidden })
      .then(
        () => onChanged?.(!hidden),
        (error: unknown) => {
          setProblem(changeProblem(error));
        },
      )
      .finally(() => {
        setBusy(false);
      });
  };
  return { hidden, change, problem };
}

/** The change as a quick action of the chat's heading; none while it cannot. */
export function listingActions({
  hidden,
  change,
}: ChatListing): readonly QuickAction[] {
  return change === null
    ? []
    : [
        {
          label: t(hidden ? "menu.showInList" : "menu.hide"),
          icon: hidden ? Eye : EyeOff,
          apart: true,
          onSelect: change,
        },
      ];
}

/** In Chat details: whether the chat is in the chat list. */
export function ListingDetails({ listing }: { readonly listing: ChatListing }) {
  const { hidden, change, problem } = listing;
  return (
    <DetailList
      title={t("chat.list")}
      label={t("chat.list")}
      footer={
        problem === null ? null : (
          <p role="alert" className="text-destructive">
            {problem}
          </p>
        )
      }
    >
      <li className="flex flex-wrap items-center gap-x-4 gap-y-2 py-3">
        <span className="min-w-0 flex-1 basis-1/2 text-base text-foreground">
          {t(hidden ? "chat.list.hidden" : "chat.list.shown")}
        </span>
        <Button
          variant="secondary"
          size="sm"
          disabled={change === null}
          onClick={change ?? undefined}
          className="ml-auto"
        >
          {t(hidden ? "menu.showInList" : "menu.hide")}
        </Button>
      </li>
    </DetailList>
  );
}

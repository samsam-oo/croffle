import {
  Ban,
  Check,
  MessageCircle,
  UserMinus,
  UserRound,
  X,
  type LucideIcon,
} from "lucide-react";
import { useRef, useState, type ReactNode } from "react";

import { t } from "../../i18n";
import {
  ConfirmDialog,
  useQuickActions,
  type MenuEvent,
  type QuickAction,
} from "../../ui";
import { handle } from "./address";
import type { Contact, PeopleApi, SocialAction } from "./types";

type Ending = "remove" | "block";

/** What ends a contact. `ask` shows `ConfirmEnding` first. */
export function endings(
  { relation }: Contact,
  ask: (op: Ending) => void,
): readonly QuickAction[] {
  const block: QuickAction = {
    label: t("people.block"),
    icon: Ban,
    onSelect: () => {
      ask("block");
    },
  };
  if (relation !== "friend") return [{ ...block, apart: true }];
  return [
    {
      label: t("people.removeFriend"),
      icon: UserMinus,
      apart: true,
      onSelect: () => {
        ask("remove");
      },
    },
    block,
  ];
}

export interface AskedEnding {
  readonly contact: Contact;
  readonly op: Ending;
}

/** Asks before a contact is removed or blocked; closed without `asked`. */
export function ConfirmEnding({
  asked,
  disabled,
  onConfirm,
  onClose,
  onReturnFocus,
}: {
  readonly asked: AskedEnding | null;
  readonly disabled: boolean;
  readonly onConfirm: (asked: AskedEnding) => void;
  readonly onClose: () => void;
  readonly onReturnFocus: () => void;
}) {
  const friend = asked?.contact.relation === "friend";
  return (
    <ConfirmDialog
      open={asked !== null}
      onOpenChange={(shown) => {
        if (!shown) onClose();
      }}
      onCloseAutoFocus={(event) => {
        event.preventDefault();
        onReturnFocus();
      }}
      title={
        asked === null
          ? null
          : t(
              asked.op === "block" ? "people.blockTitle" : "people.removeTitle",
              { name: handle(asked.contact.username) },
            )
      }
      description={friend ? t("people.endingNote") : undefined}
      confirm={t(
        asked?.op === "block" ? "people.block" : "people.removeFriend",
      )}
      destructive
      disabled={disabled}
      onConfirm={() => {
        if (asked === null) return;
        onConfirm(asked);
        onClose();
      }}
    />
  );
}

/**
 * The quick actions of a list of contacts, the same as on their own pages,
 * which `show` opens. Render `overlays` once.
 */
export function useContactMenu(
  api: PeopleApi,
  show: (id: string) => void,
): {
  readonly open: (event: MenuEvent, contact: Contact) => void;
  readonly overlays: ReactNode;
} {
  const { open: openActions, menu } = useQuickActions();
  const [asked, setAsked] = useState<AskedEnding | null>(null);
  const row = useRef<HTMLElement>(null);
  function act(action: SocialAction) {
    // The workspace announces refusals and keeps the contact as it was.
    api.social(action).catch(() => undefined);
  }
  function open(event: MenuEvent, contact: Contact) {
    const trigger = event.currentTarget;
    openActions(event, () => {
      const { id: user, relation } = contact;
      const page: QuickAction = {
        label: t("menu.open"),
        icon: UserRound,
        onSelect: () => {
          show(user);
        },
      };
      if (api.busy) return [page];
      const item = (
        label: string,
        icon: LucideIcon,
        action: SocialAction,
      ): QuickAction => ({
        label,
        icon,
        onSelect: () => {
          act(action);
        },
      });
      if (relation === "blocked") {
        return [
          page,
          item(t("people.unblock"), Check, { op: "unblock", user }),
        ];
      }
      const own =
        relation === "friend"
          ? [
              item(t("people.message"), MessageCircle, {
                op: "chat",
                title: "",
                members: [{ user, bot_id: null }],
                bot_id: null,
              }),
            ]
          : relation === "incoming"
            ? [
                item(t("people.accept"), Check, { op: "accept", user }),
                item(t("people.decline"), X, { op: "reject", user }),
              ]
            : [item(t("people.cancelRequest"), X, { op: "remove", user })];
      return [
        page,
        ...own,
        ...endings(contact, (op) => {
          row.current = trigger;
          setAsked({ contact, op });
        }),
      ];
    });
  }
  return {
    open,
    overlays: (
      <>
        {menu}
        <ConfirmEnding
          asked={asked}
          disabled={api.busy}
          onConfirm={({ contact, op }) => {
            act({ op, user: contact.id });
          }}
          onClose={() => {
            setAsked(null);
          }}
          onReturnFocus={() => {
            row.current?.focus({ preventScroll: true });
          }}
        />
      </>
    ),
  };
}

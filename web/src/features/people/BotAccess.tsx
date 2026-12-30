import { useState } from "react";

import {
  Button,
  Dialog,
  DialogClose,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
  DialogTrigger,
  SettingsGroup,
  SettingsSection,
  type MenuEvent,
} from "../../ui";
import { BotAvatar } from "../bots/BotAvatar";
import { useBotMenu } from "../bots/useBotMenu";
import { handle } from "./address";
import type { Contact, PeopleApi } from "./types";

export interface Choice {
  readonly id: number;
  readonly name: string;
  readonly label: string;
}

interface Props {
  readonly api: PeopleApi;
  readonly contact: Contact;
}

function StopSharing({ api, contact, bot }: Props & { readonly bot: Choice }) {
  const [open, setOpen] = useState(false);
  async function revoke() {
    try {
      await api.social({ op: "revoke", user: contact.id, bot_id: bot.id });
      setOpen(false);
    } catch {
      // The workspace reports the error. Keep the confirmation open for retry.
    }
  }
  return (
    <Dialog open={open} onOpenChange={setOpen}>
      <DialogTrigger asChild>
        <Button
          variant="outline"
          size="sm"
          aria-label={`Stop sharing ${bot.label}`}
          disabled={api.busy}
        >
          Stop sharing
        </Button>
      </DialogTrigger>
      <DialogContent className="wrap-anywhere">
        <DialogHeader>
          <DialogTitle>
            Stop sharing {bot.label} with {handle(contact.username)}?
          </DialogTitle>
          <DialogDescription>
            Chats that use this bot will close.
          </DialogDescription>
        </DialogHeader>
        <DialogFooter>
          <DialogClose asChild>
            <Button variant="secondary">Cancel</Button>
          </DialogClose>
          <Button
            variant="destructive"
            disabled={api.busy}
            onClick={() => {
              void revoke();
            }}
          >
            Stop sharing
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}

export function BotAccess({
  api,
  contact,
  available,
}: Props & { readonly available: readonly Choice[] }) {
  const { open, menu } = useBotMenu();
  if (available.length === 0) return null;
  return (
    <SettingsSection title={`Bots you share with ${handle(contact.username)}`}>
      <SettingsGroup layout="list">
        {available.map((bot) => {
          const onMenu = (event: MenuEvent) => {
            open(event, bot.id);
          };
          return (
            <div
              key={bot.id}
              className="
                flex items-center gap-3 px-1 py-2
                data-held:select-none
              "
              onContextMenu={onMenu}
              onKeyDown={onMenu}
              onTouchStart={onMenu}
            >
              <BotAvatar name={bot.name} botId={bot.id} />
              <bdi className="min-w-0 flex-1 font-medium wrap-anywhere">
                {bot.label}
              </bdi>
              <StopSharing api={api} contact={contact} bot={bot} />
            </div>
          );
        })}
      </SettingsGroup>
      {menu}
    </SettingsSection>
  );
}

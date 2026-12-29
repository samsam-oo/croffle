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
  SettingsRow,
  SettingsSection,
} from "../../ui";
import { deleteBot, RequestError } from "../connection/http";
import { botPanelHref, DELETE_BOT_ID } from "./botPanels";
import { Problem } from "./Problem";

function failureMessage(error: unknown): string {
  if (error instanceof RequestError) {
    switch (error.status) {
      case 409:
        return "This bot is busy, waiting for approval or used in Settings → Channels.";
      case 400:
        return "This bot is no longer available. Refresh the bot list.";
      case 401:
      case 403:
        return "This device can’t delete bots. Check your pairing.";
    }
  }
  return "Couldn’t confirm deletion. Refresh the bot list before trying again.";
}

/** A link or search only reveals the row. Each bot gets a fresh confirmation. */
export function DeleteBot({
  engineKey,
  botId,
  label,
  online,
  onDeleted,
}: {
  readonly engineKey: string;
  readonly botId: number;
  readonly label: string;
  readonly online: boolean;
  readonly onDeleted: () => void;
}) {
  const [open, setOpen] = useState(false);
  const [pending, setPending] = useState(false);
  const [failure, setFailure] = useState<string | null>(null);

  const remove = async () => {
    setPending(true);
    setFailure(null);
    try {
      await deleteBot(engineKey, botId);
    } catch (error) {
      setFailure(failureMessage(error));
      setPending(false);
      return;
    }
    onDeleted();
  };

  return (
    <SettingsSection
      title="Delete bot"
      id={DELETE_BOT_ID}
      href={botPanelHref(botId, DELETE_BOT_ID)}
    >
      <SettingsGroup>
        <SettingsRow
          label={label}
          description={online ? undefined : "Reconnect to delete this bot."}
          control={
            <Dialog
              open={open}
              onOpenChange={(next) => {
                if (!pending) {
                  setFailure(null);
                  setOpen(next);
                }
              }}
            >
              <DialogTrigger asChild>
                <Button variant="destructive" size="sm" disabled={!online}>
                  Delete bot
                </Button>
              </DialogTrigger>
              <DialogContent
                aria-busy={pending}
                closeDisabled={pending}
                onKeyDown={(event) => {
                  event.stopPropagation();
                }}
              >
                <DialogHeader>
                  <DialogTitle className="wrap-anywhere">
                    Delete {label}?
                  </DialogTitle>
                  <DialogDescription>
                    You’ll lose every private chat that includes this bot.
                  </DialogDescription>
                </DialogHeader>
                <Problem>
                  {failure ?? (online ? null : "Reconnect to delete this bot.")}
                </Problem>
                <DialogFooter>
                  <DialogClose asChild>
                    <Button variant="secondary" disabled={pending}>
                      Cancel
                    </Button>
                  </DialogClose>
                  <Button
                    variant="destructive"
                    disabled={pending || !online}
                    onClick={() => {
                      void remove();
                    }}
                  >
                    {pending ? "Deleting…" : "Delete bot"}
                  </Button>
                </DialogFooter>
              </DialogContent>
            </Dialog>
          }
        />
      </SettingsGroup>
    </SettingsSection>
  );
}

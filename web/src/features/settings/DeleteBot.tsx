import { useState } from "react";

import { useT, type PlainKey } from "../../i18n";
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

function failureText(error: unknown): PlainKey {
  if (error instanceof RequestError) {
    switch (error.status) {
      case 409:
        return "settings.deleteBot.busy";
      case 400:
        return "settings.deleteBot.gone";
      case 401:
      case 403:
        return "settings.deleteBot.refused";
    }
  }
  return "settings.deleteBot.unconfirmed";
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
  const t = useT();
  const [open, setOpen] = useState(false);
  const [pending, setPending] = useState(false);
  const [failure, setFailure] = useState<PlainKey | null>(null);

  const remove = async () => {
    setPending(true);
    setFailure(null);
    try {
      await deleteBot(engineKey, botId);
    } catch (error) {
      setFailure(failureText(error));
      setPending(false);
      return;
    }
    onDeleted();
  };
  const problem = failure ?? (online ? null : "settings.deleteBot.offline");

  return (
    <SettingsSection
      title={t("settings.item.deleteBot")}
      id={DELETE_BOT_ID}
      href={botPanelHref(botId, DELETE_BOT_ID)}
    >
      <SettingsGroup>
        <SettingsRow
          label={label}
          description={online ? undefined : t("settings.deleteBot.offline")}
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
                  {t("settings.deleteBot.confirm")}
                </Button>
              </DialogTrigger>
              <DialogContent
                aria-busy={pending}
                closeDisabled={pending}
                closeLabel={t("common.close")}
                onKeyDown={(event) => {
                  event.stopPropagation();
                }}
              >
                <DialogHeader>
                  <DialogTitle className="wrap-anywhere">
                    {t("settings.deleteBot.question", { name: label })}
                  </DialogTitle>
                  <DialogDescription>
                    {t("settings.deleteBot.detail")}
                  </DialogDescription>
                </DialogHeader>
                <Problem>{problem === null ? null : t(problem)}</Problem>
                <DialogFooter>
                  <DialogClose asChild>
                    <Button variant="secondary" disabled={pending}>
                      {t("settings.cancel")}
                    </Button>
                  </DialogClose>
                  <Button
                    variant="destructive"
                    disabled={pending || !online}
                    onClick={() => {
                      void remove();
                    }}
                  >
                    {t(
                      pending
                        ? "settings.deleteBot.deleting"
                        : "settings.deleteBot.confirm",
                    )}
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

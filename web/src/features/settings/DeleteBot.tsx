import { useState } from "react";

import { useT, type PlainKey } from "../../i18n";
import {
  Button,
  ConfirmDialog,
  SettingsGroup,
  SettingsRow,
  SettingsSection,
} from "../../ui";
import { deleteBot, RequestError } from "../connection/http";
import { botPanelHref, DELETE_BOT_ID } from "./botPanels";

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
            <ConfirmDialog
              open={open}
              onOpenChange={(next) => {
                if (!pending) {
                  setFailure(null);
                  setOpen(next);
                }
              }}
              trigger={
                <Button variant="destructive" size="sm" disabled={!online}>
                  {t("settings.deleteBot.confirm")}
                </Button>
              }
              title={t("settings.deleteBot.question", { name: label })}
              description={t("settings.deleteBot.detail")}
              problem={problem === null ? null : t(problem)}
              confirm={t(
                pending
                  ? "settings.deleteBot.deleting"
                  : "settings.deleteBot.confirm",
              )}
              destructive
              busy={pending}
              disabled={!online}
              onConfirm={() => {
                void remove();
              }}
              onKeyDown={(event) => {
                event.stopPropagation();
              }}
            />
          }
        />
      </SettingsGroup>
    </SettingsSection>
  );
}

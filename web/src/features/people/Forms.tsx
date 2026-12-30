import { useState } from "react";

import { t, tx } from "../../i18n";
import { Button, Checkbox, Input, SettingsSelect } from "../../ui";
import { PlainText } from "../chat/PlainText";
import type { Bot } from "../connection";
import { botLabels } from "../labels";
import { inviteOrigin } from "./api";
import type { Profile, Submit } from "./types";

interface FormProps {
  readonly busy: boolean;
  readonly submit: Submit;
}

export function RoomForm({
  bots,
  profile,
  busy,
  submit,
}: FormProps & {
  readonly bots: readonly Bot[];
  readonly profile: Profile;
}) {
  const [input, setInput] = useState("");
  const [bot, setBot] = useState<number | null>(null);
  const [trusted, setTrusted] = useState(false);
  const value = input.trim();
  const origin = inviteOrigin(value);
  const invalid = value !== "" && origin === null;
  const labels = botLabels(bots);
  const disabled =
    busy || origin === null || !trusted || (bot !== null && !labels.has(bot));
  return (
    <form
      className="flex flex-col items-start gap-4"
      onSubmit={(event) => {
        event.preventDefault();
        if (disabled) return;
        submit({
          op: "join",
          code: value,
          bot_id: bot,
          allow_bots: bot !== null,
        });
      }}
    >
      <label className="flex w-full flex-col gap-2 font-medium">
        {t("people.invite")}
        <Input
          value={input}
          autoComplete="off"
          autoCapitalize="off"
          spellCheck={false}
          maxLength={2049}
          required
          disabled={busy}
          aria-invalid={invalid}
          onChange={(event) => {
            setInput(event.target.value);
            setBot(null);
            setTrusted(false);
          }}
        />
      </label>
      {invalid ? (
        <p role="alert" className="text-sm text-destructive">
          {t("people.invite.invalid")}
        </p>
      ) : null}
      {origin !== null ? (
        <div
          className="
            flex w-full flex-col gap-2 rounded-xl bg-surface-raised p-3
          "
        >
          <p className="text-sm text-muted-foreground">
            {t("people.room.host")}
          </p>
          <bdi dir="ltr" className="font-mono wrap-anywhere">
            {origin}
          </bdi>
        </div>
      ) : null}
      <p className="wrap-anywhere">
        {tx(bot === null ? "people.room.visible" : "people.room.visibleBot", {
          name: (
            <bdi>
              <PlainText text={profile.name} strict />
            </bdi>
          ),
        })}
      </p>
      <div className="flex w-full flex-wrap items-center gap-2">
        <span className="font-medium">{t("people.room.bot")}</span>
        <SettingsSelect
          aria-label={t("people.room.bot")}
          value={bot ?? ""}
          options={[
            { value: "", label: t("people.room.bot.none") },
            ...bots.map(({ id, name }) => ({
              value: id,
              label: labels.get(id) ?? name,
            })),
          ]}
          disabled={busy}
          onValueChange={(value) => {
            setBot(value === "" ? null : Number(value));
            setTrusted(false);
          }}
        />
      </div>
      {origin !== null ? (
        <Checkbox
          checked={trusted}
          disabled={busy}
          onCheckedChange={setTrusted}
          label={t("people.room.agree")}
        />
      ) : null}
      <Button type="submit" disabled={disabled}>
        {t("people.room.join")}
      </Button>
    </form>
  );
}

import { useState } from "react";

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
  const [allowBots, setAllowBots] = useState(false);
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
        submit({ op: "join", code: value, bot_id: bot, allow_bots: allowBots });
      }}
    >
      <label className="flex w-full flex-col gap-2 font-medium">
        One-use invite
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
            setAllowBots(false);
            setTrusted(false);
          }}
        />
      </label>
      {invalid ? (
        <p role="alert" className="text-sm text-destructive">
          Paste a complete room invite, not a device pairing link.
        </p>
      ) : null}
      {origin !== null ? (
        <div
          className="
            flex w-full flex-col gap-2 rounded-xl bg-surface-raised p-3
          "
        >
          <p className="text-sm text-muted-foreground">Room host</p>
          <bdi dir="ltr" className="font-mono wrap-anywhere">
            {origin}
          </bdi>
          <p className="text-sm">
            Verify this address. The host controls history and member names.
          </p>
        </div>
      ) : null}
      <p className="wrap-anywhere">
        Everyone sees your name (
        <bdi>
          <PlainText text={profile.name} strict />
        </bdi>
        ), account ID, {bot !== null ? "bot and " : "and "}messages. Others can
        join until the room starts.
      </p>
      <div className="flex w-full flex-wrap items-center gap-2">
        <span className="font-medium">Bring a bot</span>
        <SettingsSelect
          aria-label="Bring a bot"
          value={bot ?? ""}
          options={[
            { value: "", label: "No bot" },
            ...bots.map(({ id, name }) => ({
              value: id,
              label: labels.get(id) ?? name,
            })),
          ]}
          disabled={busy}
          onValueChange={(value) => {
            setBot(value === "" ? null : Number(value));
            setAllowBots(false);
            setTrusted(false);
          }}
        />
      </div>
      {bot !== null ? (
        <div className="flex w-full flex-col gap-2 rounded-xl bg-warning/10 p-3">
          <p className="font-medium">Anyone in this room can ask your bot.</p>
          <p className="text-sm">
            Replies use your AI quota and may reveal private memory, even with
            instructions.
          </p>
          <Checkbox
            checked={allowBots}
            disabled={busy}
            onCheckedChange={(allowed) => {
              setAllowBots(allowed);
              setTrusted(false);
            }}
            label="Also let other bots ask my bot"
          />
        </div>
      ) : null}
      {origin !== null ? (
        <Checkbox
          checked={trusted}
          disabled={busy}
          onCheckedChange={setTrusted}
          label="I trust this host and agree to share with this room"
        />
      ) : null}
      <Button type="submit" disabled={disabled}>
        Join room
      </Button>
    </form>
  );
}

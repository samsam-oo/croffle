import { useState } from "react";

import { Button, Checkbox, Input, SettingsSelect } from "../../ui";
import { PlainText } from "../chat/PlainText";
import type { Bot } from "../connection";
import { botLabels } from "../labels";
import { inviteOrigin } from "./api";
import { bytes, type Profile, type Submit } from "./types";

interface FormProps {
  readonly busy: boolean;
  readonly submit: Submit;
}

export function RoomForm({
  mode,
  bots,
  profile,
  busy,
  submit,
}: FormProps & {
  readonly mode: "create" | "join";
  readonly bots: readonly Bot[];
  readonly profile: Profile;
}) {
  const joining = mode === "join";
  const [input, setInput] = useState("");
  const [bot, setBot] = useState<number | null>(null);
  const [allowBots, setAllowBots] = useState(false);
  const [trusted, setTrusted] = useState(false);
  const value = input.trim();
  const origin = joining ? inviteOrigin(value) : null;
  const invalid = joining ? origin === null : bytes(value) > 120;
  const labels = botLabels(bots);
  const disabled =
    busy ||
    !value ||
    invalid ||
    (joining && !trusted) ||
    (bot !== null && !labels.has(bot));
  return (
    <form
      className="flex flex-col items-start gap-4"
      onSubmit={(event) => {
        event.preventDefault();
        if (disabled) return;
        const selected = { bot_id: bot, allow_bots: allowBots };
        submit(
          joining
            ? { op: "join", code: value, ...selected }
            : { op: "create", title: value, ...selected },
        );
      }}
    >
      <label className="flex w-full flex-col gap-2 font-medium">
        {joining ? "One-use invite" : "Room name"}
        <Input
          value={input}
          autoComplete="off"
          autoCapitalize="off"
          spellCheck={false}
          maxLength={joining ? 2049 : 120}
          required
          disabled={busy}
          aria-invalid={value !== "" && invalid}
          onChange={(event) => {
            setInput(event.target.value);
            if (joining) {
              setBot(null);
              setAllowBots(false);
              setTrusted(false);
            }
          }}
        />
      </label>
      {value !== "" && invalid ? (
        <p role="alert" className="text-sm text-destructive">
          {joining
            ? "Paste a complete room invite, not a device pairing link."
            : "Use at most 120 bytes for the room name."}
        </p>
      ) : null}
      {joining && origin !== null ? (
        <div
          className="
            flex w-full flex-col gap-2 rounded-xl bg-surface-raised p-3
          "
        >
          <p className="text-sm text-muted-foreground">
            Your engine will connect to
          </p>
          <bdi dir="ltr" className="font-mono wrap-anywhere">
            {origin}
          </bdi>
          <p className="text-sm">
            The host controls room history and member names. Verify this address
            with the person who invited you.
          </p>
        </div>
      ) : null}
      <p className="wrap-anywhere">
        Everyone in the room sees your profile name (
        <bdi>
          <PlainText text={profile.name} strict />
        </bdi>
        ), account identity, any bot you bring and every message. The host can
        invite more people until the room starts.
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
            It uses your AI account and can reason with private memory. It may
            reveal private information, even with sharing instructions. Choose
            No bot to keep it out of this room.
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
        {joining ? "Join room" : "Create room"}
      </Button>
    </form>
  );
}

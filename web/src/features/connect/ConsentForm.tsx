import { useId, useMemo, useRef, useState, type SubmitEvent } from "react";

import { t } from "../../i18n";
import { Badge, Button, SettingsSelect } from "../../ui";
import { botLabels } from "../labels";
import { CHAT } from "../settings/connect";
import { ScopeChecks } from "../settings/ScopeChecks";
import type { ConnectingApp, Decision } from "./consent";

/**
 * Who asks, where the answer goes, and the owner's choice: one bot, never
 * preselected, and any part of the permissions the app asked for. All start
 * checked but the full chat with the bot, which only the owner turns on.
 */
export function ConsentForm({
  app,
  sending,
  problem,
  onDecide,
}: {
  readonly app: ConnectingApp;
  /** An answer is on its way; nothing may change or be sent again. */
  readonly sending: boolean;
  readonly problem: string | null;
  readonly onDecide: (decision: Decision) => void;
}) {
  const [botId, setBotId] = useState<number | null>(null);
  const [allowed, setAllowed] = useState<readonly string[]>(() =>
    app.scopes.filter((scope) => scope !== CHAT),
  );
  const [missing, setMissing] = useState(false);
  const select = useRef<HTMLButtonElement>(null);
  const botField = useId();
  const botHint = useId();
  const scopesLabel = useId();
  const labels = useMemo(() => botLabels(app.bots), [app.bots]);
  const noBots = app.bots.length === 0;

  const submit = (event: SubmitEvent<HTMLFormElement>) => {
    event.preventDefault();
    if (botId === null) {
      setMissing(true);
      select.current?.focus();
      return;
    }
    onDecide({
      op: "allow",
      bot_id: botId,
      scopes: allowed,
      ...(allowed.includes(CHAT) ? { enable_chat: true } : {}),
    });
  };

  return (
    <form
      noValidate
      onSubmit={submit}
      className="
        flex flex-col gap-6
        motion-safe:animate-fade-in
      "
    >
      <div className="flex flex-col gap-3 rounded-xl bg-surface-sunken p-4">
        <Badge variant="warning" className="self-start">
          {t("connect.consent.unverified")}
        </Badge>
        <div className="flex min-w-0 flex-col gap-1">
          <p className="text-sm font-medium wrap-anywhere text-foreground">
            {app.local
              ? t("connect.consent.returns.local")
              : t("connect.consent.returns", { host: app.callback.host })}
          </p>
          <code className="font-mono text-xs break-all text-muted-foreground">
            {app.callback.href}
          </code>
        </div>
      </div>

      <div className="flex flex-col items-start gap-2">
        <label
          htmlFor={botField}
          className="text-sm font-medium text-foreground"
        >
          {t("connect.consent.bot")}
        </label>
        <SettingsSelect
          ref={select}
          id={botField}
          value={botId ?? ""}
          options={[
            {
              value: "",
              label: t("connect.consent.bot.choose"),
              disabled: true,
            },
            ...app.bots.map((bot) => ({
              value: bot.id,
              label: labels.get(bot.id) ?? bot.name,
            })),
          ]}
          disabled={sending || noBots}
          aria-invalid={missing ? true : undefined}
          aria-describedby={missing || noBots ? botHint : undefined}
          onValueChange={(next) => {
            setBotId(Number(next));
            setMissing(false);
          }}
        />
        {missing ? (
          <p id={botHint} role="alert" className="text-sm text-destructive">
            {t("connect.consent.bot.missing")}
          </p>
        ) : noBots ? (
          <p id={botHint} className="text-xs text-muted-foreground">
            {t("connect.consent.bot.none")}
          </p>
        ) : null}
      </div>

      <div className="flex flex-col gap-2">
        {app.scopes.length === 0 ? null : (
          <div
            role="group"
            aria-labelledby={scopesLabel}
            className="flex flex-col gap-1"
          >
            <p id={scopesLabel} className="text-sm font-medium text-foreground">
              {t("connect.consent.scopes")}
            </p>
            <ScopeChecks
              scopes={app.scopes}
              allowed={allowed}
              disabled={sending}
              onChange={setAllowed}
            />
          </div>
        )}
        <p className="text-xs text-muted-foreground">
          {t("connect.consent.always")}
        </p>
      </div>

      <div className="flex flex-col gap-3">
        {problem === null ? null : (
          <p role="alert" className="text-sm text-destructive">
            {problem}
          </p>
        )}
        <p role="status" className="sr-only">
          {sending ? t("connect.consent.sending") : ""}
        </p>
        <div className="flex flex-wrap justify-end gap-2">
          <Button
            variant="secondary"
            disabled={sending}
            onClick={() => {
              onDecide({ op: "deny" });
            }}
          >
            {t("connect.consent.deny")}
          </Button>
          <Button type="submit" disabled={sending || noBots}>
            {t("connect.consent.allow")}
          </Button>
        </div>
      </div>
    </form>
  );
}

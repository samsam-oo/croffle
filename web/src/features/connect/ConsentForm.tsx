import { useId, useMemo, useRef, useState, type SubmitEvent } from "react";

import { Badge, Button, Checkbox, SettingsSelect } from "../../ui";
import { botLabels } from "../labels";
import { scopeLabels } from "../settings/connect";
import type { ConnectingApp, Decision } from "./consent";

/**
 * Who asks, where the answer goes, and the owner's choice: one bot, never
 * preselected, and any part of the permissions the app asked for.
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
  const [allowed, setAllowed] = useState(app.scopes);
  const [missing, setMissing] = useState(false);
  const select = useRef<HTMLSelectElement>(null);
  const botField = useId();
  const botHint = useId();
  const scopesLabel = useId();
  const labels = useMemo(() => botLabels(app.bots), [app.bots]);

  const submit = (event: SubmitEvent<HTMLFormElement>) => {
    event.preventDefault();
    if (botId === null) {
      setMissing(true);
      select.current?.focus();
      return;
    }
    onDecide({ op: "allow", bot_id: botId, scopes: allowed });
  };

  return (
    <form noValidate onSubmit={submit} className="flex flex-col gap-6">
      <div className="flex flex-col gap-3 rounded-xl bg-surface-sunken p-4">
        <Badge variant="warning" className="self-start">
          Not verified
        </Badge>
        <p className="text-sm text-foreground">
          The app chose its own name, and croffle cannot check it. Continue only
          if you just started this from an app you trust.
        </p>
        <div className="flex min-w-0 flex-col gap-1">
          <p className="text-sm font-medium wrap-anywhere text-foreground">
            {app.local
              ? "Returns to an app on this device"
              : `Returns to ${app.callback.host}`}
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
          Bot it may reach
        </label>
        <SettingsSelect
          ref={select}
          id={botField}
          value={botId ?? ""}
          disabled={sending || app.bots.length === 0}
          aria-invalid={missing ? true : undefined}
          aria-describedby={botHint}
          onChange={(event) => {
            setBotId(Number(event.target.value));
            setMissing(false);
          }}
        >
          <option value="" disabled>
            Choose a bot
          </option>
          {app.bots.map((bot) => (
            <option key={bot.id} value={bot.id}>
              {labels.get(bot.id)}
            </option>
          ))}
        </SettingsSelect>
        {missing ? (
          <p id={botHint} role="alert" className="text-sm text-destructive">
            Choose a bot first.
          </p>
        ) : (
          <p id={botHint} className="text-xs text-muted-foreground">
            {app.bots.length === 0
              ? "There is no bot yet. Deny this, create a bot, then start again from the app."
              : "Only this bot. To switch later, connect the app again."}
          </p>
        )}
      </div>

      <div className="flex flex-col gap-2">
        {app.scopes.length === 0 ? null : (
          <div
            role="group"
            aria-labelledby={scopesLabel}
            className="flex flex-col gap-1"
          >
            <p id={scopesLabel} className="text-sm font-medium text-foreground">
              Let the app
            </p>
            {app.scopes.map((scope) => (
              <Checkbox
                key={scope}
                label={scopeLabels[scope] ?? scope}
                checked={allowed.includes(scope)}
                disabled={sending}
                onCheckedChange={(checked) => {
                  // Filtered from the request, so the order never changes.
                  setAllowed(
                    app.scopes.filter((other) =>
                      other === scope ? checked : allowed.includes(other),
                    ),
                  );
                }}
              />
            ))}
          </div>
        )}
        <p className="text-xs text-muted-foreground">
          The app can always read the profile you share with apps, never your
          chats, files, or settings. You can take permissions away later; giving
          more needs a new connection.
        </p>
      </div>

      <div className="flex flex-col gap-3">
        {problem === null ? null : (
          <p role="alert" className="text-sm text-destructive">
            {problem}
          </p>
        )}
        <p role="status" className="sr-only">
          {sending ? "Sending your answer…" : ""}
        </p>
        <div className="flex flex-wrap justify-end gap-2">
          <Button
            variant="secondary"
            disabled={sending}
            onClick={() => {
              onDecide({ op: "deny" });
            }}
          >
            Deny
          </Button>
          <Button type="submit" disabled={sending || app.bots.length === 0}>
            Allow access
          </Button>
        </div>
      </div>
    </form>
  );
}

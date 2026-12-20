import { ArrowDown, ArrowUp } from "lucide-react";
import { useId, useState, type SubmitEvent } from "react";

import type { Bot } from "../connection";
import { Button, Checkbox, Input } from "../../ui";
import { Problem, ProviderPicker } from "./Accounts";
import * as api from "./api";
import { PROVIDER_NAMES, errorCode } from "./names";

/** Unsaved changes to one bot's choice, with what was stored when they began. */
interface Draft extends api.BotAi {
  base: api.BotAi;
}

function same(a: api.BotAi, b: api.BotAi): boolean {
  return (
    a.provider === b.provider &&
    a.model === b.model &&
    a.accounts.length === b.accounts.length &&
    a.accounts.every((id, index) => id === b.accounts[index])
  );
}

function message(error: unknown): string {
  switch (errorCode(error)) {
    case "invalid":
      return "The engine refused this choice. Check the model name and the account order.";
    case "limited":
      return "Too many changes. Wait a moment and try again.";
    default:
      return "Could not save the choice. Try again.";
  }
}

/**
 * Which AI answers one bot: the provider, an optional model, and the
 * accounts to try in order. Unsaved changes stay while other devices change
 * the stored choice; saving replaces it.
 */
export function BotChoice({
  engineKey,
  bots,
  state,
  reload,
  initialBotId,
}: {
  readonly engineKey: string;
  readonly bots: readonly Bot[];
  readonly state: api.AiState;
  readonly reload: () => Promise<void>;
  /** The bot shown first, such as the one the chat shows. */
  readonly initialBotId?: number | undefined;
}) {
  const modelId = useId();
  const orderId = useId();
  const [chosen, setChosen] = useState<number | null>(initialBotId ?? null);
  const [draft, setDraft] = useState<Draft | null>(null);
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);
  const [note, setNote] = useState<string | null>(null);

  if (bots.length === 0) {
    return <p className="text-sm text-foreground">No bots yet.</p>;
  }
  const bot = bots.find((entry) => entry.id === chosen) ?? bots[0];
  const stored = state.bots.find((entry) => entry.botId === bot?.id);
  if (bot === undefined || stored === undefined) {
    return (
      <p className="text-sm text-foreground">
        This bot&apos;s choice is not available yet. Reopen Settings.
      </p>
    );
  }
  const editing = draft?.botId === bot.id ? draft : null;
  const value: api.BotAi = editing ?? stored;
  const known = new Map(state.accounts.map((account) => [account.id, account]));
  const order = value.accounts.filter((id) => known.has(id));
  const unchecked = state.accounts.filter(
    (account) => !order.includes(account.id),
  );

  const edit = (patch: Partial<api.BotAi>) => {
    setNote(null);
    setProblem(null);
    setDraft({ ...value, base: editing?.base ?? stored, ...patch });
  };
  const move = (index: number, step: -1 | 1) => {
    const next = [...order];
    const other = next[index + step];
    const current = next[index];
    if (other === undefined || current === undefined) {
      return;
    }
    next[index] = other;
    next[index + step] = current;
    edit({ accounts: next });
  };
  const save = (event: SubmitEvent<HTMLFormElement>) => {
    event.preventDefault();
    const model = value.model.trim();
    const first = known.get(order[0] ?? 0);
    if (!api.MODEL.test(model)) {
      setProblem(
        "Use up to 96 letters, digits, dots, colons, - and _, starting with a letter or digit.",
      );
      return;
    }
    if (first !== undefined && first.provider !== value.provider) {
      setProblem(
        `Put a ${PROVIDER_NAMES[value.provider]} account first, or choose another provider.`,
      );
      return;
    }
    setBusy(true);
    setProblem(null);
    setNote(null);
    api
      .saveBotAi(engineKey, { ...value, model, accounts: order })
      .then(async () => {
        await reload();
        setDraft(null);
        setNote("Saved.");
      })
      .catch((error: unknown) => {
        setProblem(message(error));
      })
      .finally(() => {
        setBusy(false);
      });
  };

  return (
    <form noValidate onSubmit={save} className="flex flex-col gap-3">
      <div role="group" aria-label="Bot" className="flex flex-wrap gap-2">
        {bots.map((entry) => (
          <Button
            key={entry.id}
            variant={entry.id === bot.id ? "secondary" : "outline"}
            size="sm"
            aria-pressed={entry.id === bot.id}
            className="max-w-full"
            onClick={() => {
              setChosen(entry.id);
              setNote(null);
              setProblem(null);
            }}
          >
            <span className="truncate">{entry.name}</span>
          </Button>
        ))}
      </div>
      <ProviderPicker
        label="Provider"
        value={value.provider}
        options={["echo", "codex", "claude"]}
        disabled={busy}
        onChange={(provider) => {
          // A model or a first account of another provider makes no sense.
          edit({ provider, model: "", accounts: [] });
        }}
      />
      {value.provider === "echo" ? (
        <p className="text-sm text-foreground">
          Echo repeats each message. It is for testing and uses no account.
        </p>
      ) : (
        <>
          <div className="flex flex-col gap-2">
            <label htmlFor={modelId} className="text-sm text-foreground">
              Model (optional)
            </label>
            <Input
              id={modelId}
              value={value.model}
              maxLength={96}
              placeholder={`${PROVIDER_NAMES[value.provider]} default`}
              autoComplete="off"
              autoCapitalize="none"
              autoCorrect="off"
              spellCheck={false}
              disabled={busy}
              onChange={(event) => {
                edit({ model: event.target.value });
              }}
            />
          </div>
          <div
            role="group"
            aria-labelledby={orderId}
            className="flex flex-col gap-2"
          >
            <p id={orderId} className="text-sm text-foreground">
              Accounts in order
            </p>
            {state.accounts.length === 0 ? (
              <p className="text-sm text-foreground">
                Add an account below first.
              </p>
            ) : (
              <ol className="flex flex-col gap-1">
                {order.map((id, index) => {
                  const account = known.get(id);
                  if (account === undefined) {
                    return null;
                  }
                  return (
                    <li key={id} className="flex items-center gap-1">
                      <Checkbox
                        className="mr-auto min-w-0 wrap-anywhere"
                        label={`${String(index + 1)}. ${account.label} (${PROVIDER_NAMES[account.provider]})`}
                        checked
                        disabled={busy}
                        onCheckedChange={() => {
                          edit({
                            accounts: order.filter((other) => other !== id),
                          });
                        }}
                      />
                      <Button
                        variant="ghost"
                        size="icon"
                        aria-label={`Move ${account.label} up`}
                        disabled={busy || index === 0}
                        onClick={() => {
                          move(index, -1);
                        }}
                      >
                        <ArrowUp aria-hidden="true" className="size-4" />
                      </Button>
                      <Button
                        variant="ghost"
                        size="icon"
                        aria-label={`Move ${account.label} down`}
                        disabled={busy || index === order.length - 1}
                        onClick={() => {
                          move(index, 1);
                        }}
                      >
                        <ArrowDown aria-hidden="true" className="size-4" />
                      </Button>
                    </li>
                  );
                })}
                {unchecked.map((account) => (
                  <li key={account.id} className="flex">
                    <Checkbox
                      className="min-w-0 wrap-anywhere"
                      label={`${account.label} (${PROVIDER_NAMES[account.provider]})`}
                      checked={false}
                      disabled={busy}
                      onCheckedChange={() => {
                        edit({ accounts: [...order, account.id] });
                      }}
                    />
                  </li>
                ))}
              </ol>
            )}
            <p className="text-xs text-foreground">
              {order.length === 0
                ? `None checked: every ${PROVIDER_NAMES[value.provider]} account is tried, oldest first.`
                : "Tried top to bottom. After a sign-in, usage, or rate limit problem the next account is used; a reply that already started is not retried."}
            </p>
          </div>
        </>
      )}
      {editing !== null && !same(editing.base, stored) ? (
        <p className="text-sm text-foreground">
          Another device changed this bot&apos;s choice. Saving replaces it.
        </p>
      ) : null}
      <div className="flex flex-wrap items-center gap-2">
        <Button type="submit" disabled={busy}>
          Save AI choice
        </Button>
        {editing === null ? null : (
          <Button
            variant="outline"
            disabled={busy}
            onClick={() => {
              setDraft(null);
              setProblem(null);
            }}
          >
            Discard changes
          </Button>
        )}
      </div>
      <p role="status" className="text-sm text-foreground">
        {note}
      </p>
      <Problem>{problem}</Problem>
    </form>
  );
}

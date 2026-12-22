import { Check, LogIn, Minus, Plus } from "lucide-react";
import { useId, useState } from "react";

import {
  Button,
  cn,
  DialogContent,
  DialogDescription,
  DialogHeader,
  DialogTitle,
} from "../../ui";
import type * as api from "./api";
import { PROVIDER_NAMES } from "./names";

/** What the list gets from the chat; it changes nothing on its own. */
export interface ChatAiPickerProps {
  readonly botName: string;
  /** Signed-in accounts: the choices. */
  readonly signedIn: readonly api.Account[];
  /** Accounts of the bot's order that only need to sign in again. */
  readonly again: readonly api.Account[];
  /** The account that answers now, if any. */
  readonly currentId: number | undefined;
  /** Providers in the order their add buttons show. */
  readonly providers: readonly api.AccountProvider[];
  /** Offline, a save runs, or a sign-in is open. */
  readonly disabled: boolean;
  readonly problem: string | null;
  readonly onChoose: (account: api.Account) => void;
  readonly onStart: (provider: api.AccountProvider, accountId?: number) => void;
}

const ADD_NAMES: Readonly<Record<api.AccountProvider, string>> = {
  claude: "Add Claude account",
  codex: "Add ChatGPT (Codex) account",
};

/**
 * Account name on top, a quieter line under it. Both wrap instead of
 * truncating, so names that differ only at the end stay apart.
 */
function RowText({
  label,
  detail,
}: {
  readonly label: string;
  readonly detail: string;
}) {
  return (
    <span className="flex min-w-0 flex-1 flex-col whitespace-normal">
      <span className="text-sm font-medium wrap-break-word">{label}</span>{" "}
      <span className="text-xs font-normal text-muted-foreground">
        {detail}
      </span>
    </span>
  );
}

/**
 * The full account list behind the Connect AI card's "More accounts", the
 * content of the chat's controlled dialog: the signed-in accounts to answer
 * with (choosing one saves it as the bot's), the bot's accounts that need
 * to sign in again, and adding a new account. Its own state lives inside
 * the content, so each opening starts collapsed.
 */
export function ChatAiPicker(props: ChatAiPickerProps) {
  return (
    <DialogContent>
      <PickerBody {...props} />
    </DialogContent>
  );
}

function PickerBody({
  botName,
  signedIn,
  again,
  currentId,
  providers,
  disabled,
  problem,
  onChoose,
  onStart,
}: ChatAiPickerProps) {
  const answerId = useId();
  const againId = useId();
  const addId = useId();
  const [adding, setAdding] = useState(false);
  // With no account at all, adding one is the only step: no disclosure.
  const direct = signedIn.length === 0 && again.length === 0;

  const addButtons = providers.map((provider) => (
    <Button
      key={provider}
      variant={direct ? "default" : "secondary"}
      disabled={disabled}
      className="max-sm:w-full"
      onClick={() => {
        onStart(provider);
      }}
    >
      {ADD_NAMES[provider]}
    </Button>
  ));

  return (
    <>
      <DialogHeader>
        <DialogTitle>AI for {botName}</DialogTitle>
        <DialogDescription>
          Pick who answers {botName}. Your choice saves right away.
        </DialogDescription>
      </DialogHeader>
      <section className="flex flex-col gap-2">
        <h3
          id={answerId}
          className="px-4 text-xs font-medium text-muted-foreground"
        >
          Answer with
        </h3>
        <div
          role="group"
          aria-labelledby={answerId}
          className="flex flex-col gap-1 rounded-xl bg-background p-1"
        >
          {signedIn.map((account) => {
            const current = account.id === currentId;
            return (
              <Button
                key={account.id}
                variant="ghost"
                aria-current={current ? "true" : undefined}
                disabled={disabled}
                className={cn(
                  `
                    w-full justify-between gap-3 px-3 py-2 text-left
                    text-foreground
                  `,
                  current && "bg-surface-raised shadow-sm",
                )}
                onClick={() => {
                  onChoose(account);
                }}
              >
                <RowText
                  label={account.label}
                  detail={PROVIDER_NAMES[account.provider]}
                />{" "}
                {current ? (
                  <span className="flex shrink-0 items-center gap-1 text-xs">
                    <Check aria-hidden="true" className="size-4 text-success" />
                    Current
                  </span>
                ) : (
                  <span className="shrink-0 text-xs text-muted-foreground">
                    Use
                  </span>
                )}
              </Button>
            );
          })}
          {signedIn.length === 0 ? (
            <p className="px-3 py-2 text-sm text-muted-foreground">
              No signed-in accounts yet.
            </p>
          ) : null}
        </div>
      </section>
      {again.length === 0 ? null : (
        <section aria-labelledby={againId} className="flex flex-col gap-2">
          <h3
            id={againId}
            className="px-4 text-xs font-medium text-muted-foreground"
          >
            Needs sign-in
          </h3>
          <div className="flex flex-col gap-1 rounded-xl bg-background p-1">
            {again.map((account) => (
              <Button
                key={account.id}
                variant="ghost"
                disabled={disabled}
                className="
                  w-full justify-between gap-3 px-3 py-2 text-left
                  text-foreground
                "
                onClick={() => {
                  onStart(account.provider, account.id);
                }}
              >
                <RowText
                  label={account.label}
                  detail={PROVIDER_NAMES[account.provider]}
                />{" "}
                <span className="flex shrink-0 items-center gap-1 text-xs">
                  <LogIn aria-hidden="true" className="size-4" />
                  Sign in
                </span>
              </Button>
            ))}
          </div>
        </section>
      )}
      {direct ? (
        <div className="flex flex-wrap gap-2">{addButtons}</div>
      ) : (
        <div className="flex flex-col items-start gap-2">
          <Button
            variant="ghost"
            aria-expanded={adding}
            aria-controls={adding ? addId : undefined}
            onClick={() => {
              setAdding((shown) => !shown);
            }}
          >
            {adding ? (
              <Minus aria-hidden="true" className="size-4" />
            ) : (
              <Plus aria-hidden="true" className="size-4" />
            )}
            Add account
          </Button>
          {adding ? (
            <div id={addId} className="flex w-full flex-wrap gap-2">
              {addButtons}
            </div>
          ) : null}
        </div>
      )}
      {problem === null ? null : (
        <p role="alert" className="text-sm text-destructive">
          {problem}
        </p>
      )}
    </>
  );
}

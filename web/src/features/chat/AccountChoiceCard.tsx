import { CircleUserRound } from "lucide-react";
import {
  useId,
  useLayoutEffect,
  useRef,
  useState,
  type ReactNode,
} from "react";

import type { Engine } from "../connection";
import { appName, providerName } from "../settings/integrations";
import { Button, CheckboxRow, cn } from "../../ui";
import {
  answerChoice,
  answerProblem,
  unanswered,
  type AccountChoice,
  type ChoiceAccount,
} from "./choices";
import { reveal } from "./text";

/** Text from outside with hidden characters spelled out as code points. */
function shown(text: string): string {
  return reveal(text, true)
    .map((segment) => (segment.hidden ? segment.code : segment.text))
    .join("");
}

/** Whose account it is and through what, below its label. */
function details(account: ChoiceAccount): string {
  const through = `${providerName(account.provider)} “${shown(account.profile)}”`;
  return account.identity === null
    ? through
    : `${shown(account.identity)} · ${through}`;
}

/** Quiet text beside an account's label, on its button. */
function Quiet({ children }: { readonly children: ReactNode }) {
  return (
    <span className="text-xs font-normal text-muted-foreground">
      {children}
    </span>
  );
}

/**
 * Asks which account of an app the bot uses for this request, while its call
 * is held: one tap answers with one account or, for a call that only reads,
 * all of them; "Choose several" picks some of three or more. Once answered
 * it folds to one line, where the answer can change for later calls until
 * the turn ends. Choosing an account does not approve what the bot does with
 * it.
 */
export function AccountChoiceCard({
  choice,
  bot,
  engine,
  reload,
  selected: opened = false,
}: {
  readonly choice: AccountChoice;
  readonly selected?: boolean;
  /** Name of the bot that asked. */
  readonly bot: string;
  readonly engine: Pick<Engine, "key" | "status">;
  /** Loads the choices again; resolves once they show. */
  readonly reload: () => Promise<void>;
}) {
  const titleId = useId();
  const card = useRef<HTMLElement>(null);
  useLayoutEffect(() => {
    if (opened) {
      card.current?.focus({ preventScroll: true });
      if (typeof card.current?.scrollIntoView === "function")
        card.current.scrollIntoView({ block: "start" });
    }
  }, [opened]);
  const [sending, setSending] = useState(false);
  const [changing, setChanging] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);
  /** The accounts ticked under "Choose several", or null outside it. */
  const [ticks, setTicks] = useState<readonly string[] | null>(null);

  const app = appName(choice.app);
  const asking = unanswered(choice);
  const { accounts, selected } = choice;
  const chosen = accounts.filter((account) => selected.includes(account.id));
  const disabled = sending || engine.status !== "online";
  const several = choice.multiple && accounts.length > 2;
  // Only accounts still offered count.
  const ticked =
    several && ticks !== null
      ? accounts.map(({ id }) => id).filter((id) => ticks.includes(id))
      : null;

  // The buttons change with it, so the card keeps the keyboard's place.
  const pick = (ids: readonly string[] | null) => {
    setTicks(ids);
    card.current?.focus();
  };

  const answer = async (ids: readonly string[]) => {
    setSending(true);
    setProblem(null);
    card.current?.focus();
    const refused = await answerChoice(engine.key, choice.id, ids).then(
      () => null,
      answerProblem,
    );
    // Also after a refusal: the choice may have ended or been replaced.
    await reload();
    setSending(false);
    setProblem(refused);
    if (refused === null) {
      setChanging(false);
      setTicks(null);
    }
  };

  return (
    <article
      ref={card}
      tabIndex={-1}
      aria-labelledby={titleId}
      aria-busy={sending}
      className={cn(
        `
          flex min-w-0 flex-col gap-3 rounded-xl px-4 py-3
          focus-visible:outline-2 focus-visible:outline-offset-2
          focus-visible:outline-ring
        `,
        asking ? "bg-surface-raised" : "bg-surface",
      )}
    >
      <header className="flex items-center gap-3">
        <CircleUserRound
          aria-hidden="true"
          className={cn(
            "size-5 shrink-0",
            asking ? "text-warning" : "text-muted-foreground",
          )}
        />
        <h3
          id={titleId}
          className={cn(
            "min-w-0 flex-1 wrap-break-word text-foreground",
            asking ? "text-base font-semibold" : "text-sm font-medium",
          )}
        >
          {asking
            ? accounts.length === 1
              ? `Should ${bot} use this ${app} account for this request?`
              : `Which ${app} account should ${bot} use for this request?`
            : choice.denied
              ? `${bot} may not use ${app} for this request`
              : `${bot} uses ${app} · ${chosen
                  .map((account) => shown(account.label))
                  .join(", ")} for this request`}
        </h3>
        {asking ? null : (
          <Button
            variant="ghost"
            size="sm"
            disabled={disabled}
            aria-expanded={changing}
            aria-label={
              changing ? `Keep ${app} choice` : `Change ${app} choice`
            }
            onClick={() => {
              setChanging(!changing);
              setTicks(null);
              setProblem(null);
            }}
          >
            {changing ? "Keep" : "Change"}
          </Button>
        )}
      </header>

      {asking || changing ? (
        <>
          <ul className="flex flex-col gap-2">
            {accounts.map((account) => (
              <li key={account.id}>
                {ticked === null ? (
                  <Button
                    variant="outline"
                    disabled={disabled}
                    className="
                      w-full flex-wrap justify-between gap-x-3 py-2 text-left
                      whitespace-normal
                    "
                    onClick={() => {
                      void answer([account.id]);
                    }}
                  >
                    <span className="flex min-w-0 flex-col wrap-anywhere">
                      <span>{shown(account.label)}</span>
                      <Quiet>{details(account)}</Quiet>
                    </span>
                    {selected.includes(account.id) ? (
                      <Quiet>Current</Quiet>
                    ) : asking && account.id === choice.suggested ? (
                      <Quiet>Suggested by {bot}</Quiet>
                    ) : null}
                  </Button>
                ) : (
                  <CheckboxRow
                    checked={ticked.includes(account.id)}
                    label={shown(account.label)}
                    detail={details(account)}
                    disabled={disabled}
                    onCheckedChange={(checked) => {
                      setTicks(
                        checked
                          ? [...ticked, account.id]
                          : ticked.filter((id) => id !== account.id),
                      );
                    }}
                  />
                )}
              </li>
            ))}
          </ul>
          <div className="flex flex-wrap items-center gap-2">
            <p className="mr-auto min-w-0 text-xs text-muted-foreground">
              {sending
                ? "Sending your choice."
                : asking
                  ? "Nothing is sent to an account until you choose."
                  : "A change applies to later calls only."}
            </p>
            {ticked === null ? (
              <div className="ml-auto flex flex-wrap justify-end gap-2">
                {choice.denied ? null : (
                  <Button
                    variant="ghost"
                    disabled={disabled}
                    onClick={() => {
                      void answer([]);
                    }}
                  >
                    Don&apos;t use {app}
                  </Button>
                )}
                {several ? (
                  <Button
                    variant="ghost"
                    disabled={disabled}
                    onClick={() => {
                      pick(selected);
                    }}
                  >
                    Choose several
                  </Button>
                ) : null}
                {choice.multiple && accounts.length > 1 ? (
                  <Button
                    variant="secondary"
                    disabled={disabled}
                    onClick={() => {
                      void answer(accounts.map((account) => account.id));
                    }}
                  >
                    Use all {accounts.length} accounts
                  </Button>
                ) : null}
              </div>
            ) : (
              <div className="ml-auto flex flex-wrap justify-end gap-2">
                <Button
                  variant="ghost"
                  disabled={disabled}
                  onClick={() => {
                    pick(null);
                  }}
                >
                  Back
                </Button>
                {/* An empty answer would deny the app instead. */}
                <Button
                  disabled={disabled || ticked.length === 0}
                  onClick={() => {
                    void answer(ticked);
                  }}
                >
                  Use selected ({ticked.length})
                </Button>
              </div>
            )}
          </div>
        </>
      ) : null}

      {problem === null ? null : (
        <p role="alert" className="text-sm text-destructive">
          {problem}
        </p>
      )}
    </article>
  );
}

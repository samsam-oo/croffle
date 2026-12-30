import {
  ChevronDown,
  CircleAlert,
  CircleCheck,
  LogIn,
  Pencil,
  RefreshCw,
  Trash2,
} from "lucide-react";
import {
  useEffect,
  useId,
  useLayoutEffect,
  useRef,
  useState,
  type KeyboardEvent,
} from "react";

import { t, type PlainKey } from "../../i18n";
import { haptic } from "../../ios";
import { Button, Input, cn } from "../../ui";
import type * as api from "./api";
import type { Step } from "./login";
import { PROVIDER_NAMES, statusName } from "./names";

/** What a row shows besides itself: its actions, the rename, the removal. */
export type RowView = "actions" | "rename" | "confirm" | null;

/** A failed action of the account, and how to run it again. */
interface Failure {
  text: string;
  /** Repeats the failed request; null when only new input can help. */
  retry: (() => void) | null;
}

const PENDING: Partial<Readonly<Record<Step, PlainKey>>> = {
  check: "accounts.checking",
  rename: "accounts.renaming",
  remove: "accounts.removing",
};

function statusLine(account: api.Account): string {
  const status = statusName(account.status);
  return [PROVIDER_NAMES[account.provider], status, account.accountLabel]
    .filter((part) => part !== null)
    .join(" · ");
}

/**
 * The account's name as a field. Enter or leaving the field saves it,
 * Escape keeps the old name; nothing is saved after an Escape. Leaving the
 * window with an unchanged name, such as to copy the address, keeps it open.
 */
function RenameField({
  account,
  busy,
  problemId,
  onCommit,
  onCancel,
}: {
  readonly account: api.Account;
  readonly busy: boolean;
  /** The shown problem of the name, if any. */
  readonly problemId: string | undefined;
  readonly onCommit: (name: string, viaKeyboard: boolean) => void;
  readonly onCancel: () => void;
}) {
  const field = useRef<HTMLInputElement>(null);
  const cancelled = useRef(false);
  const [name, setName] = useState(account.label);

  // Not `autoFocus`: Settings focuses the title of a page opened by Back
  // first, and losing the focus to it would close the field.
  useEffect(() => {
    field.current?.focus();
    field.current?.select();
  }, []);

  return (
    <Input
      ref={field}
      aria-label={t("accounts.rename.field")}
      className="max-lg:text-lg"
      aria-invalid={problemId !== undefined}
      aria-describedby={problemId}
      aria-busy={busy}
      value={name}
      maxLength={48}
      autoComplete="off"
      enterKeyHint="done"
      readOnly={busy}
      onChange={(event) => {
        setName(event.target.value);
      }}
      onKeyDown={(event) => {
        if (event.key === "Enter") {
          event.preventDefault();
          onCommit(name.trim(), true);
        } else if (event.key === "Escape") {
          event.preventDefault();
          event.stopPropagation();
          cancelled.current = true;
          onCancel();
        }
      }}
      onBlur={(event) => {
        // A window that loses the focus keeps its active element.
        const windowLeft = document.activeElement === event.currentTarget;
        if (
          !cancelled.current &&
          !(windowLeft && name.trim() === account.label)
        ) {
          onCommit(name.trim(), false);
        }
      }}
    />
  );
}

/** Asks before removing; Keep has the focus, so Enter keeps the account. */
function Confirm({
  account,
  busy,
  onRemove,
  onKeep,
}: {
  readonly account: api.Account;
  readonly busy: boolean;
  readonly onRemove: () => void;
  readonly onKeep: () => void;
}) {
  const questionId = useId();
  const keep = useRef<HTMLButtonElement>(null);
  useEffect(() => {
    keep.current?.focus();
  }, []);
  return (
    <div
      role="group"
      aria-labelledby={questionId}
      className="mx-3 mb-2 flex flex-col gap-2 rounded-lg bg-surface-sunken p-3"
    >
      <p
        id={questionId}
        className="
          text-sm wrap-break-word text-foreground
          max-lg:text-base
        "
      >
        {t("accounts.remove.question", { name: account.label })}
      </p>
      <div className="flex flex-wrap gap-2">
        <Button
          variant="destructive"
          size="sm"
          className="
            max-lg:max-w-full max-lg:text-base max-lg:whitespace-normal
          "
          disabled={busy}
          onClick={onRemove}
        >
          {t("accounts.remove.confirm")}
        </Button>
        <Button
          ref={keep}
          variant="outline"
          size="sm"
          className="max-lg:text-base"
          onClick={onKeep}
        >
          {t("accounts.remove.keep")}
        </Button>
      </div>
    </div>
  );
}

/**
 * One account: its name and status, a sign-in button while it is signed
 * out, and the rest of its actions behind "Actions for <label>". Escape
 * closes whatever the row opened and returns to that button.
 */
export function AccountRow({
  account,
  view,
  locked,
  pending,
  failure,
  onView,
  onSignIn,
  onCheck,
  onRename,
  onRemove,
}: {
  readonly account: api.Account;
  readonly view: RowView;
  /** Another request or a sign-in runs: no new actions. */
  readonly locked: boolean;
  /** The request of this account that runs, if any. */
  readonly pending: Step | null;
  readonly failure: Failure | null;
  readonly onView: (view: RowView) => void;
  readonly onSignIn: () => void;
  readonly onCheck: () => void;
  readonly onRename: (name: string) => void;
  readonly onRemove: () => void;
}) {
  const panelId = useId();
  const problemId = useId();
  const row = useRef<HTMLDivElement>(null);
  const trigger = useRef<HTMLButtonElement>(null);
  /** The row closed on the user's request: the focus returns to the trigger. */
  const refocus = useRef(false);
  const { label } = account;
  const signedOut = account.status === "signed_out";
  const StatusIcon = account.status === "signed_in" ? CircleCheck : CircleAlert;

  useLayoutEffect(() => {
    if (view === null && refocus.current) {
      refocus.current = false;
      trigger.current?.focus();
    }
  }, [view]);

  // A link, Back, or Forward may open a row that is out of sight.
  useEffect(() => {
    const element = row.current;
    if (
      view !== null &&
      element !== null &&
      typeof element.scrollIntoView === "function"
    ) {
      element.scrollIntoView({ block: "nearest" });
    }
  }, [view]);

  const close = () => {
    refocus.current = true;
    onView(null);
  };

  const escape = (event: KeyboardEvent<HTMLDivElement>) => {
    if (event.key === "Escape" && view !== null) {
      event.preventDefault();
      close();
    }
  };

  const pendingKey = pending === null ? undefined : PENDING[pending];
  let dot = "bg-muted-foreground";
  if (account.status === "signed_in") dot = "bg-success";
  else if (signedOut) dot = "bg-warning";

  return (
    <div
      ref={row}
      role="group"
      aria-label={t("accounts.named", { name: label })}
      aria-busy={pending !== null}
      data-settings-escape={view === null ? undefined : ""}
      onKeyDown={escape}
      className="flex flex-col"
    >
      <div className="flex settings-row flex-wrap items-center gap-3 px-5 py-4">
        <span
          aria-hidden="true"
          className="
            flex h-8 w-8 shrink-0 items-center justify-center rounded-full
            text-muted-foreground
          "
        >
          <StatusIcon className="size-4" />
        </span>
        <div
          className="
            flex min-w-0 flex-1 flex-col gap-0.5
            max-lg:basis-1/2
          "
        >
          {view === "rename" ? (
            <RenameField
              account={account}
              busy={pending === "rename"}
              problemId={failure === null ? undefined : problemId}
              onCommit={(name, viaKeyboard) => {
                refocus.current = viaKeyboard;
                onRename(name);
              }}
              onCancel={close}
            />
          ) : (
            <span
              className="
                text-sm font-medium wrap-anywhere text-foreground
                lg:truncate
              "
            >
              {label}
            </span>
          )}
          <span
            className="
              flex min-w-0 items-center gap-2 text-sm text-muted-foreground
              max-lg:items-start
            "
          >
            <span
              aria-hidden="true"
              className={cn(
                `
                  h-2 w-2 shrink-0 rounded-full
                  max-lg:mt-1
                `,
                dot,
              )}
            />
            <span
              className="
                min-w-0 wrap-anywhere
                lg:truncate
              "
            >
              {pendingKey === undefined ? statusLine(account) : t(pendingKey)}
            </span>
          </span>
        </div>
        <div className="ml-auto flex items-center gap-2">
          {signedOut ? (
            <Button
              variant="secondary"
              size="sm"
              className="max-lg:text-base"
              aria-label={t("accounts.signIn.label", { name: label })}
              disabled={locked}
              onClick={onSignIn}
            >
              <LogIn
                aria-hidden="true"
                className="
                  size-4
                  max-sm:hidden
                "
              />
              {t("accounts.signIn")}
            </Button>
          ) : null}
          <Button
            ref={trigger}
            variant="ghost"
            size="icon"
            aria-label={t("accounts.actions", { name: label })}
            aria-expanded={view === "actions"}
            aria-controls={view === "actions" ? panelId : undefined}
            onClick={() => {
              if (view === "actions") {
                onView(null);
              } else {
                haptic("selection");
                onView("actions");
              }
            }}
          >
            <ChevronDown
              aria-hidden="true"
              className={cn(
                "size-4 transition-transform duration-150 ease-standard",
                view !== null && "rotate-180",
              )}
            />
          </Button>
        </div>
      </div>
      {view === "actions" ? (
        <div id={panelId} className="flex flex-wrap gap-2 px-3 pb-2">
          <Button
            variant="outline"
            size="sm"
            className="max-lg:text-base"
            aria-label={t("accounts.check.label", { name: label })}
            disabled={locked}
            onClick={() => {
              close();
              onCheck();
            }}
          >
            <RefreshCw aria-hidden="true" className="size-4" />
            {t("accounts.check")}
          </Button>
          {signedOut ? null : (
            <Button
              variant="outline"
              size="sm"
              className="max-lg:text-base"
              aria-label={t("accounts.signIn.label", { name: label })}
              disabled={locked}
              onClick={() => {
                close();
                onSignIn();
              }}
            >
              <LogIn aria-hidden="true" className="size-4" />
              {t("accounts.signIn.again")}
            </Button>
          )}
          <Button
            variant="outline"
            size="sm"
            className="max-lg:text-base"
            aria-label={t("accounts.rename.label", { name: label })}
            disabled={locked}
            onClick={() => {
              onView("rename");
            }}
          >
            <Pencil aria-hidden="true" className="size-4" />
            {t("accounts.rename")}
          </Button>
          <Button
            variant="outline"
            size="sm"
            className="max-lg:text-base"
            aria-label={t("accounts.remove.label", { name: label })}
            disabled={locked}
            onClick={() => {
              onView("confirm");
            }}
          >
            <Trash2 aria-hidden="true" className="size-4" />
            {t("accounts.remove")}
          </Button>
        </div>
      ) : null}
      {view === "confirm" ? (
        <Confirm
          account={account}
          busy={locked}
          onKeep={close}
          onRemove={onRemove}
        />
      ) : null}
      {failure === null ? null : (
        <div className="flex flex-wrap items-center gap-2 px-3 pb-2">
          <p
            id={problemId}
            role="alert"
            className="
              min-w-0 flex-1 text-sm wrap-break-word text-destructive
              max-lg:text-base
            "
          >
            {failure.text}
          </p>
          {failure.retry === null ? null : (
            <Button
              variant="outline"
              size="sm"
              disabled={locked}
              className="max-lg:text-base"
              onClick={failure.retry}
            >
              {t("common.tryAgain")}
            </Button>
          )}
        </div>
      )}
    </div>
  );
}

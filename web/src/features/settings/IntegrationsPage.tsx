import { Plus, Trash2 } from "lucide-react";
import {
  useEffect,
  useId,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type ReactNode,
  type Ref,
  type RefObject,
  type SubmitEvent,
} from "react";

import {
  Button,
  cn,
  DetailSheet,
  Dialog,
  DialogContent,
  DialogDescription,
  DialogHeader,
  DialogTitle,
  SettingsGroup,
  SettingsPage,
  SettingsSection,
  usePhoneLayout,
} from "../../ui";
import type { Bot } from "../connection";
import { botLabels } from "../labels";
import {
  ConnectionActions,
  ConnectionRow,
  ConnectionSections,
} from "./ConnectionRow";
import { useSettingsSheet } from "./detailRoute";
import {
  commonFailure,
  ConnectApp,
  DATA_NOTICE,
  ProfileForm,
  ReplaceKey,
} from "./IntegrationForms";
import * as api from "./integrations";
import {
  AccessButton,
  Announcer,
  botCount,
  Confirm,
  useReveal,
} from "./McpPage";
import { AccessFields, Field } from "./McpServerForm";
import { Problem } from "./Problem";
import { useIntegrations } from "./useIntegrations";

/** The search target of the page (the settings item `integrations`). */
export const INTEGRATIONS_TARGET = "integrations";

/** What the address opens of an account. */
type Detail = "access" | "edit";

/**
 * What an account shows below its row, or on a phone in its sheet. The
 * question how to disconnect takes the place of what is open and is never in
 * the address.
 */
type View = Detail | "disconnect";

/** The dialog on top of the page; all of them share one window. */
type Open =
  | { readonly kind: "profile" }
  | { readonly kind: "key"; readonly profile: api.Profile }
  | {
      readonly kind: "connect";
      readonly profileId: string;
      readonly reconnect: api.Account | null;
    };

function accountFailure(error: unknown): string {
  switch (error instanceof api.RequestError ? error.code : "") {
    case "conflict":
      return "Something changed first. Try again.";
    case "invalid":
      return "The engine refused this change. The account or a bot may have changed on another device.";
    case "forbidden":
      return "Composio no longer accepts this provider's key. Replace the key, then try again.";
    default:
      return commonFailure(error);
  }
}

/** The panel under a row that something in it opened. */
function Panel({
  id,
  children,
}: {
  readonly id?: string;
  readonly children: ReactNode;
}) {
  return (
    <div
      id={id}
      className="mx-3 mb-2 flex flex-col gap-2 rounded-lg bg-surface-sunken p-3"
    >
      {children}
    </div>
  );
}

/** A new label for an account; its ID and bots stay. */
function LabelForm({
  account,
  accounts,
  busy,
  phone,
  onSave,
}: {
  readonly account: api.Account;
  readonly accounts: readonly api.Account[];
  readonly busy: boolean;
  readonly phone: boolean;
  readonly onSave: (label: string) => void;
}) {
  const [label, setLabel] = useState(account.label);
  const [problem, setProblem] = useState<string | null>(null);
  const submit = (event: SubmitEvent<HTMLFormElement>) => {
    event.preventDefault();
    if (busy) return;
    const trimmed = label.trim();
    const text =
      api.nameProblem(trimmed) ??
      (api.labelTaken(accounts, account.app, trimmed, account.id)
        ? `Another ${api.appName(account.app)} account already has this label.`
        : null);
    setProblem(text);
    if (text === null) onSave(trimmed);
  };
  return (
    <form noValidate onSubmit={submit} className="flex flex-col gap-2">
      <Field
        label="Label"
        problem={problem}
        value={label}
        autoComplete="off"
        enterKeyHint="done"
        readOnly={busy}
        // On a phone it would open the keyboard over the sheet.
        autoFocus={!phone}
        onChange={(event) => {
          setLabel(event.target.value);
          setProblem(null);
        }}
      />
      <Button
        type="submit"
        variant="secondary"
        size="sm"
        disabled={busy}
        className={cn(phone ? "w-full" : "self-start")}
      >
        Save label
      </Button>
    </form>
  );
}

/**
 * Asks how to disconnect; the safe choice has the focus. A connection that
 * was only taken over from Composio is not croffle's to revoke.
 */
function Disconnect({
  account,
  busy,
  onDisconnect,
  onKeep,
}: {
  readonly account: api.Account;
  readonly busy: boolean;
  readonly onDisconnect: (revoke: boolean) => void;
  readonly onKeep: () => void;
}) {
  const questionId = useId();
  const keep = useRef<HTMLButtonElement>(null);
  useEffect(() => {
    keep.current?.focus();
  }, []);
  const app = api.appName(account.app);
  const held = account.status === "revocation_failed";
  const imported = account.imported === true;
  let question = `Disconnect ${api.accountName(account)}? Bots stop using it at once.`;
  let effect = `Revoking also asks Composio to give up and delete the sign-in. If you only remove it from croffle, Composio keeps the sign-in, and ${app} still trusts Composio.`;
  if (held) {
    question = `Forget ${api.accountName(account)}?`;
    effect = `Composio still holds its sign-in, and ${app} still trusts Composio. Delete it in Composio yourself.`;
  } else if (imported) {
    question = `Remove ${api.accountName(account)} from croffle? Bots stop using it at once.`;
    effect =
      "The connection stays in Composio for its other uses. To end it, delete it there.";
  }
  return (
    <div
      role="group"
      aria-labelledby={questionId}
      className="flex flex-col gap-2"
    >
      <p id={questionId} className="text-sm wrap-break-word text-foreground">
        {question}
      </p>
      <p className="text-xs text-muted-foreground">{effect}</p>
      <div className="flex flex-wrap gap-2">
        {held || imported ? null : (
          <Button
            variant="destructive"
            size="sm"
            disabled={busy}
            onClick={() => {
              onDisconnect(true);
            }}
          >
            Remove and revoke access
          </Button>
        )}
        <Button
          variant={held || imported ? "destructive" : "secondary"}
          size="sm"
          disabled={busy}
          onClick={() => {
            onDisconnect(false);
          }}
        >
          Remove from croffle
        </Button>
        <Button ref={keep} variant="outline" size="sm" onClick={onKeep}>
          Keep
        </Button>
      </div>
    </div>
  );
}

/**
 * One connected account: app, label, identity, profile, and what it needs.
 * "Access" opens its bots, where every change saves at once; "Edit" its
 * label and a new sign-in; the bin asks how to disconnect it. An account the
 * provider would not give up only offers to try again or forget it. One taken
 * over from Composio is signed in there, never here. Escape closes whatever
 * the row opened. On a phone the row is one button, and all of this is in the
 * sheet it opens.
 */
function AccountRow({
  account,
  accounts,
  profile,
  access,
  saving,
  saved,
  bots,
  labels,
  view,
  busy,
  connectable,
  failure,
  phone,
  sheet,
  note,
  rowRef,
  returnFocus,
  onView,
  onClose,
  onAssign,
  onRename,
  onConfirm,
  onReconnect,
  onDisconnect,
}: {
  readonly account: api.Account;
  readonly accounts: readonly api.Account[];
  readonly profile: string;
  /** Who may use it as shown: the saved access or the one being saved. */
  readonly access: api.Access;
  readonly saving: boolean;
  readonly saved: boolean;
  readonly bots: readonly Bot[];
  readonly labels: ReadonlyMap<number, string>;
  readonly view: View | null;
  /** Another change runs. */
  readonly busy: boolean;
  /** The engine can store credentials, so signing in is possible. */
  readonly connectable: boolean;
  readonly failure: string | null;
  readonly phone: boolean;
  /** On a phone, whether its sheet shows `view`. */
  readonly sheet: boolean;
  /** What an action did, announced in the sheet, which hides the page. */
  readonly note: string | null;
  /** The button that is the row on a phone. */
  readonly rowRef: Ref<HTMLButtonElement>;
  /** What gets the focus once the sheet closes. */
  readonly returnFocus: RefObject<HTMLElement | null>;
  readonly onView: (view: View | null) => void;
  /** Closes the sheet, with any question in it. */
  readonly onClose: () => void;
  readonly onAssign: (access: api.Access) => void;
  readonly onRename: (label: string) => void;
  readonly onConfirm: (botId: number) => void;
  readonly onReconnect: (opener: HTMLElement) => void;
  readonly onDisconnect: (revoke: boolean) => void;
}) {
  const panelId = useId();
  const row = useReveal(view !== null && !phone);
  const accessButton = useRef<HTMLButtonElement>(null);
  const editButton = useRef<HTMLButtonElement>(null);
  /** The bin, or on a phone the menu that has its action. */
  const removeButton = useRef<HTMLButtonElement>(null);
  /**
   * The button that gets the focus if the next view removes its holder; it
   * may itself only show with that view.
   */
  const refocus = useRef<RefObject<HTMLButtonElement | null> | null>(null);
  const name = api.accountName(account);
  const held = account.status === "revocation_failed";
  const imported = account.imported === true;
  const assigning = view === "access";
  const asking = bots.filter((bot) => account.confirmBotIds.includes(bot.id));

  useLayoutEffect(() => {
    const button = refocus.current?.current ?? null;
    refocus.current = null;
    if (button !== null && document.activeElement === document.body) {
      button.focus();
    }
  }, [view]);

  const show = (
    next: View | null,
    focus: RefObject<HTMLButtonElement | null> | null = null,
  ) => {
    refocus.current = focus;
    onView(next);
  };

  const close = () => {
    let opener = accessButton;
    if (view === "edit") opener = editButton;
    else if (view === "disconnect") opener = removeButton;
    show(null, opener);
  };

  let status = "";
  if (saving) status = "Saving…";
  else if (saved) status = "Saved.";

  const identity =
    account.identity === null
      ? `via ${profile}`
      : `${account.identity} · via ${profile}`;
  let trouble: string | null = null;
  if (held) {
    trouble = "Still connected at Composio. No bot can use it.";
  } else if (account.status === "reconnect") {
    trouble = imported
      ? "This connection stopped working. Repair it in Composio, then remove it here and add it again."
      : "Sign-in expired. Reconnect needed.";
  }
  let removeWord = "Disconnect";
  if (held) removeWord = "Forget";
  else if (imported) removeWord = "Remove";

  const retryButton = (
    <Button
      variant="outline"
      size="sm"
      aria-label={`Try again to revoke ${name}`}
      disabled={busy}
      onClick={() => {
        onDisconnect(true);
      }}
    >
      Try again
    </Button>
  );
  const reconnectButton =
    account.status === "reconnect" && !imported ? (
      <Button
        size="sm"
        aria-label={`Reconnect ${name}`}
        disabled={!connectable}
        onClick={(event) => {
          onReconnect(event.currentTarget);
        }}
      >
        Reconnect
      </Button>
    ) : null;
  const confirmations = asking.map((bot) => {
    const botName = labels.get(bot.id) ?? bot.name;
    return (
      <div
        key={bot.id}
        role="group"
        aria-label={`${botName} asks before using ${name}`}
        className={cn(
          "flex flex-wrap items-center gap-2",
          !phone && "px-3 pb-2",
        )}
      >
        <p
          className="
            min-w-0 flex-1 basis-1/2 text-sm wrap-break-word
            text-muted-foreground
          "
        >
          {`${botName} lost another ${api.appName(account.app)} account, so it asks before using this one.`}
        </p>
        <Button
          variant="secondary"
          size="sm"
          disabled={busy}
          onClick={() => {
            onConfirm(bot.id);
          }}
        >
          {`Use ${account.label} without asking`}
        </Button>
      </div>
    );
  });
  const accessFields = (
    <>
      <AccessFields
        selectLabel={`Access for ${name}`}
        listLabel={`Bots for ${name}`}
        access={access}
        bots={bots}
        labels={labels}
        disabled={false}
        onChange={onAssign}
      />
      <p
        role="status"
        className="
          text-xs text-muted-foreground
          empty:-mt-2
        "
      >
        {status}
      </p>
    </>
  );
  const editFields = (
    <>
      <LabelForm
        account={account}
        accounts={accounts}
        busy={busy}
        phone={phone}
        onSave={(label) => {
          refocus.current = editButton;
          onRename(label);
        }}
      />
      {imported ? (
        <p className="text-xs text-muted-foreground">
          Its sign-in is managed in Composio.
        </p>
      ) : account.status === "connected" ? (
        <div
          className={cn(
            "flex",
            phone
              ? "flex-row-reverse items-center justify-between gap-3"
              : "flex-col items-start gap-1",
          )}
        >
          <Button
            variant={phone ? "outline" : "ghost"}
            size="sm"
            disabled={!connectable}
            onClick={(event) => {
              onReconnect(event.currentTarget);
            }}
          >
            Sign in again
          </Button>
          <p className="min-w-0 text-xs text-muted-foreground">
            {phone
              ? "The same account keeps its label and bots."
              : "Label and bots stay when it is the same account."}
          </p>
        </div>
      ) : null}
    </>
  );
  const disconnectQuestion = (
    <Disconnect
      account={account}
      busy={busy}
      onDisconnect={onDisconnect}
      onKeep={close}
    />
  );

  if (phone) {
    const users =
      access === null
        ? "All bots"
        : botCount(bots.filter((bot) => access.includes(bot.id)).length);
    let asks: string | null = null;
    if (!held && asking.length > 0) {
      asks =
        asking.length === 1
          ? "1 bot asks first"
          : `${String(asking.length)} bots ask first`;
    }
    return (
      <div
        role="group"
        aria-label={`Account ${name}`}
        aria-busy={saving}
        className="flex flex-col"
      >
        <ConnectionRow
          ref={rowRef}
          kind="app"
          name={name}
          detail={identity}
          access={users}
          status={asks}
          warning={
            imported && trouble !== null
              ? "Stopped working. Repair it in Composio."
              : trouble
          }
          onOpen={() => {
            show(account.status === "reconnect" ? "edit" : "access");
          }}
        />
        {failure === null || sheet ? null : (
          <p
            role="alert"
            className="px-3 pb-2 text-sm wrap-break-word text-destructive"
          >
            {failure}
          </p>
        )}
        {sheet ? (
          <DetailSheet
            title={name}
            description="Which bots can use this app account, its label, and its sign-in."
            onClose={onClose}
            returnFocus={returnFocus}
            action={
              view === "disconnect" ? null : (
                <ConnectionActions
                  ref={removeButton}
                  actions={[
                    {
                      label: removeWord,
                      name: `${removeWord} ${name}`,
                      icon: Trash2,
                      disabled: busy,
                      onSelect: () => {
                        show("disconnect");
                      },
                    },
                  ]}
                />
              )
            }
          >
            <Announcer note={note} />
            <p className="text-sm wrap-break-word text-muted-foreground">
              {identity}
            </p>
            {trouble === null ? null : (
              <div className="flex flex-col items-start gap-2">
                <p className="text-sm wrap-break-word text-warning">
                  {trouble}
                </p>
                {view === "disconnect"
                  ? null
                  : held
                    ? retryButton
                    : reconnectButton}
              </div>
            )}
            {failure === null ? null : (
              <p
                role="alert"
                className="text-sm wrap-break-word text-destructive"
              >
                {failure}
              </p>
            )}
            {view === "disconnect" ? (
              disconnectQuestion
            ) : held ? null : (
              <>
                <ConnectionSections
                  active={view === "edit" ? "edit" : "access"}
                  second="edit"
                  onChange={(next) => {
                    show(next);
                  }}
                />
                <div className="flex flex-col gap-2">
                  {view === "edit" ? (
                    editFields
                  ) : (
                    <>
                      {confirmations}
                      {accessFields}
                    </>
                  )}
                </div>
              </>
            )}
          </DetailSheet>
        ) : null}
      </div>
    );
  }

  return (
    <div
      ref={row}
      role="group"
      aria-label={`Account ${name}`}
      aria-busy={saving}
      data-settings-escape={view === null ? undefined : ""}
      onKeyDown={(event) => {
        if (event.key === "Escape" && view !== null) {
          event.preventDefault();
          close();
        }
      }}
      className="flex flex-col"
    >
      <div
        className="
          flex settings-row flex-wrap items-center gap-x-2 gap-y-1 px-3 py-2
          lg:flex-nowrap
          pointer-coarse:gap-y-0 pointer-coarse:py-1
        "
      >
        <div className="flex min-w-0 flex-1 basis-1/2 flex-col">
          <span className="text-base font-medium wrap-break-word">{name}</span>
          <span className="text-xs wrap-break-word text-muted-foreground">
            {identity}
          </span>
          {trouble === null ? null : (
            <span className="text-xs text-warning">{trouble}</span>
          )}
        </div>
        {held ? (
          retryButton
        ) : (
          <>
            {reconnectButton}
            <AccessButton
              ref={accessButton}
              name={name}
              access={access}
              bots={bots}
              open={assigning}
              panelId={panelId}
              onClick={() => {
                show(assigning ? null : "access");
              }}
            />
            <Button
              ref={editButton}
              variant={view === "edit" ? "secondary" : "ghost"}
              size="sm"
              aria-label={`Edit ${name}`}
              aria-expanded={view === "edit"}
              aria-controls={view === "edit" ? panelId : undefined}
              onClick={() => {
                show(view === "edit" ? null : "edit");
              }}
            >
              Edit
            </Button>
          </>
        )}
        <Button
          ref={removeButton}
          variant="ghost"
          size="icon"
          aria-label={`${removeWord} ${name}`}
          disabled={busy}
          onClick={() => {
            show("disconnect");
          }}
        >
          <Trash2 aria-hidden="true" className="size-4" />
        </Button>
      </div>
      {held ? null : confirmations}
      {assigning && !held ? <Panel id={panelId}>{accessFields}</Panel> : null}
      {view === "edit" && !held ? (
        <Panel id={panelId}>{editFields}</Panel>
      ) : null}
      {view === "disconnect" ? <Panel>{disconnectQuestion}</Panel> : null}
      {failure === null ? null : (
        <p
          role="alert"
          className="px-3 pb-2 text-sm wrap-break-word text-destructive"
        >
          {failure}
        </p>
      )}
    </div>
  );
}

/**
 * One provider profile: its name, what kind it is, how many accounts, the
 * connections it has, its key, removal.
 */
function ProfileRow({
  profile,
  accounts,
  confirming,
  busy,
  connectable,
  failure,
  onConfirming,
  onView,
  onReplace,
  onRemove,
}: {
  readonly profile: api.Profile;
  /** The accounts connected through this profile. */
  readonly accounts: readonly api.Account[];
  readonly confirming: boolean;
  readonly busy: boolean;
  readonly connectable: boolean;
  readonly failure: string | null;
  readonly onConfirming: (confirming: boolean) => void;
  readonly onView: (opener: HTMLElement) => void;
  readonly onReplace: (opener: HTMLElement) => void;
  readonly onRemove: () => void;
}) {
  const removeButton = useRef<HTMLButtonElement>(null);
  const count = accounts.length;
  const personal = profile.provider === api.COMPOSIO_PERSONAL;
  const kind = personal
    ? api.providerName(profile.provider)
    : `${api.providerName(profile.provider)} project`;
  const keep = () => {
    removeButton.current?.focus();
    onConfirming(false);
  };
  const names = accounts.map((account) => api.accountName(account)).join(", ");
  return (
    <div
      role="group"
      aria-label={`Provider ${profile.name}`}
      data-settings-escape={confirming ? "" : undefined}
      onKeyDown={(event) => {
        if (event.key === "Escape" && confirming) {
          event.preventDefault();
          keep();
        }
      }}
      className="flex flex-col"
    >
      <div
        className="
          flex settings-row flex-wrap items-center gap-x-2 gap-y-1 px-3 py-2
        "
      >
        <div className="flex min-w-0 flex-1 basis-1/2 flex-col">
          <span className="text-base font-medium wrap-break-word">
            {profile.name}
          </span>
          <span className="text-xs text-muted-foreground">
            {`${kind} · ${count === 1 ? "1 app account" : `${String(count)} app accounts`}`}
          </span>
        </div>
        {/* On a phone these take their own line, below the name and the bin. */}
        <div
          className="
            flex min-w-0 flex-wrap items-center gap-x-2
            max-sm:order-last max-sm:basis-full
            sm:contents
          "
        >
          <Button
            variant="outline"
            size="sm"
            aria-label={`View connections for ${profile.name}`}
            disabled={!connectable}
            onClick={(event) => {
              onView(event.currentTarget);
            }}
          >
            View connections
          </Button>
          {/* Only an existing account can prove a new project key's project. */}
          {count === 0 && !personal ? null : (
            <Button
              variant="ghost"
              size="sm"
              aria-label={`Replace key of ${profile.name}`}
              disabled={!connectable}
              onClick={(event) => {
                onReplace(event.currentTarget);
              }}
            >
              Replace key
            </Button>
          )}
        </div>
        <Button
          ref={removeButton}
          variant="ghost"
          size="icon"
          aria-label={`Remove provider ${profile.name}`}
          disabled={busy}
          onClick={() => {
            onConfirming(true);
          }}
        >
          <Trash2 aria-hidden="true" className="size-4" />
        </Button>
      </div>
      {confirming ? (
        <Panel>
          <Confirm
            question={
              count === 0
                ? `Remove ${profile.name}? croffle deletes its key.`
                : `Remove ${profile.name}? croffle deletes its key and forgets these accounts, which stay signed in at Composio: ${names}.`
            }
            confirm="Remove provider"
            keep="Keep"
            destructive
            busy={busy}
            onConfirm={onRemove}
            onKeep={keep}
          />
        </Panel>
      ) : null}
      {failure === null ? null : (
        <p
          role="alert"
          className="px-3 pb-2 text-sm wrap-break-word text-destructive"
        >
          {failure}
        </p>
      )}
    </div>
  );
}

/**
 * Settings → Integrations (ADR 0070): app accounts connected through a
 * provider, each given to its own bots. Without a profile the page is the
 * one key field; storing a key goes straight on to the connections the
 * profile already has, or to picking an app. Access changes save at once (one
 * request at a time, the newest choice last). Reloads when any device changes
 * them (`revision`). The address says which account's access or label is open
 * (see `useSettingsSheet`): below its row, or on a phone in a sheet.
 */
export function IntegrationsPage({
  engineKey,
  bots,
  revision,
  botId,
}: {
  readonly engineKey: string;
  /** The engine's live bot roster. */
  readonly bots: readonly Bot[];
  /** Cursor of the newest `integrations` change seen; a change reloads. */
  readonly revision: bigint;
  /** The bot the chat shows, checked first for a new account. */
  readonly botId: number | undefined;
}) {
  const limitId = useId();
  const phone = usePhoneLayout();
  const {
    state,
    failure: loadFailure,
    load,
    patch,
  } = useIntegrations(engineKey, revision);
  const connectButton = useRef<HTMLButtonElement>(null);
  /** What opened the dialog, which gets the focus back. */
  const opener = useRef<HTMLElement | null>(null);
  /** The account rows on a phone, by account. */
  const rows = useRef(new Map<string, HTMLButtonElement>());
  /** The account whose sheet shows, for work that ends late. */
  const shownSheet = useRef<string | null>(null);
  /** What gets the focus once the sheet closes. */
  const returnFocus = useRef<HTMLElement | null>(null);
  /** A change runs: set at once, so a second one cannot slip through. */
  const working = useRef(false);
  /** Access choices not yet saved, by account; the newest one wins. */
  const unsaved = useRef(new Map<string, api.Access>());
  const [busy, setBusy] = useState(false);
  const [edits, setEdits] = useState<ReadonlyMap<string, api.Access>>(
    () => new Map(),
  );
  const [savedId, setSavedId] = useState<string | null>(null);
  const {
    id: openId,
    view: openView,
    show,
    close,
  } = useSettingsSheet(INTEGRATIONS_TARGET);
  const detail: Detail = openView === "edit" ? "edit" : "access";
  /** The account that is asked how to disconnect. */
  const [asking, setAsking] = useState<string | null>(null);
  /** The profile whose removal is asked about. */
  const [removing, setRemoving] = useState<string | null>(null);
  const [failure, setFailure] = useState<{ id: string; text: string } | null>(
    null,
  );
  const [note, setNote] = useState<string | null>(null);
  /** What a change left behind at the provider, for the user to finish. */
  const [leftover, setLeftover] = useState<string | null>(null);
  const [dialog, setDialog] = useState<Open | null>(null);
  /** A request of the dialog runs, so it must not close. */
  const [held, setHeld] = useState(false);
  const labels = useMemo(() => botLabels(bots), [bots]);

  // A question ends with the page it was asked on.
  const place = `${openId ?? ""}/${detail}`;
  const [lastPlace, setLastPlace] = useState(place);
  if (place !== lastPlace) {
    setLastPlace(place);
    setAsking(null);
  }

  // The address of an account that is gone, or that Composio would not give
  // up and thus has no details but on a phone, leads to the page once that is
  // known.
  const gone =
    openId !== null &&
    state !== null &&
    loadFailure === null &&
    !state.accounts.some(
      (account) =>
        account.id === openId &&
        (phone || account.status !== "revocation_failed"),
    );
  useEffect(() => {
    if (gone) show(null, null, "replace");
  }, [gone, show]);

  // One sheet at a time, and none under the dialog.
  const sheetAccount = asking ?? openId;
  const sheetId =
    phone &&
    dialog === null &&
    state?.accounts.some((account) => account.id === sheetAccount) === true
      ? sheetAccount
      : null;
  useLayoutEffect(() => {
    shownSheet.current = sheetId;
    if (sheetId !== null) {
      returnFocus.current = rows.current.get(sheetId) ?? null;
    }
  }, [sheetId]);

  /**
   * Moves the focus on from a control of an account that its own action took
   * away. A sheet keeps the focus and returns it to the row when it closes,
   * unless that row goes too (`removed`).
   */
  const moveFocus = (accountId: string, removed: boolean) => {
    if (shownSheet.current === null) {
      connectButton.current?.focus();
    } else if (removed && shownSheet.current === accountId) {
      returnFocus.current = connectButton.current;
    }
  };

  /** Shows `view` of an account, or closes with null what it shows. */
  const showView = (accountId: string, view: View | null) => {
    if (view === "disconnect") {
      setAsking(accountId);
      return;
    }
    setAsking(null);
    if (view !== null) {
      if (openId !== accountId || detail !== view) {
        // Back leaves a sheet whichever of its sections were looked at.
        show(
          accountId,
          view,
          phone && openId === accountId ? "replace" : "push",
        );
      }
    } else if (
      openId === accountId &&
      // What the question how to disconnect replaced shows again.
      asking !== accountId
    ) {
      show(null);
    }
  };

  const closeSheet = () => {
    // A question ends with what the address opens, if that opens anything.
    if (openId !== null) close();
    else setAsking(null);
  };

  /**
   * Closes what an account shows once a change that ends it is done, then
   * runs `after`, which on a phone may be a moment later.
   */
  const closeAccount = (accountId: string, after?: () => void) => {
    setAsking((current) => (current === accountId ? null : current));
    if (phone && openId === accountId) {
      close(after);
      return;
    }
    if (openId === accountId) show(null, null, "replace");
    after?.();
  };

  const openDialog = (next: Open, from: HTMLElement | null) => {
    opener.current = from;
    setNote(null);
    setLeftover(null);
    setDialog(next);
  };

  /** Sends the oldest unsaved access choice, if no change runs. */
  const flush = () => {
    if (working.current) return;
    const next = unsaved.current.entries().next();
    if (next.done === true) return;
    const [accountId, access] = next.value;
    working.current = true;
    setBusy(true);
    const settle = () => {
      working.current = false;
      setBusy(false);
      setEdits(new Map(unsaved.current));
      void load();
      flush();
    };
    api.assignAccount(engineKey, accountId, access).then(
      () => {
        // A newer choice of the same account is sent next.
        if (unsaved.current.get(accountId) === access) {
          unsaved.current.delete(accountId);
          setSavedId(accountId);
        }
        patch(accountId, { botIds: access });
        settle();
      },
      (error: unknown) => {
        // A newer choice of the same account is sent next and says itself
        // whether it was saved.
        if (unsaved.current.get(accountId) === access) {
          unsaved.current.delete(accountId);
          setFailure({ id: accountId, text: accountFailure(error) });
        }
        settle();
      },
    );
  };

  const assign = (accountId: string, access: api.Access) => {
    unsaved.current.set(accountId, access);
    setEdits(new Map(unsaved.current));
    setSavedId(null);
    setNote(null);
    setFailure((current) => (current?.id === accountId ? null : current));
    flush();
  };

  /** Runs one other change of an account or profile, then reloads. */
  const run = <T,>(
    id: string,
    task: () => Promise<T>,
    done: (value: T) => void,
    failed?: () => void,
  ) => {
    if (working.current) return;
    working.current = true;
    setBusy(true);
    setSavedId(null);
    setNote(null);
    setLeftover(null);
    setFailure(null);
    const settle = () => {
      working.current = false;
      setBusy(false);
      void load();
      flush();
    };
    task().then(
      (value) => {
        done(value);
        settle();
      },
      (error: unknown) => {
        setFailure({ id, text: accountFailure(error) });
        failed?.();
        settle();
      },
    );
  };

  const disconnect = (account: api.Account, revoke: boolean) => {
    const name = api.accountName(account);
    const app = api.appName(account.app);
    run(
      account.id,
      () => api.disconnectAccount(engineKey, account.id, revoke),
      ({ revoked, deleted }) => {
        // Its bots are gone either way.
        unsaved.current.delete(account.id);
        setEdits(new Map(unsaved.current));
        if (revoke && !deleted && shownSheet.current === account.id) {
          // Its sheet stays, with what went wrong and how to try again.
          setAsking(null);
        } else {
          closeAccount(account.id, () => {
            moveFocus(account.id, true);
          });
        }
        if (!revoke) {
          setNote(`Removed ${name} from croffle.`);
        } else if (!deleted) {
          patch(account.id, { status: "revocation_failed", botIds: [] });
          setFailure({
            id: account.id,
            text: revoked
              ? `${app} access was revoked, but Composio did not delete the sign-in. Try again.`
              : "Composio did not revoke or delete the sign-in. Try again.",
          });
        } else if (revoked) {
          setNote(`Removed ${name} and revoked its access.`);
        } else {
          setLeftover(
            `Removed ${name}, and Composio deleted its sign-in, but ${app} may still trust Composio. Remove Composio in the security settings of your ${app} account.`,
          );
        }
      },
      () => {
        // A sheet stays and shows why.
        if (shownSheet.current === account.id) return;
        // The account may be unusable by now; the reload shows it.
        moveFocus(account.id, false);
        closeAccount(account.id);
      },
    );
  };

  const profiles = state?.profiles ?? [];
  const accounts = state?.accounts ?? [];
  const connectable = state?.enabled === true;
  const full = accounts.length >= api.MAX_ACCOUNTS;
  const profileNames = new Map(
    profiles.map((profile) => [profile.id, api.profileLabel(profile)]),
  );

  const added = async (profileId: string, name: string) => {
    const next = await load();
    setNote(`Added ${name}.`);
    // On to its first app, unless the profile is gone again.
    setDialog(
      next?.profiles.some((profile) => profile.id === profileId) === true
        ? { kind: "connect", profileId, reconnect: null }
        : null,
    );
  };

  const problem =
    loadFailure === null ? null : (
      <Problem
        onRetry={() => {
          void load();
        }}
      >
        {state === null
          ? "Check the connection to the engine."
          : "Could not refresh the integrations. Showing the last loaded ones."}
      </Problem>
    );
  const offNotice =
    state === null || state.enabled ? null : (
      <SettingsSection
        // Search finds the page's first section, whichever that is.
        id={profiles.length === 0 ? INTEGRATIONS_TARGET : undefined}
      >
        <SettingsGroup>
          <p className="px-3 py-2 text-sm wrap-break-word text-foreground">
            Integrations are off. Ask the operator to check the engine’s
            encryption key.
          </p>
        </SettingsGroup>
      </SettingsSection>
    );

  return (
    <SettingsPage
      title="Integrations"
      description="A provider like Composio connects your app accounts. Choose which bots can use each account."
      action={
        profiles.length === 0 ? undefined : (
          <Button
            ref={connectButton}
            size="sm"
            disabled={!connectable}
            aria-disabled={full ? true : undefined}
            aria-describedby={full ? limitId : undefined}
            className="
              aria-disabled:cursor-not-allowed aria-disabled:opacity-50
            "
            onClick={(event) => {
              const first = profiles[0];
              if (full || first === undefined) return;
              openDialog(
                { kind: "connect", profileId: first.id, reconnect: null },
                event.currentTarget,
              );
            }}
          >
            <Plus aria-hidden="true" className="size-4" />
            Connect app
          </Button>
        )
      }
    >
      <Announcer note={note} />
      {offNotice}
      {state === null ? (
        <SettingsSection id={INTEGRATIONS_TARGET} busy={loadFailure === null}>
          <SettingsGroup>
            <p className="px-3 py-2 text-sm text-muted-foreground">
              {loadFailure === null
                ? "Loading the integrations…"
                : "Could not load the integrations."}
            </p>
          </SettingsGroup>
          {problem}
        </SettingsSection>
      ) : profiles.length === 0 ? (
        connectable ? (
          <SettingsSection
            id={INTEGRATIONS_TARGET}
            title="Connect Composio"
            description="Optional. Composio handles the sign-in to each app. MCP servers work without it."
          >
            <SettingsGroup>
              <div className="px-3 py-2">
                <ProfileForm
                  engineKey={engineKey}
                  profiles={profiles}
                  cancel={false}
                  onBusy={setHeld}
                  onAdded={added}
                />
              </div>
            </SettingsGroup>
            {problem}
          </SettingsSection>
        ) : null
      ) : (
        <>
          <SettingsSection
            id={INTEGRATIONS_TARGET}
            title="App accounts"
            description={
              <span id={limitId}>
                {full
                  ? `All ${String(api.MAX_ACCOUNTS)} app accounts are in use. Disconnect one to add another.`
                  : `Tool calls follow each bot's "MCP tools" approval. A bot with several accounts of one app asks you which one to use.`}
              </span>
            }
          >
            <SettingsGroup>
              {accounts.length === 0 ? (
                <div className="flex flex-col gap-1 px-3 py-2">
                  <p className="text-base font-medium text-foreground">
                    No app accounts yet.
                  </p>
                  <p className="text-sm text-muted-foreground">
                    Use “Connect app” to add an account like Gmail or GitHub:
                    one already connected in Composio, or a new sign-in.
                  </p>
                </div>
              ) : (
                <ul aria-label="App accounts" className="flex flex-col">
                  {accounts.map((account) => (
                    <li key={account.id}>
                      <AccountRow
                        account={account}
                        accounts={accounts}
                        profile={profileNames.get(account.profileId) ?? ""}
                        access={
                          edits.has(account.id)
                            ? (edits.get(account.id) ?? null)
                            : account.botIds
                        }
                        saving={edits.has(account.id)}
                        saved={savedId === account.id}
                        bots={bots}
                        labels={labels}
                        view={
                          asking === account.id
                            ? "disconnect"
                            : openId === account.id
                              ? detail
                              : null
                        }
                        busy={busy}
                        connectable={connectable}
                        failure={
                          failure?.id === account.id ? failure.text : null
                        }
                        phone={phone}
                        sheet={sheetId === account.id}
                        note={note}
                        rowRef={(button) => {
                          if (button === null) rows.current.delete(account.id);
                          else rows.current.set(account.id, button);
                        }}
                        returnFocus={returnFocus}
                        onView={(next) => {
                          // The sheet announces only what happens in it.
                          if (phone) setNote(null);
                          showView(account.id, next);
                        }}
                        onClose={closeSheet}
                        onAssign={(access) => {
                          assign(account.id, access);
                        }}
                        onRename={(label) => {
                          run(
                            account.id,
                            () =>
                              api.renameAccount(engineKey, account.id, label),
                            () => {
                              patch(account.id, { label });
                              closeAccount(account.id);
                              setNote(
                                `Renamed to ${api.accountName({ ...account, label })}.`,
                              );
                            },
                          );
                        }}
                        onConfirm={(id) => {
                          run(
                            account.id,
                            () => api.confirmAccount(engineKey, account.id, id),
                            () => {
                              patch(account.id, {
                                confirmBotIds: account.confirmBotIds.filter(
                                  (other) => other !== id,
                                ),
                              });
                              setNote(
                                `${labels.get(id) ?? "The bot"} uses ${api.accountName(account)} without asking.`,
                              );
                              moveFocus(account.id, false);
                            },
                          );
                        }}
                        onReconnect={(from) => {
                          openDialog(
                            {
                              kind: "connect",
                              profileId: account.profileId,
                              reconnect: account,
                            },
                            // The dialog replaces the sheet and its buttons.
                            phone ? returnFocus.current : from,
                          );
                        }}
                        onDisconnect={(revoke) => {
                          disconnect(account, revoke);
                        }}
                      />
                    </li>
                  ))}
                </ul>
              )}
              {leftover === null ? null : (
                <p
                  role="alert"
                  className="px-3 py-2 text-sm wrap-break-word text-warning"
                >
                  {leftover}
                </p>
              )}
            </SettingsGroup>
            {problem}
          </SettingsSection>
          <SettingsSection title="Providers" description={DATA_NOTICE}>
            <SettingsGroup>
              <ul aria-label="Providers" className="flex flex-col">
                {profiles.map((profile) => (
                  <li key={profile.id}>
                    <ProfileRow
                      profile={profile}
                      accounts={accounts.filter(
                        (account) => account.profileId === profile.id,
                      )}
                      confirming={removing === profile.id}
                      busy={busy}
                      connectable={connectable}
                      failure={failure?.id === profile.id ? failure.text : null}
                      onConfirming={(confirming) => {
                        setRemoving(confirming ? profile.id : null);
                      }}
                      onView={(from) => {
                        openDialog(
                          {
                            kind: "connect",
                            profileId: profile.id,
                            reconnect: null,
                          },
                          from,
                        );
                      }}
                      onReplace={(from) => {
                        openDialog({ kind: "key", profile }, from);
                      }}
                      onRemove={() => {
                        run(
                          profile.id,
                          () => api.removeProfile(engineKey, profile.id),
                          () => {
                            setRemoving(null);
                            setNote(`Removed ${profile.name}.`);
                            connectButton.current?.focus();
                          },
                        );
                      }}
                    />
                  </li>
                ))}
              </ul>
              {profiles.length >= api.MAX_PROFILES ? null : (
                <div className="px-3 py-1">
                  <Button
                    variant="secondary"
                    size="sm"
                    disabled={!connectable}
                    onClick={(event) => {
                      openDialog({ kind: "profile" }, event.currentTarget);
                    }}
                  >
                    <Plus aria-hidden="true" className="size-4" />
                    Add provider
                  </Button>
                </div>
              )}
            </SettingsGroup>
          </SettingsSection>
        </>
      )}
      <Dialog
        open={dialog !== null}
        onOpenChange={(next) => {
          // A request that runs keeps its form until it is answered.
          if (!next && !held) setDialog(null);
        }}
      >
        {dialog === null ? null : (
          <DialogContent
            // As in the MCP server dialog: the Settings window's shortcuts
            // must not reach the page below.
            onKeyDown={(event) => {
              event.stopPropagation();
            }}
            onCloseAutoFocus={(event) => {
              event.preventDefault();
              // The sheet that the dialog had replaced has the focus again.
              if (shownSheet.current !== null) return;
              const from = opener.current;
              (from?.isConnected === true
                ? from
                : connectButton.current
              )?.focus();
            }}
            className="mcp-dialog-width gap-3 p-4"
          >
            {dialog.kind === "profile" ? (
              <>
                <DialogHeader className="gap-0.5">
                  <DialogTitle>Add provider</DialogTitle>
                  <DialogDescription>
                    Your Composio For You connections, or another developer
                    project.
                  </DialogDescription>
                </DialogHeader>
                <ProfileForm
                  engineKey={engineKey}
                  profiles={profiles}
                  cancel
                  onBusy={setHeld}
                  onAdded={added}
                />
              </>
            ) : dialog.kind === "key" ? (
              <ReplaceKey
                engineKey={engineKey}
                profile={dialog.profile}
                onBusy={setHeld}
                onReplaced={() => {
                  setDialog(null);
                  setNote(`Replaced the key of ${dialog.profile.name}.`);
                  void load();
                }}
              />
            ) : (
              <ConnectApp
                engineKey={engineKey}
                profiles={profiles}
                accounts={accounts}
                bots={bots}
                labels={labels}
                botId={botId}
                profileId={dialog.profileId}
                reconnect={dialog.reconnect}
                full={full}
                onAddProfile={() => {
                  setDialog({ kind: "profile" });
                }}
                onBusy={setHeld}
                onDone={(text, left) => {
                  const closeDialog = () => {
                    setDialog(null);
                  };
                  // The sheet below must not show again on its way out.
                  if (dialog.reconnect === null) closeDialog();
                  else closeAccount(dialog.reconnect.id, closeDialog);
                  setNote(text);
                  setLeftover(left);
                  void load();
                }}
              />
            )}
          </DialogContent>
        )}
      </Dialog>
    </SettingsPage>
  );
}

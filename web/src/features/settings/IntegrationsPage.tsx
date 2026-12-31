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

import { t, type PlainKey } from "../../i18n";
import {
  Button,
  DetailDialog,
  Dialog,
  DialogContent,
  DialogExit,
  DialogHeader,
  DialogTitle,
  SettingsGroup,
  SettingsSection,
  useHeld,
  usePhoneLayout,
  useUnsaved,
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
  commonFailureKey,
  ConnectApp,
  labelProblem,
  labelProblemText,
  ProfileForm,
  ReplaceKey,
  type Done,
  type LabelProblem,
} from "./IntegrationForms";
import * as api from "./integrations";
import { LoadingRows } from "./LoadingRows";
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

/** The search target and detail route for app accounts. */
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

/** What a change left behind for the user to remove. */
type Leftover =
  /** Composio may still be allowed in the settings of the `app` itself. */
  | { readonly kind: "app"; readonly name: string; readonly app: string }
  /** Composio still holds the sign-in that a new one replaced. */
  | { readonly kind: "signIn"; readonly done: Done };

function leftoverText(leftover: Leftover): string {
  if (leftover.kind === "app") {
    const { name, app } = leftover;
    return t("integrations.leftover.app", { name, app });
  }
  const { key, name } = leftover.done;
  return t("integrations.leftover.signIn", { done: t(key, { name }) });
}

/** What the bin does to an account, and its name with the account's. */
const REMOVALS = {
  disconnect: {
    word: "integrations.disconnect",
    named: "integrations.disconnect.named",
  },
  forget: { word: "integrations.forget", named: "integrations.forget.named" },
  remove: { word: "integrations.remove", named: "integrations.remove.named" },
} as const;

function accountFailure(error: unknown): PlainKey {
  switch (error instanceof api.RequestError ? error.code : "") {
    case "conflict":
      return "integrations.failure.changed";
    case "invalid":
      return "integrations.failure.refused";
    case "forbidden":
      return "integrations.failure.key";
    default:
      return commonFailureKey(error);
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

/**
 * A new label for an account; its ID and bots stay. On a phone the button
 * that saves it is in the footer of the sheet.
 */
function LabelForm({
  id,
  account,
  accounts,
  busy,
  phone,
  onSave,
}: {
  /** Of the form, for the button that submits it. */
  readonly id: string;
  readonly account: api.Account;
  readonly accounts: readonly api.Account[];
  readonly busy: boolean;
  readonly phone: boolean;
  readonly onSave: (label: string) => void;
}) {
  const [label, setLabel] = useState(account.label);
  const [problem, setProblem] = useState<LabelProblem | null>(null);
  // Below its row it is no part of a dialog of its own.
  useUnsaved(phone && !busy && label.trim() !== account.label);
  const submit = (event: SubmitEvent<HTMLFormElement>) => {
    event.preventDefault();
    if (busy) return;
    const trimmed = label.trim();
    const refused = labelProblem(accounts, account.app, trimmed, account.id);
    setProblem(refused);
    if (refused === null) onSave(trimmed);
  };
  return (
    <form id={id} noValidate onSubmit={submit} className="flex flex-col gap-2">
      <Field
        label={t("integrations.label")}
        problem={labelProblemText(problem, api.appName(account.app))}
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
      {phone ? null : (
        <Button
          type="submit"
          variant="secondary"
          size="sm"
          disabled={busy}
          className="self-start"
        >
          {t("integrations.label.save")}
        </Button>
      )}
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
  const held = account.status === "revocation_failed";
  const imported = account.imported === true;
  const name = api.accountName(account);
  let question = t("integrations.disconnect.question", { name });
  if (held) {
    question = t("integrations.forget.question", { name });
  } else if (imported) {
    question = t("integrations.remove.question", { name });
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
            {t("integrations.disconnect.revoke")}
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
          {t("integrations.disconnect.keepSignIn")}
        </Button>
        <Button ref={keep} variant="outline" size="sm" onClick={onKeep}>
          {t("integrations.keep")}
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
  readonly onReconnect: (opener: HTMLElement) => void;
  readonly onDisconnect: (revoke: boolean) => void;
}) {
  const panelId = useId();
  const labelId = useId();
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
  if (saving) status = t("integrations.saving");
  else if (saved) status = t("integrations.saved");

  const via = t("integrations.account.via", { provider: profile });
  const identity =
    account.identity === null ? via : `${account.identity} · ${via}`;
  let trouble: string | null = null;
  if (held) {
    trouble = t("integrations.account.held");
  } else if (account.status === "reconnect") {
    trouble = imported
      ? t("integrations.account.broken")
      : t("integrations.account.expired");
  }
  let removal: keyof typeof REMOVALS = "disconnect";
  if (held) removal = "forget";
  else if (imported) removal = "remove";
  const removeName = t(REMOVALS[removal].named, { name });

  const retryButton = (
    <Button
      variant="outline"
      size="sm"
      aria-label={t("integrations.disconnect.retry", { name })}
      disabled={busy}
      onClick={() => {
        onDisconnect(true);
      }}
    >
      {t("common.tryAgain")}
    </Button>
  );
  const reconnectButton =
    account.status === "reconnect" && !imported ? (
      <Button
        size="sm"
        aria-label={t("integrations.reconnect.named", { name })}
        disabled={!connectable}
        onClick={(event) => {
          onReconnect(event.currentTarget);
        }}
      >
        {t("integrations.reconnect")}
      </Button>
    ) : null;
  const accessFields = (
    <>
      <AccessFields
        selectLabel={t("integrations.access.named", { name })}
        listLabel={t("integrations.bots.named", { name })}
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
        id={labelId}
        account={account}
        accounts={accounts}
        busy={busy}
        phone={phone}
        onSave={(label) => {
          refocus.current = editButton;
          onRename(label);
        }}
      />
      {!imported && account.status === "connected" ? (
        <Button
          variant={phone ? "outline" : "ghost"}
          size="sm"
          disabled={!connectable}
          onClick={(event) => {
            onReconnect(event.currentTarget);
          }}
          className="self-start"
        >
          {t("integrations.account.signInAgain")}
        </Button>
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
        ? t("integrations.bots.all")
        : botCount(bots.filter((bot) => access.includes(bot.id)).length);
    return (
      <div
        role="group"
        aria-label={t("integrations.account.named", { name })}
        aria-busy={saving}
        className="flex flex-col"
      >
        <ConnectionRow
          ref={rowRef}
          kind="app"
          name={name}
          detail={identity}
          access={users}
          status={null}
          warning={
            imported && trouble !== null
              ? t("integrations.account.broken.short")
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
        <DialogExit>
          {sheet ? (
            <DetailDialog
              title={name}
              description={t("integrations.account.sheet")}
              onClose={onClose}
              returnFocus={returnFocus}
              footer={
                view === "edit" && !held ? (
                  <Button type="submit" form={labelId} disabled={busy}>
                    {t("integrations.label.save")}
                  </Button>
                ) : null
              }
              action={
                view === "disconnect" ? null : (
                  <ConnectionActions
                    ref={removeButton}
                    actions={[
                      {
                        label: t(REMOVALS[removal].word),
                        name: removeName,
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
                    others={["edit"]}
                    onChange={(next) => {
                      show(next);
                    }}
                  />
                  <div className="flex flex-col gap-2">
                    {view === "edit" ? editFields : accessFields}
                  </div>
                </>
              )}
            </DetailDialog>
          ) : null}
        </DialogExit>
      </div>
    );
  }

  return (
    <div
      ref={row}
      role="group"
      aria-label={t("integrations.account.named", { name })}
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
          flex settings-row flex-wrap items-center gap-x-2 gap-y-2 px-5 py-4
          lg:flex-nowrap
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
              aria-label={t("integrations.account.edit", { name })}
              aria-expanded={view === "edit"}
              aria-controls={view === "edit" ? panelId : undefined}
              onClick={() => {
                show(view === "edit" ? null : "edit");
              }}
            >
              {t("integrations.edit")}
            </Button>
          </>
        )}
        <Button
          ref={removeButton}
          variant="ghost"
          size="icon"
          aria-label={removeName}
          disabled={busy}
          onClick={() => {
            show("disconnect");
          }}
        >
          <Trash2 aria-hidden="true" className="size-4" />
        </Button>
      </div>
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
  const provider = api.providerName(profile.provider);
  const kind = personal
    ? provider
    : t("integrations.provider.project", { provider });
  const keep = () => {
    removeButton.current?.focus();
    onConfirming(false);
  };
  const names = accounts.map((account) => api.accountName(account)).join(", ");
  return (
    <div
      role="group"
      aria-label={t("integrations.provider.named", { name: profile.name })}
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
          flex settings-row flex-wrap items-center gap-x-2 gap-y-2 px-5 py-4
        "
      >
        <div className="flex min-w-0 flex-1 basis-1/2 flex-col">
          <span className="text-sm font-medium wrap-break-word">
            {profile.name}
          </span>
          <span className="text-sm text-muted-foreground">
            {`${kind} · ${t("integrations.provider.accounts", { count })}`}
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
            aria-label={t("integrations.provider.connections.named", {
              name: profile.name,
            })}
            disabled={!connectable}
            onClick={(event) => {
              onView(event.currentTarget);
            }}
          >
            {t("integrations.provider.connections")}
          </Button>
          {/* Only an existing account can prove a new project key's project. */}
          {count === 0 && !personal ? null : (
            <Button
              variant="ghost"
              size="sm"
              aria-label={t("integrations.key.replace.named", {
                name: profile.name,
              })}
              disabled={!connectable}
              onClick={(event) => {
                onReplace(event.currentTarget);
              }}
            >
              {t("integrations.key.replace")}
            </Button>
          )}
        </div>
        <Button
          ref={removeButton}
          variant="ghost"
          size="icon"
          aria-label={t("integrations.provider.remove.named", {
            name: profile.name,
          })}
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
                ? t("integrations.provider.remove.question", {
                    name: profile.name,
                  })
                : t("integrations.provider.remove.questionAccounts", {
                    name: profile.name,
                    accounts: names,
                  })
            }
            confirm={t("integrations.provider.remove")}
            keep={t("integrations.keep")}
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
 * provider, each given to its own bots. The first provider is set up
 * inline; storing a key goes straight on to the connections the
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
  children,
}: {
  readonly engineKey: string;
  /** The engine's live bot roster. */
  readonly bots: readonly Bot[];
  /** Cursor of the newest `integrations` change seen; a change reloads. */
  readonly revision: bigint;
  /** The bot the chat shows, checked first for a new account. */
  readonly botId: number | undefined;
  /** Other connection sections, between app accounts and their providers. */
  readonly children?: ReactNode;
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
  const [failure, setFailure] = useState<{
    readonly id: string;
    readonly text: PlainKey;
  } | null>(null);
  const [note, setNote] = useState<string | null>(null);
  /** What a change left behind at the provider, for the user to finish. */
  const [leftover, setLeftover] = useState<Leftover | null>(null);
  const [dialog, setDialog] = useState<Open | null>(null);
  /** Also of the one that has just closed. */
  const dialogKind = useHeld(dialog?.kind, dialog === null);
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
          setNote(t("integrations.removed", { name }));
        } else if (!deleted) {
          patch(account.id, { status: "revocation_failed", botIds: [] });
          setFailure({
            id: account.id,
            text: revoked
              ? "integrations.failure.notDeleted"
              : "integrations.failure.notRevoked",
          });
        } else if (revoked) {
          setNote(t("integrations.revoked", { name }));
        } else {
          setLeftover({ kind: "app", name, app });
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
    setNote(t("integrations.provider.added", { name }));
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
          ? t("integrations.checkConnection")
          : t("integrations.refreshFailed")}
      </Problem>
    );
  const loading = state === null && loadFailure === null;
  const hasProfiles = profiles.length > 0;

  return (
    <>
      <SettingsSection
        id={INTEGRATIONS_TARGET}
        title={t("integrations.title")}
        busy={loading}
        action={
          loading ? (
            // As tall as the button, so the list below it stays in place.
            <div
              className="
                min-h-8
                pointer-coarse:min-h-11
              "
            />
          ) : !hasProfiles ? undefined : (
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
              {t("integrations.connect")}
            </Button>
          )
        }
        description={
          full ? (
            <span id={limitId}>
              {t("integrations.full", { max: api.MAX_ACCOUNTS })}
            </span>
          ) : undefined
        }
      >
        <Announcer note={note} />
        <SettingsGroup>
          {state === null ? (
            loading ? (
              <LoadingRows>{t("integrations.loading")}</LoadingRows>
            ) : (
              <p className="px-3 py-2 text-sm text-muted-foreground">
                {t("integrations.loadFailed")}
              </p>
            )
          ) : !hasProfiles && connectable ? (
            <p className="px-3 py-2 text-sm text-muted-foreground">
              {t("integrations.setup")}
            </p>
          ) : accounts.length === 0 ? (
            <p className="px-3 py-2 text-sm text-muted-foreground">
              {t("integrations.empty")}
            </p>
          ) : (
            <ul
              aria-label={t("integrations.accounts")}
              className="flex flex-col"
            >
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
                      failure?.id === account.id ? t(failure.text) : null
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
                        () => api.renameAccount(engineKey, account.id, label),
                        () => {
                          patch(account.id, { label });
                          closeAccount(account.id);
                          setNote(
                            t("integrations.renamed", {
                              name: api.accountName({ ...account, label }),
                            }),
                          );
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
              {leftoverText(leftover)}
            </p>
          )}
        </SettingsGroup>
        {problem}
      </SettingsSection>
      {children}
      <SettingsSection
        id="app-provider"
        title={t("integrations.provider.title")}
        busy={loading}
        action={
          !hasProfiles || profiles.length >= api.MAX_PROFILES ? undefined : (
            <Button
              variant="secondary"
              size="sm"
              disabled={!connectable}
              onClick={(event) => {
                openDialog({ kind: "profile" }, event.currentTarget);
              }}
            >
              <Plus aria-hidden="true" className="size-4" />
              {t("integrations.provider.add")}
            </Button>
          )
        }
      >
        <SettingsGroup>
          {state === null ? (
            <p className="px-3 py-2 text-sm text-muted-foreground">
              {loading
                ? t("integrations.provider.loading")
                : t("integrations.provider.loadFailed")}
            </p>
          ) : !connectable ? (
            <p className="px-3 py-2 text-sm wrap-break-word text-foreground">
              {t("integrations.provider.off")}
            </p>
          ) : !hasProfiles ? (
            <div className="px-3 py-2">
              <ProfileForm
                engineKey={engineKey}
                profiles={profiles}
                dialog={false}
                onBusy={setHeld}
                onAdded={added}
              />
            </div>
          ) : null}
          {hasProfiles ? (
            <ul
              aria-label={t("integrations.provider.list")}
              className="flex flex-col"
            >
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
                    failure={
                      failure?.id === profile.id ? t(failure.text) : null
                    }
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
                          setNote(
                            t("integrations.provider.removed", {
                              name: profile.name,
                            }),
                          );
                          connectButton.current?.focus();
                        },
                      );
                    }}
                  />
                </li>
              ))}
            </ul>
          ) : null}
        </SettingsGroup>
      </SettingsSection>
      <Dialog
        // The other two take a key.
        instant={dialogKind !== "connect"}
        open={dialog !== null}
        onOpenChange={(next) => {
          // A request that runs keeps its form until it is answered.
          if (!next && !held) setDialog(null);
        }}
      >
        {dialog === null ? null : (
          <DialogContent
            // A press outside does not lose a key typed in the other two.
            dismiss={dialog.kind === "connect" ? "free" : "buttons"}
            aria-describedby={undefined}
            aria-busy={held || undefined}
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
          >
            {dialog.kind === "profile" ? (
              <>
                <DialogHeader>
                  <DialogTitle>{t("integrations.provider.add")}</DialogTitle>
                </DialogHeader>
                <ProfileForm
                  engineKey={engineKey}
                  profiles={profiles}
                  dialog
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
                  setNote(
                    t("integrations.key.replaced", {
                      name: dialog.profile.name,
                    }),
                  );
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
                onDone={(done, oldKept) => {
                  const closeDialog = () => {
                    setDialog(null);
                  };
                  // The sheet below must not show again on its way out.
                  if (dialog.reconnect === null) closeDialog();
                  else closeAccount(dialog.reconnect.id, closeDialog);
                  setNote(t(done.key, { name: done.name }));
                  setLeftover(oldKept ? { kind: "signIn", done } : null);
                  void load();
                }}
              />
            )}
          </DialogContent>
        )}
      </Dialog>
    </>
  );
}

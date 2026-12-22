import { isTauri } from "@tauri-apps/api/core";
import { ChevronDown, ExternalLink, Plus, Server, Trash2 } from "lucide-react";
import {
  useCallback,
  useEffect,
  useId,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type KeyboardEvent,
} from "react";

import {
  Button,
  buttonVariants,
  cn,
  Dialog,
  DialogTrigger,
  Input,
  SettingsGroup,
  SettingsPage,
  SettingsSection,
} from "../../ui";
import type { Bot } from "../connection";
import { botLabels } from "../labels";
import * as api from "./mcp";
import { AccessFields, AddServer, toggled } from "./McpServerForm";
import { Problem } from "./Problem";

/** The search target of the page (the settings item `mcp`). */
export const MCP_TARGET = "mcp";

/** A request of the page; `add` belongs to the new-server dialog. */
type Step = "add" | "assign" | "remove";

/** A sign-in request of one server. */
type SignInStep = "start" | "cancel" | "disconnect";

/**
 * What a server shows besides itself: its access, a confirmation, or its
 * sign-in (with the disconnect question).
 */
type View = "access" | "all" | "confirm" | "signin" | "disconnect";

/** How often a sign-in started on this device is checked while it runs. */
export const POLL_MS = 2000;

function failureText(step: Step, error: unknown): string {
  switch (error instanceof api.RequestError ? error.code : "") {
    case "conflict":
      return step === "add"
        ? "Another server already has this name."
        : "Something changed first. Try again.";
    case "limited":
      return step === "add"
        ? `The engine already has ${String(api.MAX_SERVERS)} MCP servers. Remove one first.`
        : "Too many requests. Wait a moment and try again.";
    case "invalid":
      return step === "add"
        ? "The engine refused this server. Use a public https:// endpoint, or an endpoint listed exactly in the engine's CROFFLE_MCP_ENDPOINTS."
        : "The engine refused this change. The server or a bot may have changed on another device.";
    case "forbidden":
    case "unauthorized":
      return "This device can no longer change MCP servers.";
    default:
      switch (step) {
        case "add":
          return "Could not add the server. Try again.";
        case "assign":
          return "Could not save the access. Try again.";
        case "remove":
          return "Could not remove the server. Try again.";
      }
  }
}

function signInFailureText(step: SignInStep, error: unknown): string {
  switch (error instanceof api.RequestError ? error.code : "") {
    case "unavailable":
      return step === "start"
        ? "Could not reach the server's sign-in. It may not support signing in, or it is down. Try again later."
        : "The engine could not do this now. Try again.";
    case "forbidden":
      return step === "start"
        ? "The engine does not allow this server's sign-in addresses. They must be public https:// addresses, or listed exactly in the engine's CROFFLE_MCP_ENDPOINTS."
        : "This device can no longer change MCP servers.";
    case "invalid":
      return step === "start"
        ? "The engine or the provider refused this sign-in. Check the client ID and scopes, or leave them empty."
        : "The server changed on another device.";
    case "unauthorized":
      return "This device can no longer change MCP servers.";
    case "limited":
      return "Too many requests. Wait a moment and try again.";
    case "conflict":
      return "Something changed first. Try again.";
    default:
      switch (step) {
        case "start":
          return "Could not start the sign-in. Try again.";
        case "cancel":
          return "Could not cancel the sign-in. Try again.";
        case "disconnect":
          return "Could not disconnect. Try again.";
      }
  }
}

/** Why signing in cannot start here, or null when it can. */
function unavailableText(oauth: api.OauthState): string | null {
  if (!oauth.enabled) {
    return "Signing in is off. Ask the operator to check the engine's encryption key.";
  }
  if (oauth.redirectUri === null) {
    return "Signing in needs this app opened over https://, or over http:// on this computer (localhost), so the provider can return to it.";
  }
  if (isTauri()) {
    return "This app window cannot open the provider's page. Open croffle in a web browser to sign in.";
  }
  return null;
}

/**
 * A server's sign-in in its row: `state` on the sign-in button while one
 * runs or works, `problem` under the endpoint when it needs attention.
 */
function signInSummary(
  entry: api.OauthServer | undefined,
  waiting: boolean,
): { readonly state: string | null; readonly problem: string | null } {
  if (waiting) return { state: "Signing in…", problem: null };
  switch (entry?.status) {
    case "connected":
      return { state: "Signed in", problem: null };
    case "reconnect":
      return { state: null, problem: "Sign-in expired. Reconnect needed." };
    default:
      return {
        state: null,
        problem: entry?.outcome === "failed" ? "Sign-in did not finish" : null,
      };
  }
}

/** "No bots", "1 bot", "3 bots", or every bot; only bots that exist count. */
export function summary(access: api.Access, bots: readonly Bot[]): string {
  if (access === null) {
    return "All bots, including new ones";
  }
  const count = bots.filter((bot) => access.includes(bot.id)).length;
  if (count === 0) {
    return "No bots";
  }
  return count === 1 ? "1 bot" : `${String(count)} bots`;
}

/** Announces what an action did; the list shows the result itself. */
export function Announcer({ note }: { readonly note: string | null }) {
  return (
    <p role="status" className="sr-only">
      {note}
    </p>
  );
}

/**
 * Asks first; the safe choice has the focus, so Enter changes nothing.
 * `focusKeep` is off where the focus stays on the control that asked.
 */
export function Confirm({
  question,
  confirm,
  keep,
  destructive,
  busy,
  focusKeep = true,
  onConfirm,
  onKeep,
}: {
  readonly question: string;
  readonly confirm: string;
  readonly keep: string;
  readonly destructive: boolean;
  readonly busy: boolean;
  readonly focusKeep?: boolean;
  readonly onConfirm: () => void;
  readonly onKeep: () => void;
}) {
  const questionId = useId();
  const keepButton = useRef<HTMLButtonElement>(null);
  useEffect(() => {
    if (focusKeep) keepButton.current?.focus();
  }, [focusKeep]);
  return (
    <div
      role="group"
      aria-labelledby={questionId}
      className="flex flex-wrap items-center gap-2"
    >
      {/* On a narrow screen the buttons go below, not beside a thin column. */}
      <p
        id={questionId}
        className="
          min-w-0 flex-1 basis-full text-sm wrap-break-word text-foreground
          sm:basis-1/2
        "
      >
        {question}
      </p>
      <div className="flex flex-wrap gap-2">
        <Button
          variant={destructive ? "destructive" : "default"}
          size="sm"
          disabled={busy}
          onClick={onConfirm}
        >
          {confirm}
        </Button>
        <Button ref={keepButton} variant="outline" size="sm" onClick={onKeep}>
          {keep}
        </Button>
      </div>
    </div>
  );
}

/**
 * A server's optional OAuth sign-in, shared by every bot with access: its
 * state, a form for a public client ID and scopes (with the callback URL to
 * register), the provider's page as a link to a new tab once started, and
 * cancel, start again, sign in again, and disconnect (asked first). The
 * provider's page address is never shown as text, and nothing is kept in
 * the browser beyond this page.
 */
function SignInPanel({
  id,
  name,
  shared,
  oauth,
  loadFailed,
  entry,
  link,
  busy,
  locked,
  view,
  onView,
  onReload,
  onStart,
  onCancel,
  onDisconnect,
}: {
  readonly id: string;
  readonly name: string;
  /** Who uses the sign-in, as the row's access summary says. */
  readonly shared: string;
  readonly oauth: api.OauthState | null;
  readonly loadFailed: boolean;
  readonly entry: api.OauthServer | undefined;
  /** The provider's page of the sign-in this page started, while it runs. */
  readonly link: api.SignInLink | undefined;
  /** A sign-in request of this server runs. */
  readonly busy: boolean;
  /** Another sign-in request runs. */
  readonly locked: boolean;
  readonly view: "signin" | "disconnect";
  readonly onView: (view: View | null) => void;
  readonly onReload: () => void;
  readonly onStart: (clientId: string, scope: string) => void;
  readonly onCancel: () => void;
  readonly onDisconnect: () => void;
}) {
  const clientField = useId();
  const scopeField = useId();
  const [again, setAgain] = useState(false);
  const [clientId, setClientId] = useState("");
  const [scope, setScope] = useState("");
  const [problem, setProblem] = useState<{
    field: "client" | "scope";
    text: string;
  } | null>(null);

  if (oauth === null) {
    return (
      <div
        id={id}
        className="
          mx-3 mb-2 flex flex-col gap-2 rounded-lg bg-surface-sunken p-3
        "
      >
        <p className="text-sm text-muted-foreground">
          {loadFailed ? "Could not load the sign-in." : "Loading the sign-in…"}
        </p>
        {loadFailed ? (
          <div>
            <Button variant="outline" size="sm" onClick={onReload}>
              Try again
            </Button>
          </div>
        ) : null}
      </div>
    );
  }

  const status = entry?.status ?? "none";
  const waiting = entry?.pending === true || link !== undefined;
  const unavailable = unavailableText(oauth);
  const showForm = again || (!waiting && status !== "connected");

  let state: string;
  if (waiting) {
    state =
      link === undefined
        ? "Waiting for the sign-in started on this device to finish."
        : `Waiting for you to finish signing in on ${link.host}.`;
  } else if (entry?.outcome === "failed") {
    state =
      status === "connected"
        ? "The sign-in did not finish. The previous sign-in is still used."
        : "The sign-in did not finish. Try again.";
  } else if (status === "connected") {
    state = "Signed in.";
  } else if (status === "reconnect") {
    state =
      "The provider ended or refused the sign-in. Sign in again, or disconnect to call the server without signing in.";
  } else {
    state =
      "Not signed in. Bots call this server without signing in; sign in only if it asks for it.";
  }

  const start = () => {
    if (busy || locked) return;
    const client = clientId.trim();
    const clientText = api.clientIdProblem(client);
    if (clientText !== null) {
      setProblem({ field: "client", text: clientText });
      return;
    }
    const scopes = api.scopeText(scope);
    if (scopes === null) {
      setProblem({
        field: "scope",
        text: "Separate scopes with spaces; quotes and backslashes are not allowed.",
      });
      return;
    }
    setAgain(false);
    onStart(client, scopes);
  };

  const enter = (event: KeyboardEvent) => {
    if (event.key === "Enter") {
      event.preventDefault();
      start();
    }
  };

  const describe = (field: "client" | "scope", help: string) =>
    problem?.field === field ? (
      <span role="alert" className="text-destructive">
        {problem.text}
      </span>
    ) : (
      help
    );

  return (
    <div
      id={id}
      className="mx-3 mb-2 flex flex-col gap-2 rounded-lg bg-surface-sunken p-3"
    >
      <p role="status" className="text-sm wrap-break-word text-foreground">
        {state}
      </p>
      <p className="text-xs text-muted-foreground">
        {`One sign-in for every bot with access: ${shared}.`}
      </p>
      {waiting ? (
        <>
          {link === undefined ? null : (
            <>
              <a
                href={link.url}
                target="_blank"
                rel="noopener noreferrer"
                referrerPolicy="no-referrer"
                className={cn(
                  buttonVariants({ variant: "default", size: "sm" }),
                  "self-start",
                )}
              >
                <ExternalLink aria-hidden="true" className="size-4" />
                {`Continue to ${link.host}`}
              </a>
              <p className="text-xs text-muted-foreground">
                The provider's page opens in a new tab in this browser. When you
                finish there, this page updates by itself.
              </p>
            </>
          )}
          <div className="flex flex-wrap gap-2">
            <Button
              variant="outline"
              size="sm"
              disabled={busy || locked}
              onClick={onCancel}
            >
              Cancel sign-in
            </Button>
            {again ? null : (
              <Button
                variant="ghost"
                size="sm"
                disabled={busy || locked}
                onClick={() => {
                  setAgain(true);
                }}
              >
                Start again
              </Button>
            )}
          </div>
        </>
      ) : null}
      {showForm && unavailable !== null ? (
        <p className="text-sm wrap-break-word text-muted-foreground">
          {unavailable}
        </p>
      ) : null}
      {showForm && unavailable === null ? (
        <div className="flex flex-col gap-2">
          <p className="text-xs text-muted-foreground">
            Sign in with OAuth on the provider's page in a new tab. The engine
            keeps the sign-in; this browser never sees its tokens.
          </p>
          <div
            className="
              grid gap-x-3 gap-y-2
              lg:grid-cols-2
            "
          >
            <div className="flex min-w-0 flex-col gap-1">
              <label
                htmlFor={clientField}
                className="text-sm font-medium text-foreground"
              >
                Client ID (optional)
              </label>
              <Input
                id={clientField}
                aria-invalid={problem?.field === "client"}
                aria-describedby={`${clientField}-help`}
                value={clientId}
                autoComplete="off"
                autoCapitalize="none"
                autoCorrect="off"
                spellCheck={false}
                disabled={busy}
                onKeyDown={enter}
                onChange={(event) => {
                  setClientId(event.target.value);
                  setProblem(null);
                }}
              />
              <p
                id={`${clientField}-help`}
                className="text-xs text-muted-foreground"
              >
                {describe(
                  "client",
                  "Leave empty to register croffle with the provider by itself. Only public clients: no client secret.",
                )}
              </p>
            </div>
            <div className="flex min-w-0 flex-col gap-1">
              <label
                htmlFor={scopeField}
                className="text-sm font-medium text-foreground"
              >
                Scopes (optional)
              </label>
              <Input
                id={scopeField}
                aria-invalid={problem?.field === "scope"}
                aria-describedby={`${scopeField}-help`}
                value={scope}
                autoComplete="off"
                autoCapitalize="none"
                autoCorrect="off"
                spellCheck={false}
                disabled={busy}
                onKeyDown={enter}
                onChange={(event) => {
                  setScope(event.target.value);
                  setProblem(null);
                }}
              />
              <p
                id={`${scopeField}-help`}
                className="text-xs text-muted-foreground"
              >
                {describe(
                  "scope",
                  "Separated by spaces. Leave empty for what the server asks for.",
                )}
              </p>
            </div>
          </div>
          <div className="flex flex-col">
            <span className="text-sm font-medium text-foreground">
              Callback URL
            </span>
            <code className="text-xs break-all text-foreground">
              {oauth.redirectUri}
            </code>
            <p className="text-xs text-muted-foreground">
              With your own client ID, allow this callback URL at the provider.
            </p>
          </div>
          <div className="flex flex-wrap gap-2">
            <Button size="sm" disabled={busy || locked} onClick={start}>
              Start sign-in
            </Button>
            {again ? (
              <Button
                variant="outline"
                size="sm"
                onClick={() => {
                  setAgain(false);
                  setProblem(null);
                }}
              >
                Cancel
              </Button>
            ) : null}
          </div>
        </div>
      ) : null}
      {!waiting && !showForm ? (
        <div className="flex flex-wrap gap-2">
          <Button
            variant="outline"
            size="sm"
            disabled={locked}
            onClick={() => {
              setAgain(true);
            }}
          >
            Sign in again
          </Button>
          {view === "disconnect" ? null : (
            <Button
              variant="ghost"
              size="sm"
              disabled={locked}
              onClick={() => {
                onView("disconnect");
              }}
            >
              Disconnect
            </Button>
          )}
        </div>
      ) : null}
      {!waiting && showForm && status !== "none" && view !== "disconnect" ? (
        <div>
          <Button
            variant="ghost"
            size="sm"
            disabled={locked}
            onClick={() => {
              onView("disconnect");
            }}
          >
            Disconnect
          </Button>
        </div>
      ) : null}
      {view === "disconnect" ? (
        <Confirm
          question={`Disconnect ${name}? The engine forgets its sign-in, and every bot with access calls it without signing in.`}
          confirm="Disconnect"
          keep="Keep"
          destructive
          busy={busy || locked}
          onConfirm={onDisconnect}
          onKeep={() => {
            onView("signin");
          }}
        />
      ) : null}
    </div>
  );
}

/**
 * One server: its name and endpoint, and a sign-in that needs attention.
 * "Access for <name>" shows who may use it and opens its bots, where every
 * change saves at once; "Sign-in for <name>" opens its optional sign-in,
 * and "Remove <name>" asks first. Escape closes whatever the row opened.
 * The endpoint is cut to one line until the row is open.
 */
function ServerRow({
  server,
  access,
  saving,
  saved,
  bots,
  labels,
  view,
  locked,
  removing,
  failure,
  oauth,
  oauthFailed,
  signIn,
  link,
  signInBusy,
  signInLocked,
  onView,
  onAssign,
  onRemove,
  onReloadSignIn,
  onStart,
  onCancelSignIn,
  onDisconnect,
}: {
  readonly server: api.McpServer;
  /** Who may use it as shown: the saved access or the one being saved. */
  readonly access: api.Access;
  readonly saving: boolean;
  readonly saved: boolean;
  readonly bots: readonly Bot[];
  readonly labels: ReadonlyMap<number, string>;
  readonly view: View | null;
  /** Another request runs: no removal now. */
  readonly locked: boolean;
  readonly removing: boolean;
  readonly failure: string | null;
  /** Every server's sign-in, once loaded. */
  readonly oauth: api.OauthState | null;
  readonly oauthFailed: boolean;
  readonly signIn: api.OauthServer | undefined;
  readonly link: api.SignInLink | undefined;
  /** A sign-in request of this server runs. */
  readonly signInBusy: boolean;
  /** Any sign-in request runs. */
  readonly signInLocked: boolean;
  readonly onView: (view: View | null) => void;
  readonly onAssign: (access: api.Access) => void;
  readonly onRemove: () => void;
  readonly onReloadSignIn: () => void;
  readonly onStart: (clientId: string, scope: string) => void;
  readonly onCancelSignIn: () => void;
  readonly onDisconnect: () => void;
}) {
  const panelId = useId();
  const signInId = useId();
  const summaryId = useId();
  const stateId = useId();
  const problemId = useId();
  const accessButton = useRef<HTMLButtonElement>(null);
  const signInButton = useRef<HTMLButtonElement>(null);
  const removeButton = useRef<HTMLButtonElement>(null);
  /** The button that gets the focus if the next view removes its holder. */
  const refocus = useRef<HTMLButtonElement | null>(null);
  const { name } = server;
  const assigning = view === "access" || view === "all";
  const signingIn = view === "signin" || view === "disconnect";
  const { state, problem } = signInSummary(
    signIn,
    signIn?.pending === true || link !== undefined,
  );

  useLayoutEffect(() => {
    const button = refocus.current;
    refocus.current = null;
    if (button !== null && document.activeElement === document.body) {
      button.focus();
    }
  }, [view]);

  const show = (next: View | null, focus: HTMLButtonElement | null = null) => {
    refocus.current = focus;
    onView(next);
  };

  const close = () => {
    let opener = accessButton;
    if (signingIn) opener = signInButton;
    else if (view === "confirm") opener = removeButton;
    show(null, opener.current);
  };

  let status = "";
  if (saving) status = "Saving…";
  else if (saved) status = "Saved.";

  return (
    <div
      role="group"
      aria-label={`Server ${name}`}
      aria-busy={saving || removing}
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
        <span
          aria-hidden="true"
          className="
            flex h-8 w-8 shrink-0 items-center justify-center rounded-full
            bg-secondary text-muted-foreground
          "
        >
          <Server className="size-4" />
        </span>
        <div className="flex min-w-0 flex-1 flex-col">
          <span className="text-base font-medium wrap-break-word">{name}</span>
          <span
            title={view === null ? server.url : undefined}
            className={cn(
              "text-xs text-muted-foreground",
              view === null ? "truncate" : "break-all",
            )}
          >
            {server.url}
          </span>
          {removing ? (
            <span className="text-xs text-muted-foreground">Removing…</span>
          ) : problem === null ? null : (
            <span id={problemId} className="text-xs text-warning">
              {problem}
            </span>
          )}
        </div>
        {/* Below lg the two take their own line, under the name. */}
        <div
          className="
            flex min-w-0 items-center gap-1
            max-lg:order-last max-lg:basis-full
            sm:pl-10
            lg:shrink-0 lg:pl-0
          "
        >
          <Button
            ref={accessButton}
            variant="outline"
            size="sm"
            aria-label={`Access for ${name}`}
            aria-describedby={summaryId}
            aria-expanded={assigning}
            aria-controls={assigning ? panelId : undefined}
            onClick={() => {
              show(assigning ? null : "access");
            }}
          >
            <span id={summaryId}>
              {access === null ? (
                <>
                  All bots<span className="sr-only">, including new ones</span>
                </>
              ) : (
                summary(access, bots)
              )}
            </span>
            <ChevronDown
              aria-hidden="true"
              className={cn(
                `
                  size-4 shrink-0 text-muted-foreground transition-transform
                  duration-150 ease-standard
                `,
                assigning && "rotate-180",
              )}
            />
          </Button>
          <Button
            ref={signInButton}
            variant={signingIn ? "secondary" : "ghost"}
            size="sm"
            aria-label={`Sign-in for ${name}`}
            aria-describedby={
              state !== null
                ? stateId
                : problem !== null && !removing
                  ? problemId
                  : undefined
            }
            aria-expanded={signingIn}
            aria-controls={signingIn ? signInId : undefined}
            className="lg:min-w-24"
            onClick={() => {
              show(signingIn ? null : "signin");
            }}
          >
            {state === "Signed in" ? (
              <span
                aria-hidden="true"
                className="h-2 w-2 shrink-0 rounded-full bg-success"
              />
            ) : null}
            <span id={stateId}>{state ?? "Sign-in"}</span>
          </Button>
        </div>
        <Button
          ref={removeButton}
          variant="ghost"
          size="icon"
          aria-label={`Remove ${name}`}
          disabled={locked}
          onClick={() => {
            show("confirm");
          }}
        >
          <Trash2 aria-hidden="true" className="size-4" />
        </Button>
      </div>
      {assigning ? (
        <div
          id={panelId}
          className="
            mx-3 mb-2 flex flex-col gap-2 rounded-lg bg-surface-sunken p-3
          "
        >
          <AccessFields
            selectLabel={`Access for ${name}`}
            listLabel={`Bots for ${name}`}
            access={access}
            bots={bots}
            labels={labels}
            disabled={view === "all"}
            onChoice={(choice) => {
              if (choice === "all") {
                show("all");
              } else if (access === null) {
                onAssign([]);
              }
            }}
            onToggle={(id, checked) => {
              onAssign(toggled(access ?? [], bots, id, checked));
            }}
          />
          {view === "all" ? (
            <Confirm
              question={`Let every bot, including bots created later, call ${name}'s tools?`}
              confirm="Allow all bots"
              keep="Cancel"
              destructive={false}
              busy={false}
              onConfirm={() => {
                show("access", accessButton.current);
                onAssign(null);
              }}
              onKeep={() => {
                show("access", accessButton.current);
              }}
            />
          ) : null}
          <p
            role="status"
            className="
              text-xs text-muted-foreground
              empty:-mt-2
            "
          >
            {status}
          </p>
        </div>
      ) : null}
      {signingIn ? (
        <SignInPanel
          id={signInId}
          name={name}
          shared={summary(access, bots)}
          oauth={oauth}
          loadFailed={oauthFailed}
          entry={signIn}
          link={link}
          busy={signInBusy}
          locked={signInLocked}
          view={view}
          onView={(next) => {
            show(next, next === "signin" ? signInButton.current : null);
          }}
          onReload={onReloadSignIn}
          onStart={onStart}
          onCancel={onCancelSignIn}
          onDisconnect={() => {
            refocus.current = signInButton.current;
            onDisconnect();
          }}
        />
      ) : null}
      {view === "confirm" ? (
        <div className="mx-3 mb-2 rounded-lg bg-surface-sunken p-3">
          <Confirm
            question={`Remove ${name}? Bots can no longer call its tools.`}
            confirm="Remove server"
            keep="Keep"
            destructive
            busy={locked}
            onConfirm={onRemove}
            onKeep={close}
          />
        </div>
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
 * Settings → MCP servers: remote Streamable HTTP servers whose tools the
 * bots given access may call through the agent's `/mcp` tool. A server is
 * added in a dialog, which stays open while the engine registers it, for the
 * chosen bots only; access changes save at once (one request at a time, the
 * newest choice last), removal asks first. A server may be
 * signed in to with OAuth, one sign-in shared by its bots; a sign-in started
 * here is checked every `POLL_MS` until it ends. Reloads when any device
 * changes the servers or a sign-in (`revision`); the servers only once no
 * change of this page runs or waits, so a choice never shows its old value
 * in between.
 */
export function McpPage({
  engineKey,
  bots,
  revision,
  botId,
}: {
  readonly engineKey: string;
  /** The engine's live bot roster. */
  readonly bots: readonly Bot[];
  /** Cursor of the newest `mcp` setting change seen; a change reloads. */
  readonly revision: bigint;
  /** The bot the chat shows, checked first for a new server. */
  readonly botId: number | undefined;
}) {
  const limitId = useId();
  const addButton = useRef<HTMLButtonElement>(null);
  /** The newest load that may replace the list; older answers drop. */
  const latest = useRef(0);
  /** The newest load is not answered yet. */
  const loading = useRef(false);
  /** A change runs: set at once, so a second one cannot slip through. */
  const working = useRef(false);
  /** A load was put off or overtaken by a change; it runs after the last. */
  const owed = useRef(false);
  /** Loads put off until the changes were done; each one loads again. */
  const [reloads, setReloads] = useState(0);
  /** Access choices not yet saved, by server; the newest one wins. */
  const unsaved = useRef(new Map<string, api.Access>());
  const [servers, setServers] = useState<readonly api.McpServer[] | null>(null);
  const [loadFailed, setLoadFailed] = useState(false);
  const [adding, setAdding] = useState(false);
  const [open, setOpen] = useState<{ id: string; view: View } | null>(null);
  const [pending, setPending] = useState<{ id: string; step: Step } | null>(
    null,
  );
  const [edits, setEdits] = useState<ReadonlyMap<string, api.Access>>(
    () => new Map(),
  );
  const [savedId, setSavedId] = useState<string | null>(null);
  const [failure, setFailure] = useState<{ id: string; text: string } | null>(
    null,
  );
  const [note, setNote] = useState<string | null>(null);
  /** The newest sign-in load that may replace the sign-ins; older drop. */
  const oauthLatest = useRef(0);
  /** A sign-in request runs: set at once, so a second one cannot slip through. */
  const oauthWorking = useRef(false);
  const [oauth, setOauth] = useState<api.OauthState | null>(null);
  const [oauthFailed, setOauthFailed] = useState(false);
  /** Settled sign-in loads; each one may schedule the next check. */
  const [oauthLoads, setOauthLoads] = useState(0);
  const [signInPending, setSignInPending] = useState<{
    id: string;
    step: SignInStep;
  } | null>(null);
  /**
   * The provider's pages of the sign-ins this page started, by server, kept
   * only while the engine reports them running and never stored elsewhere.
   */
  const [links, setLinks] = useState<ReadonlyMap<string, api.SignInLink>>(
    () => new Map(),
  );

  const labels = useMemo(() => botLabels(bots), [bots]);

  /** Loads the list, after the changes that run or wait. */
  const load = useCallback(() => {
    if (working.current) {
      owed.current = true;
      return;
    }
    latest.current += 1;
    loading.current = true;
    const ticket = latest.current;
    api.getServers(engineKey).then(
      (list) => {
        if (ticket !== latest.current) return;
        loading.current = false;
        setServers(list);
        setLoadFailed(false);
      },
      () => {
        if (ticket !== latest.current) return;
        loading.current = false;
        setLoadFailed(true);
      },
    );
  }, [engineKey]);

  const loadOauth = useCallback(() => {
    oauthLatest.current += 1;
    const ticket = oauthLatest.current;
    api
      .getSignIns(engineKey)
      .then(
        (state) => {
          if (ticket !== oauthLatest.current) return;
          setOauth(state);
          setOauthFailed(false);
          // A sign-in that no longer runs has no page to continue to.
          setLinks((current) => {
            const kept = new Map(
              [...current].filter(
                ([serverId]) => state.servers.get(serverId)?.pending === true,
              ),
            );
            return kept.size === current.size ? current : kept;
          });
        },
        () => {
          if (ticket === oauthLatest.current) setOauthFailed(true);
        },
      )
      .finally(() => {
        setOauthLoads((count) => count + 1);
      });
  }, [engineKey]);

  useEffect(() => {
    load();
  }, [load, revision, reloads]);

  useEffect(() => {
    loadOauth();
  }, [loadOauth, revision]);

  // A sign-in started here ends in another tab: check until it does.
  const signingIn =
    links.size > 0 ||
    (oauth !== null &&
      [...oauth.servers.values()].some((entry) => entry.pending));
  useEffect(() => {
    if (!signingIn) return undefined;
    const timer = setTimeout(loadOauth, POLL_MS);
    return () => {
      clearTimeout(timer);
    };
  }, [signingIn, oauthLoads, loadOauth]);

  /** Runs one sign-in request of a server, then reloads the sign-ins. */
  const runSignIn = <T,>(
    server: api.McpServer,
    step: SignInStep,
    task: () => Promise<T>,
    done: (value: T) => void,
  ) => {
    if (oauthWorking.current) return;
    oauthWorking.current = true;
    setSignInPending({ id: server.id, step });
    setFailure((current) => (current?.id === server.id ? null : current));
    setNote(null);
    task().then(
      (value) => {
        oauthWorking.current = false;
        setSignInPending(null);
        done(value);
        loadOauth();
      },
      (error: unknown) => {
        oauthWorking.current = false;
        setSignInPending(null);
        setFailure({ id: server.id, text: signInFailureText(step, error) });
        loadOauth();
      },
    );
  };

  const forgetLink = (serverId: string) => {
    setLinks((current) => {
      if (!current.has(serverId)) return current;
      const kept = new Map(current);
      kept.delete(serverId);
      return kept;
    });
  };

  /** Shows what an answered request did to a sign-in before it reloads. */
  const patchSignIn = (serverId: string, change: Partial<api.OauthServer>) => {
    setOauth((current) => {
      const entry = current?.servers.get(serverId);
      if (current === null || entry === undefined) return current;
      return {
        ...current,
        servers: new Map(current.servers).set(serverId, {
          ...entry,
          ...change,
        }),
      };
    });
  };

  const startSignIn = (
    server: api.McpServer,
    clientId: string,
    scope: string,
  ) => {
    runSignIn(
      server,
      "start",
      () => api.startSignIn(engineKey, server.id, clientId, scope),
      (link) => {
        setLinks((current) => new Map(current).set(server.id, link));
        setNote(`Continue to ${link.host} to sign in to ${server.name}.`);
      },
    );
  };

  const cancelSignIn = (server: api.McpServer) => {
    runSignIn(
      server,
      "cancel",
      () => api.cancelSignIn(engineKey, server.id),
      () => {
        forgetLink(server.id);
        // Only the attempt ends; a sign-in that worked before still does.
        patchSignIn(server.id, { pending: false, outcome: null });
        setNote(`Canceled the sign-in to ${server.name}.`);
      },
    );
  };

  const disconnect = (server: api.McpServer) => {
    runSignIn(
      server,
      "disconnect",
      () => api.disconnectSignIn(engineKey, server.id),
      () => {
        forgetLink(server.id);
        patchSignIn(server.id, {
          status: "none",
          pending: false,
          outcome: null,
        });
        setOpen((current) =>
          current?.id === server.id
            ? { id: server.id, view: "signin" }
            : current,
        );
        setNote(`Disconnected ${server.name}.`);
      },
    );
  };

  /** Marks a change as running; an unanswered load may miss it. */
  const begin = (id: string, step: Step) => {
    working.current = true;
    latest.current += 1;
    if (loading.current) {
      loading.current = false;
      owed.current = true;
    }
    setPending({ id, step });
  };

  /** Ends a change: sends the next choice, or loads what was put off. */
  const end = () => {
    working.current = false;
    setPending(null);
    if (unsaved.current.size > 0) {
      flush();
    } else if (owed.current) {
      owed.current = false;
      setReloads((count) => count + 1);
    }
  };

  /** Sends the oldest unsaved access choice, if no request runs. */
  const flush = () => {
    if (working.current) return;
    const next = unsaved.current.entries().next();
    if (next.done === true) return;
    const [serverId, access] = next.value;
    begin(serverId, "assign");
    api.assignServer(engineKey, serverId, access).then(
      (list) => {
        // A newer choice of the same server is sent next; this one is done.
        if (unsaved.current.get(serverId) === access) {
          unsaved.current.delete(serverId);
          setSavedId(serverId);
          setFailure((current) => (current?.id === serverId ? null : current));
        }
        setServers(list);
        setLoadFailed(false);
        setEdits(new Map(unsaved.current));
        end();
      },
      (error: unknown) => {
        // A newer choice of the same server is still sent.
        if (unsaved.current.get(serverId) === access) {
          unsaved.current.delete(serverId);
        }
        setFailure({ id: serverId, text: failureText("assign", error) });
        setEdits(new Map(unsaved.current));
        if (error instanceof api.RequestError && error.code === "invalid") {
          owed.current = true;
        }
        end();
      },
    );
  };

  const assign = (server: api.McpServer, access: api.Access) => {
    unsaved.current.set(server.id, access);
    setEdits(new Map(unsaved.current));
    setSavedId(null);
    setNote(null);
    setFailure((current) => (current?.id === server.id ? null : current));
    flush();
  };

  /** Runs one registration or removal; the list it answers replaces ours. */
  const run = (
    target: string,
    step: Exclude<Step, "assign">,
    task: () => Promise<api.McpServer[]>,
    done: () => void,
  ) => {
    if (working.current) return;
    begin(target, step);
    setFailure(null);
    setNote(null);
    setSavedId(null);
    task().then(
      (list) => {
        setServers(list);
        setLoadFailed(false);
        done();
        end();
      },
      (error: unknown) => {
        setFailure({ id: target, text: failureText(step, error) });
        end();
      },
    );
  };

  const add = (name: string, url: string, access: api.Access) => {
    run(
      "",
      "add",
      () => api.addServer(engineKey, name, url, access),
      () => {
        setAdding(false);
        setNote(`Added ${name}.`);
      },
    );
  };

  const remove = (server: api.McpServer) => {
    run(
      server.id,
      "remove",
      () => api.removeServer(engineKey, server.id),
      () => {
        unsaved.current.delete(server.id);
        setEdits(new Map(unsaved.current));
        forgetLink(server.id);
        setOpen(null);
        setNote(`Removed ${server.name}.`);
        addButton.current?.focus();
        loadOauth();
      },
    );
  };

  const busy = pending !== null;
  const full = servers !== null && servers.length >= api.MAX_SERVERS;

  return (
    <SettingsPage
      title="MCP servers"
      description="Choose which bots can use each server’s tools."
      action={
        <Dialog
          open={adding}
          onOpenChange={(next) => {
            // No form opens at the limit, and a registration that runs keeps
            // its form until it is answered.
            if (next ? full : pending?.step === "add") return;
            setAdding(next);
            setFailure((current) => (current?.id === "" ? null : current));
          }}
        >
          <DialogTrigger asChild>
            <Button
              ref={addButton}
              variant="secondary"
              size="sm"
              disabled={servers === null}
              // At the limit it stays focusable: the focus returns here after
              // the last server is added, and it says why it is unavailable.
              aria-disabled={full ? true : undefined}
              aria-describedby={full ? limitId : undefined}
              className="
                aria-disabled:cursor-not-allowed aria-disabled:opacity-50
                aria-disabled:hover:bg-secondary
                aria-disabled:hover:text-secondary-foreground
                aria-disabled:active:bg-secondary
                aria-disabled:active:text-secondary-foreground
              "
            >
              <Plus aria-hidden="true" className="size-4" />
              Add server
            </Button>
          </DialogTrigger>
          {adding && servers !== null ? (
            <AddServer
              bots={bots}
              labels={labels}
              botId={botId}
              servers={servers}
              busy={busy}
              failure={failure?.id === "" ? failure.text : null}
              onAdd={add}
            />
          ) : null}
        </Dialog>
      }
    >
      <Announcer note={note} />
      <SettingsSection
        id={MCP_TARGET}
        busy={servers === null && !loadFailed}
        description={
          <>
            {`Tool calls follow each bot's "Commands and files" approval; listing tools needs none. `}
            <span id={limitId}>
              {full
                ? `All ${String(api.MAX_SERVERS)} servers are in use. Remove one to add another.`
                : `Up to ${String(api.MAX_SERVERS)} servers.`}
            </span>
          </>
        }
      >
        <SettingsGroup>
          {servers === null ? (
            <p className="px-3 py-2 text-sm text-muted-foreground">
              {loadFailed
                ? "Could not load the MCP servers."
                : "Loading the MCP servers…"}
            </p>
          ) : servers.length === 0 ? (
            <div className="flex flex-col gap-1 px-3 py-2">
              <p className="text-base font-medium text-foreground">
                No MCP servers yet.
              </p>
              <p className="text-sm text-muted-foreground">
                Add a server to give the bots you choose its tools.
              </p>
            </div>
          ) : (
            <ul aria-label="Servers" className="flex flex-col">
              {servers.map((server) => (
                <li key={server.id}>
                  <ServerRow
                    server={server}
                    access={
                      edits.has(server.id)
                        ? (edits.get(server.id) ?? null)
                        : server.botIds
                    }
                    saving={edits.has(server.id)}
                    saved={savedId === server.id}
                    bots={bots}
                    labels={labels}
                    view={open?.id === server.id ? open.view : null}
                    locked={busy}
                    removing={
                      pending?.id === server.id && pending.step === "remove"
                    }
                    failure={failure?.id === server.id ? failure.text : null}
                    oauth={oauth}
                    oauthFailed={oauthFailed}
                    signIn={oauth?.servers.get(server.id)}
                    link={links.get(server.id)}
                    signInBusy={signInPending?.id === server.id}
                    signInLocked={signInPending !== null}
                    onView={(view) => {
                      setOpen(view === null ? null : { id: server.id, view });
                    }}
                    onAssign={(access) => {
                      assign(server, access);
                    }}
                    onRemove={() => {
                      remove(server);
                    }}
                    onReloadSignIn={loadOauth}
                    onStart={(clientId, scope) => {
                      startSignIn(server, clientId, scope);
                    }}
                    onCancelSignIn={() => {
                      cancelSignIn(server);
                    }}
                    onDisconnect={() => {
                      disconnect(server);
                    }}
                  />
                </li>
              ))}
            </ul>
          )}
        </SettingsGroup>
        {loadFailed ? (
          <Problem onRetry={load}>
            {servers === null
              ? "Check the connection to the engine."
              : "Could not refresh the MCP servers. Showing the last loaded ones."}
          </Problem>
        ) : null}
      </SettingsSection>
    </SettingsPage>
  );
}

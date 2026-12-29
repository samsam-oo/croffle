import { isTauri } from "@tauri-apps/api/core";
import { ChevronDown, ExternalLink, Plus, Trash2 } from "lucide-react";
import {
  useCallback,
  useEffect,
  useId,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type KeyboardEvent,
  type Ref,
  type RefObject,
} from "react";

import {
  Button,
  buttonVariants,
  cn,
  Dialog,
  DialogExit,
  DialogTrigger,
  Input,
  SettingsGroup,
  SettingsSection,
} from "../../ui";
import type { Bot, NodeInfo } from "../connection";
import { botLabels, displayLabels } from "../labels";
import { nodeLabel } from "../screen/nodeLabel";
import { ConnectionDialog } from "./ConnectionDialog";
import {
  ConnectionActions,
  ConnectionRow,
  ConnectionSections,
} from "./ConnectionRow";
import { useSettingsSheet } from "./detailRoute";
import { HttpNote } from "./HttpNote";
import { LoadingRows } from "./LoadingRows";
import * as api from "./mcp";
import { MISSING_NODE, nodeTrouble, shellTrouble } from "./mcpNodes";
import {
  AccessFields,
  AddServer,
  EditServer,
  NO_SERVER_DRAFT,
  rebased,
} from "./McpServerForm";
import { nativeMcp } from "./nativeMcp";
import { Problem } from "./Problem";

/** The search target and detail route for MCP servers. */
export const MCP_TARGET = "mcp";

/** A request of the page; `add` belongs to the new-server dialog. */
type Step = "add" | "assign" | "update" | "remove";

/** A sign-in request of one server. */
type SignInStep = "start" | "cancel" | "disconnect";

/** What the address opens of a server. */
type Detail = "access" | "signin" | "edit";

/**
 * A question in a server's dialog that waits for an answer, never in the
 * address: about the removal (below what is open), or about disconnecting (in
 * the sign-in).
 */
type Question = "remove" | "disconnect";

/** What is typed for a sign-in, kept while the sign-in is open. */
interface SignInDraft {
  readonly clientId: string;
  readonly scope: string;
  /** The form was asked for again while a sign-in works or runs. */
  readonly again: boolean;
  /** The optional fields show. */
  readonly advanced: boolean;
}

const NO_DRAFT: SignInDraft = {
  clientId: "",
  scope: "",
  again: false,
  advanced: false,
};

/** How often a sign-in started on this device is checked while it runs. */
export const POLL_MS = 2000;

/**
 * Where the provider sends the browser back when the app signs in itself, as
 * shown: the app takes a free port each time, which providers must allow
 * (RFC 8252 section 7.3).
 */
const APP_CALLBACK = "http://127.0.0.1:<port>/api/mcp/oauth/callback";

const ENDPOINT_REFUSED =
  "Use a public https:// URL, or one in the engine's CROFFLE_MCP_ENDPOINTS.";

function failureText(step: Step, error: unknown): string {
  switch (error instanceof api.RequestError ? error.code : "") {
    case "conflict":
      return step === "add" || step === "update"
        ? "Another server already has this name."
        : "Something changed first. Try again.";
    case "limited":
      return step === "add"
        ? `The engine already has ${String(api.MAX_SERVERS)} MCP servers. Remove one first.`
        : "Too many requests. Wait a moment and try again.";
    case "invalid":
      return step === "add"
        ? ENDPOINT_REFUSED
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
        case "update":
          return "Could not save the server. Try again.";
        case "remove":
          return "Could not remove the server. Try again.";
      }
  }
}

/**
 * Why a server that a node should call, or run with a `command`, was not
 * added or changed.
 */
function nodeFailureText(
  step: "add" | "update",
  error: unknown,
  command: boolean,
): string {
  switch (error instanceof api.RequestError ? error.code : "") {
    case "forbidden":
      return command
        ? "This node needs both MCP and Shell for a command. Allow them in Nodes."
        : "MCP is not allowed on this node. Allow it in Nodes.";
    case "invalid":
      return command
        ? "The engine refused this command. Leave out passwords, tokens, and keys."
        : "The engine refused this server. Check that the node is still paired.";
    default:
      return failureText(step, error);
  }
}

function signInFailureText(step: SignInStep, error: unknown): string {
  switch (error instanceof api.RequestError ? error.code : "") {
    case "open_failed":
      return "This app could not open your web browser. Try again.";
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
  // The provider returns to the app, not to the address of this page.
  if (nativeMcp()) return null;
  if (oauth.redirectUri === null) {
    return "Signing in needs this app opened over https://, or over http:// on this computer (localhost), so the provider can return to it.";
  }
  if (isTauri()) {
    return "This app window cannot open the provider's page. Open croffle in a web browser to sign in.";
  }
  return null;
}

/**
 * A server's sign-in in its row: `state` while one runs or works, `problem`
 * when it needs attention.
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
function summary(access: api.Access, bots: readonly Bot[]): string {
  return botCount(
    access === null
      ? null
      : bots.filter((bot) => access.includes(bot.id)).length,
  );
}

/** `summary` for a known number of bots; null for every bot. */
export function botCount(count: number | null): string {
  if (count === null) {
    return "All bots, including new ones";
  }
  if (count === 0) {
    return "No bots";
  }
  return count === 1 ? "1 bot" : `${String(count)} bots`;
}

/** Who a server's sign-in acts for. */
function sharedText(access: api.Access, bots: readonly Bot[]): string {
  if (access === null) {
    return "All bots, including new ones, share this account.";
  }
  const users = summary(access, bots);
  return users === "No bots"
    ? "No bots can use this server yet."
    : `Shared with ${users}.`;
}

/** The state of a sign-in in its dialog, with what to do about it. */
function signInState(
  entry: api.OauthServer | undefined,
  waiting: boolean,
  link: api.SignInLink | undefined,
): string {
  if (waiting) {
    if (nativeMcp()) {
      return "Finish signing in in your web browser. Keep this app open.";
    }
    return link === undefined
      ? "Waiting for the sign-in to finish. If its page is gone, start again."
      : "Finish signing in on the provider's page. This updates by itself.";
  }
  const connected = entry?.status === "connected";
  if (entry?.outcome === "failed") {
    return connected
      ? "Sign-in did not finish. The previous sign-in is still used."
      : "Sign-in did not finish. Try again.";
  }
  if (connected) return "Signed in.";
  return entry?.status === "reconnect"
    ? "Sign-in expired. Sign in again to reconnect."
    : "Sign in if this server requires an account.";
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
 * For the root of a row: scrolls it into view when `open` becomes true and
 * the user is not in it, such as when a link or Back opened its details.
 */
export function useReveal(open: boolean) {
  const row = useRef<HTMLDivElement>(null);
  useEffect(() => {
    const element = row.current;
    if (
      open &&
      element !== null &&
      !element.contains(document.activeElement) &&
      typeof element.scrollIntoView === "function"
    ) {
      element.scrollIntoView({ block: "nearest" });
    }
  }, [open]);
  return row;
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
 * Shows who may use `name` and opens its bots, the element `panelId`. The
 * accessible name starts with the text shown.
 */
export function AccessButton({
  ref,
  name,
  access,
  bots,
  open,
  panelId,
  onClick,
}: {
  readonly ref: Ref<HTMLButtonElement>;
  readonly name: string;
  readonly access: api.Access;
  readonly bots: readonly Bot[];
  readonly open: boolean;
  readonly panelId: string;
  readonly onClick: () => void;
}) {
  const users = summary(access, bots);
  return (
    <Button
      ref={ref}
      variant="outline"
      size="sm"
      aria-label={`${users}, Access for ${name}`}
      aria-expanded={open}
      aria-controls={open ? panelId : undefined}
      onClick={onClick}
    >
      {access === null ? "All bots" : users}
      <ChevronDown
        aria-hidden="true"
        className={cn(
          `
            size-4 shrink-0 text-muted-foreground transition-transform
            duration-150 ease-standard
          `,
          open && "rotate-180",
        )}
      />
    </Button>
  );
}

/**
 * A server's optional OAuth sign-in, shared by every bot with access: its
 * state, the provider's page as a link to a new tab once started, and cancel,
 * start again, sign in again, and disconnect (asked first). An app that signs
 * in itself opens that page in the system's browser instead. The provider's
 * page address is never shown as text, and nothing is kept in the browser
 * beyond this page. Under Advanced are a public client ID, scopes, the
 * callback URL to register, and how it works; it opens by itself when a field
 * is wrong, and typed values show while it is closed.
 */
function SignInPanel({
  name,
  shared,
  draft,
  onDraft,
  oauth,
  loadFailed,
  entry,
  link,
  busy,
  locked,
  asking,
  disconnectButton,
  onAsk,
  onKeep,
  onReload,
  onStart,
  onCancel,
  onDisconnect,
}: {
  readonly name: string;
  /** Says which bots use the sign-in. */
  readonly shared: string;
  readonly draft: SignInDraft;
  readonly onDraft: (change: Partial<SignInDraft>) => void;
  readonly oauth: api.OauthState | null;
  readonly loadFailed: boolean;
  readonly entry: api.OauthServer | undefined;
  /** The provider's page of the sign-in this page started, while it runs. */
  readonly link: api.SignInLink | undefined;
  /** A sign-in request of this server runs. */
  readonly busy: boolean;
  /** Another sign-in request runs. */
  readonly locked: boolean;
  /** Whether to disconnect is being asked. */
  readonly asking: boolean;
  /** The button that asks whether to disconnect. */
  readonly disconnectButton: Ref<HTMLButtonElement>;
  readonly onAsk: () => void;
  /** Takes the question back. */
  readonly onKeep: () => void;
  readonly onReload: () => void;
  readonly onStart: (clientId: string, scope: string) => void;
  readonly onCancel: () => void;
  readonly onDisconnect: () => void;
}) {
  const clientField = useId();
  const scopeField = useId();
  const advancedId = useId();
  const clientInput = useRef<HTMLInputElement>(null);
  const scopeInput = useRef<HTMLInputElement>(null);
  const { clientId, scope, again, advanced } = draft;
  const [problem, setProblem] = useState<{
    field: "client" | "scope";
    text: string;
  } | null>(null);

  // The wrong field may just have been revealed below the start.
  useEffect(() => {
    if (problem === null) return;
    (problem.field === "client" ? clientInput : scopeInput).current?.focus();
  }, [problem]);

  if (oauth === null) {
    return (
      <div className="flex flex-col gap-2">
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
  const native = nativeMcp();
  const unavailable = unavailableText(oauth);
  const showForm = again || (!waiting && status !== "connected");

  const start = () => {
    if (busy || locked) return;
    const client = clientId.trim();
    const clientText = api.clientIdProblem(client);
    if (clientText !== null) {
      onDraft({ advanced: true });
      setProblem({ field: "client", text: clientText });
      return;
    }
    const scopes = api.scopeText(scope);
    if (scopes === null) {
      onDraft({ advanced: true });
      setProblem({
        field: "scope",
        text: "Separate scopes with spaces; quotes and backslashes are not allowed.",
      });
      return;
    }
    onDraft({ again: false });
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

  const options = (
    <>
      <p className="text-xs text-muted-foreground">
        {native
          ? "Sign in with OAuth on the provider's page, which opens in your web browser and then returns to this app on this device. The engine keeps the sign-in; this app never sees its tokens."
          : "Sign in with OAuth on the provider's page in a new tab. The engine keeps the sign-in; this browser never sees its tokens."}
      </p>
      <div className="flex flex-col gap-2">
        <div className="flex min-w-0 flex-col gap-1">
          <label
            htmlFor={clientField}
            className="text-sm font-medium text-foreground"
          >
            Client ID (optional)
          </label>
          <Input
            ref={clientInput}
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
              onDraft({ clientId: event.target.value });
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
            ref={scopeInput}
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
              onDraft({ scope: event.target.value });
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
          {native ? APP_CALLBACK : oauth.redirectUri}
        </code>
        <p className="text-xs text-muted-foreground">
          {native
            ? "The app picks a new <port> for every sign-in. With your own client ID, the provider must allow this callback URL with any port."
            : "With your own client ID, allow this callback URL at the provider."}
        </p>
      </div>
    </>
  );

  return (
    <div className="flex flex-col gap-2">
      <p role="status" className="text-sm wrap-break-word text-foreground">
        {signInState(entry, waiting, link)}
      </p>
      <p className="text-xs text-muted-foreground">{shared}</p>
      {waiting ? (
        <>
          {link === undefined ? null : (
            <a
              href={link.url}
              target="_blank"
              rel="noopener noreferrer"
              referrerPolicy="no-referrer"
              className={cn(
                buttonVariants(),
                // A long host wraps in full: it says where this leads.
                "min-w-0 py-2 text-center wrap-anywhere whitespace-normal",
              )}
            >
              <ExternalLink aria-hidden="true" className="size-4 shrink-0" />
              <span className="min-w-0">{`Continue to ${link.host}`}</span>
            </a>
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
                  onDraft({ again: true });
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
          {native ? <HttpNote /> : null}
          <div className="flex flex-wrap gap-2">
            <Button
              disabled={busy || locked}
              onClick={start}
              className="flex-1"
            >
              Start sign-in
            </Button>
            {again ? (
              <Button
                variant="outline"
                onClick={() => {
                  onDraft({ again: false });
                  setProblem(null);
                }}
              >
                Cancel
              </Button>
            ) : null}
          </div>
          <Button
            variant="ghost"
            size="sm"
            aria-expanded={advanced}
            aria-controls={advanced ? advancedId : undefined}
            onClick={() => {
              onDraft({ advanced: !advanced });
            }}
            className="self-start"
          >
            Advanced
            <ChevronDown
              aria-hidden="true"
              className={cn(
                `
                  size-4 shrink-0 transition-transform duration-150
                  ease-standard
                `,
                advanced && "rotate-180",
              )}
            />
          </Button>
          {advanced ? (
            <div id={advancedId} className="flex flex-col gap-2">
              {options}
            </div>
          ) : (
            <>
              {/* What a start would send is never out of sight. */}
              {clientId.trim() === "" ? null : (
                <p className="text-xs break-all text-muted-foreground">
                  {`Client ID: ${clientId.trim()}`}
                </p>
              )}
              {scope.trim() === "" ? null : (
                <p className="text-xs break-all text-muted-foreground">
                  {`Scopes: ${scope.trim()}`}
                </p>
              )}
            </>
          )}
        </div>
      ) : null}
      {!waiting && !showForm ? (
        <div className="flex flex-wrap gap-2">
          <Button
            variant="outline"
            size="sm"
            disabled={locked}
            onClick={() => {
              onDraft({ again: true });
            }}
          >
            Sign in again
          </Button>
          {asking ? null : (
            <Button
              ref={disconnectButton}
              variant="ghost"
              size="sm"
              disabled={locked}
              onClick={onAsk}
            >
              Disconnect
            </Button>
          )}
        </div>
      ) : null}
      {!waiting && showForm && status !== "none" && !asking ? (
        <div>
          <Button
            ref={disconnectButton}
            variant="ghost"
            size="sm"
            disabled={locked}
            onClick={onAsk}
          >
            Disconnect
          </Button>
        </div>
      ) : null}
      {asking ? (
        <Confirm
          question={`Disconnect ${name}? The engine forgets its sign-in, and every bot with access calls it without signing in.`}
          confirm="Disconnect"
          keep="Keep"
          destructive
          busy={busy || locked}
          onConfirm={onDisconnect}
          onKeep={onKeep}
        />
      ) : null}
    </div>
  );
}

/**
 * One server: a single button that says what it is, who may use it, and its
 * state, and opens a dialog with the rest. The dialog names who calls the
 * server and its endpoint or command in full, and has a section each for its
 * bots, where every change saves at once, its optional sign-in, which a server
 * called by a node never has, and its name and how it is reached, saved with a
 * button. The removal is in the dialog's menu and is
 * asked at its end, so what is open above it stays. Escape takes back a
 * question before it closes the dialog. A failure also shows under the
 * button, for a dialog closed before the answer.
 */
function ServerRow({
  addButton,
  server,
  servers,
  nodes,
  caller,
  trouble,
  access,
  saving,
  updating,
  saved,
  bots,
  labels,
  detail,
  question,
  locked,
  removing,
  failure,
  oauth,
  oauthFailed,
  signIn,
  link,
  signInBusy,
  signInLocked,
  onShow,
  onAsk,
  onClose,
  onAssign,
  onUpdate,
  onRemove,
  onReloadSignIn,
  onStart,
  onCancelSignIn,
  onDisconnect,
}: {
  /** Gets the focus when the dialog closes because the server is gone. */
  readonly addButton: RefObject<HTMLButtonElement | null>;
  readonly server: api.McpServer;
  readonly servers: readonly api.McpServer[];
  readonly nodes: readonly NodeInfo[];
  /** What the engine or node that calls it is called. */
  readonly caller: string;
  /** Why its node cannot call it now, or null. */
  readonly trouble: string | null;
  /** Who may use it as shown: the saved access or the one being saved. */
  readonly access: api.Access;
  readonly saving: boolean;
  /** Its name, target, and caller are being saved. */
  readonly updating: boolean;
  /** What was saved last, if that was of this server. */
  readonly saved: Step | null;
  readonly bots: readonly Bot[];
  readonly labels: ReadonlyMap<number, string>;
  /** The section its dialog shows, or null while that is closed. */
  readonly detail: Detail | null;
  /** What its dialog asks. */
  readonly question: Question | null;
  /** Another request runs: no removal and no save now. */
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
  /** Opens the dialog, or another section of it. */
  readonly onShow: (detail: Detail) => void;
  /** Asks a question, or takes it back with null. */
  readonly onAsk: (question: Question | null) => void;
  /** Closes the dialog, with any question in it. */
  readonly onClose: () => void;
  readonly onAssign: (access: api.Access) => void;
  /** Saves the server as entered; `done` runs once the engine did. */
  readonly onUpdate: (
    name: string,
    target: api.Target,
    nodeId: number | undefined,
    done: () => void,
  ) => void;
  readonly onRemove: () => void;
  readonly onReloadSignIn: () => void;
  readonly onStart: (clientId: string, scope: string) => void;
  readonly onCancelSignIn: () => void;
  readonly onDisconnect: () => void;
}) {
  /** The menu that offers the removal. */
  const menuButton = useRef<HTMLButtonElement>(null);
  const disconnectButton = useRef<HTMLButtonElement>(null);
  const sections = useRef<HTMLDivElement>(null);
  /** The question that is answered or taken back next, for the focus. */
  const answering = useRef<Question | null>(null);
  /** Where the focus goes when the dialog closes. */
  const returnFocus = useRef<HTMLElement | null>(null);
  const [draft, setDraft] = useState(NO_DRAFT);
  const [edited, setEdited] = useState(NO_SERVER_DRAFT);
  const [lastServer, setLastServer] = useState(server);
  const wasUpdating = useRef(false);
  const { name } = server;
  const target =
    server.stdio === undefined ? server.url : api.commandText(server.stdio);
  // Only the engine signs in, never a node.
  const canSignIn = server.nodeId === undefined;
  const signingIn = detail === "signin";
  const waiting = signIn?.pending === true || link !== undefined;
  const { state, problem } = canSignIn
    ? signInSummary(signIn, waiting)
    : { state: null, problem: trouble };

  // What was typed ends with the sign-in it was typed in, but not when a
  // turned phone changes the kind of dialog.
  if (!signingIn && draft !== NO_DRAFT) {
    setDraft(NO_DRAFT);
  }
  // An edit goes on while the other sections are looked at.
  if (detail === null && edited !== NO_SERVER_DRAFT) {
    setEdited(NO_SERVER_DRAFT);
  }
  if (server !== lastServer) {
    setLastServer(server);
    if (detail !== null) setEdited(rebased(edited, lastServer, server));
  }

  // Save is disabled while it runs, which takes the focus from it.
  useEffect(() => {
    if (wasUpdating.current && !updating) {
      const focused = document.activeElement;
      if (focused === null || focused === document.body) {
        sections.current
          ?.querySelector<HTMLElement>('[aria-pressed="true"]')
          ?.focus({ preventScroll: true });
      }
    }
    wasUpdating.current = updating;
  }, [updating]);

  // The buttons of a question go with it, so the focus moves to the button it
  // was about, unless it already is on another control.
  useLayoutEffect(() => {
    const answered = answering.current;
    if (question !== null || answered === null) return;
    answering.current = null;
    const next =
      answered === "remove"
        ? menuButton.current
        : // Once disconnected there is no such button anymore.
          (disconnectButton.current ??
          sections.current?.querySelector<HTMLElement>(
            '[aria-pressed="true"]',
          ));
    if (next && document.activeElement?.contains(next) === true) {
      next.focus();
    }
  }, [question]);

  const rowButton = useCallback(
    (button: HTMLButtonElement | null) => {
      returnFocus.current = button ?? addButton.current;
    },
    [addButton],
  );

  const ask = (next: Question) => {
    answering.current = null;
    onAsk(next);
  };

  const keep = () => {
    answering.current = question;
    onAsk(null);
  };

  const showSection = (next: Detail) => {
    answering.current = null;
    onShow(next);
  };

  let status = "";
  if (saving) status = "Saving…";
  else if (saved === "assign") status = "Saved.";

  let rowStatus = state;
  if (removing) rowStatus = "Removing…";
  else if (saving || updating) rowStatus = "Saving…";

  // Only an address without encryption still shows how it is reached.
  const place = target.replace(/^https:\/\//iu, "");

  return (
    <div
      role="group"
      aria-label={`Server ${name}`}
      aria-busy={saving || updating || removing}
      className="flex flex-col"
    >
      <ConnectionRow
        ref={rowButton}
        kind={canSignIn ? "server" : "node"}
        name={name}
        detail={`${caller} · ${target}`}
        shortDetail={canSignIn ? place : `${caller} · ${place}`}
        access={access === null ? "All bots" : summary(access, bots)}
        status={rowStatus}
        warning={problem}
        onOpen={() => {
          showSection(
            canSignIn && (waiting || problem !== null) ? "signin" : "access",
          );
        }}
      />
      {detail !== null || failure === null ? null : (
        <p
          role="alert"
          className="px-3 pb-2 text-sm wrap-break-word text-destructive"
        >
          {failure}
        </p>
      )}
      <DialogExit>
        {detail === null ? null : (
          <ConnectionDialog
            title={name}
            description="MCP server"
            onClose={onClose}
            onEscape={question === null ? undefined : keep}
            returnFocus={returnFocus}
            action={
              <ConnectionActions
                ref={menuButton}
                actions={[
                  {
                    label: "Remove",
                    name: `Remove ${name}`,
                    icon: Trash2,
                    disabled: locked || question === "remove",
                    onSelect: () => {
                      ask("remove");
                    },
                  },
                ]}
              />
            }
          >
            <p
              className="
                text-xs break-all whitespace-pre-wrap text-muted-foreground
              "
            >
              <span className="text-foreground">{caller}</span>
              {" · "}
              <span>{target}</span>
            </p>
            <div ref={sections} className="flex flex-col">
              <ConnectionSections
                active={detail}
                others={canSignIn ? ["signin", "edit"] : ["edit"]}
                onChange={showSection}
              />
            </div>
            {/* The sign-in says itself what is wrong with it. */}
            {problem === null || signingIn ? null : (
              <p className="text-sm wrap-break-word text-warning">{problem}</p>
            )}
            {signingIn ? (
              <SignInPanel
                name={name}
                shared={sharedText(access, bots)}
                draft={draft}
                onDraft={(change) => {
                  setDraft((current) => ({ ...current, ...change }));
                }}
                oauth={oauth}
                loadFailed={oauthFailed}
                entry={signIn}
                link={link}
                busy={signInBusy}
                locked={signInLocked}
                asking={question === "disconnect"}
                disconnectButton={disconnectButton}
                onAsk={() => {
                  ask("disconnect");
                }}
                onKeep={keep}
                onReload={onReloadSignIn}
                onStart={onStart}
                onCancel={onCancelSignIn}
                onDisconnect={() => {
                  answering.current = "disconnect";
                  onDisconnect();
                }}
              />
            ) : detail === "edit" ? (
              <EditServer
                nodes={nodes}
                servers={servers}
                server={server}
                draft={edited}
                signedIn={
                  canSignIn &&
                  (waiting || (signIn?.status ?? "none") !== "none")
                }
                locked={locked}
                saving={updating}
                saved={saved === "update"}
                onDraft={setEdited}
                onSave={(next, to, nodeId) => {
                  onUpdate(next, to, nodeId, () => {
                    setEdited(NO_SERVER_DRAFT);
                  });
                }}
              />
            ) : (
              <div className="flex flex-col gap-2">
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
                <p className="text-xs text-muted-foreground">
                  {server.stdio === undefined
                    ? "Tool calls follow each bot’s “MCP tools” approval."
                    : "Tool calls follow each bot’s “MCP tools” approval. So does listing its tools, since that runs the command."}
                </p>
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
            {removing ? (
              <p role="status" className="text-xs text-muted-foreground">
                Removing…
              </p>
            ) : null}
            {question === "remove" ? (
              <Confirm
                question={`Remove ${name}? Bots can no longer call its tools.`}
                confirm="Remove server"
                keep="Keep"
                destructive
                busy={locked}
                onConfirm={onRemove}
                onKeep={keep}
              />
            ) : null}
          </ConnectionDialog>
        )}
      </DialogExit>
    </div>
  );
}

/**
 * Settings → Integrations: servers called by the engine or by a paired node,
 * whose tools the bots given access may call through the agent's `/mcp`
 * tool. A server is added in a dialog, which stays open while the engine
 * registers it, for the chosen bots only; access changes save at once (one
 * request at a time, the newest choice last), its name and how it is reached
 * with a button, and removal asks first. A server
 * the engine calls may be signed in to with OAuth, one sign-in shared by its
 * bots; one started here is checked every `POLL_MS` until it ends. Reloads
 * when any device changes the servers or a sign-in (`revision`); the servers
 * only once no change of this page runs or waits, so a choice never shows its
 * old value in between. The address says which section of which server is
 * open, or the form for a new one (see `useSettingsSheet`). Going between a
 * server's sections replaces the address, so one Back returns to the list, as
 * closing any of the dialogs does.
 */
export function McpPage({
  engineKey,
  nodes,
  online,
  bots,
  revision,
  botId,
}: {
  readonly engineKey: string;
  /** The paired nodes, as the engine last reported them. */
  readonly nodes: readonly NodeInfo[];
  /** Whether the engine is reachable, so what `nodes` say still holds. */
  readonly online: boolean;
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
  const {
    id: openId,
    view: openView,
    show,
    close,
  } = useSettingsSheet(MCP_TARGET);
  /** What is open now, for a removal that ends later. */
  const opened = useRef({ openId, close });
  const [asking, setAsking] = useState<{
    id: string;
    question: Question;
  } | null>(null);
  /** The new-server form is open; it stays so when the last place is taken. */
  const [adding, setAdding] = useState(false);
  /** Tells one opening of that form from the next. */
  const opening = useRef(0);
  const [pending, setPending] = useState<{ id: string; step: Step } | null>(
    null,
  );
  const [edits, setEdits] = useState<ReadonlyMap<string, api.Access>>(
    () => new Map(),
  );
  const [saved, setSaved] = useState<{ id: string; step: Step } | null>(null);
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
  const nodeNames = useMemo(() => displayLabels(nodes, nodeLabel), [nodes]);

  const full = servers !== null && servers.length >= api.MAX_SERVERS;
  const canAdd = openId === "new" && servers !== null && (adding || !full);
  if (adding !== canAdd) {
    setAdding(canAdd);
  }

  useLayoutEffect(() => {
    opened.current = { openId, close };
  }, [openId, close]);

  useLayoutEffect(() => {
    opening.current += 1;
  }, [adding]);

  const openServer = servers?.find((server) => server.id === openId);
  /** What the address opens; a node's server has no sign-in. */
  const detail: Detail =
    openView === "edit" ||
    (openView === "signin" && openServer?.nodeId === undefined)
      ? openView
      : "access";

  // A question, or why a server was not added, ends with the page it was on.
  const place = `${openId ?? ""}/${detail}`;
  const [lastPlace, setLastPlace] = useState(place);
  if (place !== lastPlace) {
    setLastPlace(place);
    setAsking(null);
    setFailure((current) => (current?.id === "" ? null : current));
  }

  // An address that opens nothing here, such as of a removed server, gives
  // way to one that does, but only once the servers are known.
  useEffect(() => {
    if (servers === null || loadFailed || openId === null) return;
    if (openId === "new" ? !canAdd : openServer === undefined) {
      close();
    } else if (openServer !== undefined && openView !== detail) {
      show(openServer.id, detail, "replace");
    }
  }, [
    servers,
    loadFailed,
    openId,
    openView,
    openServer,
    detail,
    canAdd,
    show,
    close,
  ]);

  /** Opens a server's dialog, or shows another section of it. */
  const showServer = (serverId: string, next: Detail) => {
    setAsking(null);
    if (openId !== serverId) show(serverId, next);
    else if (detail !== next) show(serverId, next, "replace");
  };

  /** Takes back the question about a server that was acted on. */
  const answered = (serverId: string) => {
    setAsking((current) => (current?.id === serverId ? null : current));
  };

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

  // A sign-in started here ends in another tab or app: check until it does.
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
    if (nativeMcp()) {
      runSignIn(
        server,
        "start",
        () => api.startAppSignIn(engineKey, server.id, clientId, scope),
        () => {
          patchSignIn(server.id, { pending: true, outcome: null });
          setNote(`Sign in to ${server.name} in your web browser.`);
        },
      );
      return;
    }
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
        answered(server.id);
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
          setSaved({ id: serverId, step: "assign" });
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
    setSaved(null);
    setNote(null);
    setFailure((current) => (current?.id === server.id ? null : current));
    flush();
  };

  /** Runs one change but of access; the list it answers replaces ours. */
  const run = (
    target: string,
    step: Exclude<Step, "assign">,
    task: () => Promise<api.McpServer[]>,
    done: () => void,
    explain: (error: unknown) => string = (error) => failureText(step, error),
  ) => {
    if (working.current) return;
    begin(target, step);
    setFailure(null);
    setNote(null);
    setSaved(null);
    task().then(
      (list) => {
        setServers(list);
        setLoadFailed(false);
        done();
        end();
      },
      (error: unknown) => {
        setFailure({ id: target, text: explain(error) });
        // It may be gone, or its name taken, on another device.
        if (step === "update" && error instanceof api.RequestError) {
          owed.current = true;
        }
        end();
      },
    );
  };

  const add = (
    name: string,
    target: api.Target,
    access: api.Access,
    nodeId: number | undefined,
  ) => {
    const form = opening.current;
    run(
      "",
      "add",
      () => api.addServer(engineKey, name, target, access, nodeId),
      () => {
        // Back may have left the form, and another may be open since.
        if (form === opening.current) close();
        setNote(`Added ${name}.`);
      },
      nodeId === undefined
        ? undefined
        : (error) => nodeFailureText("add", error, typeof target !== "string"),
    );
  };

  const update = (
    server: api.McpServer,
    name: string,
    target: api.Target,
    nodeId: number | undefined,
    done: () => void,
  ) => {
    const moved = !api.isAt(server, target, nodeId);
    run(
      server.id,
      "update",
      () => api.updateServer(engineKey, server, name, target, nodeId),
      () => {
        setSaved({ id: server.id, step: "update" });
        setNote(`Saved ${name}.`);
        done();
        if (!moved) return;
        // Its sign-in was for the old address and ended with it.
        forgetLink(server.id);
        patchSignIn(server.id, {
          status: "none",
          pending: false,
          outcome: null,
        });
        loadOauth();
      },
      (error) => {
        if (!moved) return failureText("update", error);
        if (nodeId !== undefined) {
          return nodeFailureText("update", error, typeof target !== "string");
        }
        return error instanceof api.RequestError && error.code === "invalid"
          ? ENDPOINT_REFUSED
          : failureText("update", error);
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
        answered(server.id);
        setNote(`Removed ${server.name}.`);
        const focusAdd = () => {
          addButton.current?.focus();
        };
        const now = opened.current;
        // Going back takes the focus out of the page.
        if (now.openId === server.id) now.close(focusAdd);
        else if (now.openId === null) focusAdd();
        loadOauth();
      },
    );
  };

  /** Why its node cannot call or run a server now, or null. */
  const troubleOf = (server: api.McpServer): string | null => {
    if (server.nodeId === undefined || !online) return null;
    const node = nodes.find(({ id }) => id === server.nodeId);
    const trouble =
      nodeTrouble(node) ??
      (server.stdio === undefined ? null : shellTrouble(node));
    return trouble?.text ?? null;
  };

  const busy = pending !== null;

  return (
    <SettingsSection
      id={MCP_TARGET}
      title="MCP servers"
      busy={servers === null && !loadFailed}
      description={
        full ? (
          <span id={limitId}>
            {`All ${String(api.MAX_SERVERS)} servers are in use. Remove one to add another.`}
          </span>
        ) : undefined
      }
      action={
        <Dialog
          open={adding}
          onOpenChange={(next) => {
            // No form opens at the limit, and a registration that runs keeps
            // its form until it is answered.
            if (next ? full : pending?.step === "add") return;
            if (next) show("new");
            else close();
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
              nodes={nodes}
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
      {/* Back can leave the dialog before the engine refuses its server. */}
      <Problem>{!adding && failure?.id === "" ? failure.text : null}</Problem>
      <SettingsGroup>
        {servers === null ? (
          loadFailed ? (
            <p className="px-3 py-2 text-sm text-muted-foreground">
              Could not load the MCP servers.
            </p>
          ) : (
            <LoadingRows>Loading the MCP servers…</LoadingRows>
          )
        ) : servers.length === 0 ? (
          <p className="px-3 py-2 text-sm text-muted-foreground">
            No MCP servers yet.
          </p>
        ) : (
          <ul aria-label="Servers" className="flex flex-col">
            {servers.map((server) => (
              <li key={server.id}>
                <ServerRow
                  addButton={addButton}
                  server={server}
                  servers={servers}
                  nodes={nodes}
                  caller={
                    server.nodeId === undefined
                      ? "Engine"
                      : (nodeNames.get(server.nodeId) ?? MISSING_NODE)
                  }
                  trouble={troubleOf(server)}
                  access={
                    edits.has(server.id)
                      ? (edits.get(server.id) ?? null)
                      : server.botIds
                  }
                  saving={edits.has(server.id)}
                  updating={
                    pending?.id === server.id && pending.step === "update"
                  }
                  saved={saved?.id === server.id ? saved.step : null}
                  bots={bots}
                  labels={labels}
                  detail={openId === server.id ? detail : null}
                  question={asking?.id === server.id ? asking.question : null}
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
                  onShow={(next) => {
                    showServer(server.id, next);
                  }}
                  onAsk={(question) => {
                    setAsking(
                      question === null ? null : { id: server.id, question },
                    );
                  }}
                  onClose={() => {
                    close();
                  }}
                  onAssign={(access) => {
                    assign(server, access);
                  }}
                  onUpdate={(name, target, nodeId, done) => {
                    update(server, name, target, nodeId, done);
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
  );
}

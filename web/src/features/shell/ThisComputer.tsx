import {
  CircleAlert,
  Clock,
  FolderSync,
  Monitor,
  ShieldCheck,
} from "lucide-react";
import {
  Fragment,
  useLayoutEffect,
  useRef,
  useState,
  type ReactNode,
  type RefObject,
} from "react";

import { Button, cn, SettingsGroup, SettingsSection } from "../../ui";
import type { NodeInfo } from "../connection";
import { botLabels } from "../labels";
import { BROWSER, FILES, MCP, SCREEN, SHELL } from "../screen/scopes";
import type { SettingsSheet } from "../settings/detailRoute";
import type { Access } from "../settings/mcp";
import { botCount } from "../settings/McpPage";
import { BotChoices, ScopeChoices, scopeNames } from "../settings/NodeFields";
import { Problem } from "../settings/Problem";
import {
  HOME_PROBLEM,
  isRunning,
  useComputer,
  type Choices,
  type Computer,
  type ComputerControl,
} from "./computer";
import { useMacScreen, type ScreenSetupControl } from "./macScreen";
import { usePageRevealed } from "./navigation";
import { NODE_STATES } from "./nodeStates";
import { ScreenNotice, ScreenSetup } from "./ScreenSetup";

const EVERY_SCOPE = SHELL | FILES | SCREEN | BROWSER | MCP;
/** With any of these a bot can do what the user can, wherever it is. */
const UNLIMITED = SHELL | SCREEN | MCP;

/** What to know or do about a state, where its name does not say it all. */
function lead(state: string | undefined, problem: string | null): string {
  switch (state) {
    case "busy":
      return "Stopping the node ends the current work.";
    case "removed":
      return "The server no longer accepts this node. Set it up again.";
    case "orphan":
      return "Finish setup or cancel it to remove the unfinished node.";
    case "waiting":
      return "The node is connected but isn’t sharing anything yet.";
    case "denied":
      return "This computer and the server allow different permissions.";
    case "error":
      if (problem === "folder") return "Your home folder could not be used.";
      return problem === "unsupported"
        ? "The node does not run on this system."
        : "The node stopped unexpectedly.";
    default:
      return "";
  }
}

/** Who gets what with these choices. The app's own question tells more. */
function audience({ scopes, access }: Choices): string {
  let who = "All bots";
  if (access !== null) {
    who =
      access.length === 1
        ? "The selected bot"
        : `The ${String(access.length)} selected bots`;
  }
  let what = "use a browser on this computer";
  if ((scopes & UNLIMITED) !== 0) what = "act as you on this computer";
  else if ((scopes & FILES) !== 0) {
    what = "read and change files in your home folder";
    if ((scopes & BROWSER) !== 0) what += " and use a browser";
  }
  return `${who} and your paired devices can ${what}.`;
}

/** What went wrong, and why nothing can start without the home folder. */
function Problems({
  node: { computer, failure, problem, retry },
  starts,
}: {
  readonly node: ComputerControl;
  /** Whether the node can be started from here. */
  readonly starts: boolean;
}) {
  const home =
    starts && computer?.home_available === false ? HOME_PROBLEM : null;
  if (home === null && problem === null && failure === null) return null;
  return (
    <div className="flex min-w-0 gap-2 wrap-anywhere">
      <CircleAlert
        aria-hidden="true"
        className="mt-0.5 size-4 shrink-0 text-destructive"
      />
      <div className="flex min-w-0 flex-1 flex-col gap-1">
        <Problem>
          {problem === failure || problem === home ? null : problem}
        </Problem>
        <Problem>{failure !== null && home !== failure ? home : null}</Problem>
        <Problem onRetry={retry}>{failure ?? home}</Problem>
      </div>
    </div>
  );
}

/** What the node may do and for whom. */
function AccessForm({
  node,
  computer,
  choices: { scopes, access },
  setup,
  permissions,
  screen,
}: {
  readonly node: ComputerControl;
  readonly computer: Computer;
  readonly choices: Choices;
  readonly setup: ScreenSetupControl;
  readonly permissions: RefObject<HTMLDivElement | null>;
  readonly screen: RefObject<HTMLElement | null>;
}) {
  const locked = node.pending !== null || node.stopping;
  return (
    <>
      {computer.needs_review ? (
        <div className="flex items-start gap-3 rounded-lg bg-warning/10 p-3">
          <FolderSync
            aria-hidden="true"
            className="mt-0.5 size-4 shrink-0 text-warning"
          />
          <div className="text-sm">
            <p className="font-semibold">Review access before starting</p>
            <p>
              This node now works in your home folder, not the folder it was set
              up with.
            </p>
          </div>
        </div>
      ) : null}
      <ScopeChoices
        ref={permissions}
        offered={EVERY_SCOPE}
        value={scopes}
        disabled={locked}
        onChange={(value) => {
          node.choose({ scopes: value, access });
        }}
      />
      {(scopes & SCREEN) === 0 ? null : (
        <ScreenSetup
          ref={screen}
          setup={setup}
          running={isRunning(node.state)}
          disabled={locked}
        />
      )}
      <BotChoices
        value={access}
        bots={computer.bots}
        labels={botLabels(computer.bots)}
        disabled={locked}
        onChange={(value) => {
          node.choose({ scopes, access: value });
        }}
      />
    </>
  );
}

/** What the choices of the form mean, and allowing them. */
function AccessActions({
  node,
  computer,
  choices,
}: {
  readonly node: ComputerControl;
  readonly computer: Computer;
  readonly choices: Choices;
}) {
  const { state, editing, pending, stopping, change } = node;
  const { scopes, access } = choices;
  const locked = pending !== null || stopping;
  const submitting = pending === "allow" || pending === "apply";
  let missing: string | null = null;
  if (scopes === 0) missing = "Select at least one permission.";
  else if (access?.length === 0) missing = "Select at least one bot.";

  const running = isRunning(state);
  let back: ReactNode;
  if (state === "orphan") {
    back = (
      <Button
        key="cancel"
        variant="secondary"
        aria-busy={pending === "cancel"}
        disabled={locked && pending !== "cancel"}
        onClick={node.cancel}
      >
        {pending === "cancel" ? "Cancelling…" : "Cancel setup"}
      </Button>
    );
  } else if (editing) {
    back = (
      <Button
        key="back"
        variant="ghost"
        disabled={locked}
        onClick={() => {
          node.edit(false);
        }}
      >
        Cancel
      </Button>
    );
  }
  const NoticeIcon = missing === null ? ShieldCheck : CircleAlert;
  const disabled =
    missing !== null || !computer.home_available || change === "none";
  let action = "Apply changes";
  if (pending === "apply") action = "Applying…";
  else if (pending === "allow") action = "Starting…";
  else if (change === "setup") {
    action = running ? "Allow and restart" : "Allow and start";
  }

  let warning: string | null = null;
  if (running && !locked && !disabled) {
    if (change === "local") {
      warning =
        "Applying these changes restarts the node and ends its current work.";
    } else if (change === "server") {
      warning = "The node may reconnect and interrupt current work.";
    } else if (change === "setup") {
      warning = "Restarting the node ends its current work.";
    }
  }

  return (
    <div className="flex min-w-0 flex-col gap-3">
      <div className="flex items-start gap-2 text-sm" aria-live="polite">
        <NoticeIcon
          aria-hidden="true"
          className={cn(
            "mt-0.5 size-4 shrink-0",
            missing === null ? "text-muted-foreground" : "text-warning",
          )}
        />
        <div>
          <p>{missing ?? audience(choices)}</p>
          {warning === null ? null : (
            <p className="text-muted-foreground">{warning}</p>
          )}
        </div>
      </div>
      <div className="flex flex-wrap justify-end gap-2">
        {back}
        <Button
          // Stays enabled meanwhile to keep the focus.
          aria-busy={submitting}
          disabled={disabled || (locked && !submitting)}
          onClick={node.submit}
        >
          {action}
        </Button>
      </div>
    </div>
  );
}

/** Whether both sides allow a node that is set up its screen. */
function sharesScreen({ scopes, granted_scopes: granted }: Computer): boolean {
  return (scopes & granted & SCREEN) !== 0;
}

/** Keep even long, similar names distinct, including right-to-left text. */
function AllowedBots({
  access,
  bots,
}: {
  readonly access: Access;
  readonly bots: Computer["bots"];
}) {
  if (access === null || access.length === 0) {
    return botCount(access?.length ?? null);
  }
  // Number missing names alongside real ones, including a bot actually
  // called "Unknown bot". Keep roster order even for a single allowed bot.
  let labels = botLabels(bots);
  if (access.some((id) => !labels.has(id))) {
    labels = botLabels([
      ...bots,
      ...access
        .filter((id) => !labels.has(id))
        .map((id) => ({ id, name: "Unknown bot" })),
    ]);
  }
  return (
    <ul
      className={cn(
        "flex min-w-0 flex-wrap gap-x-3 gap-y-1",
        access.length > 1 &&
          `
            list-disc
            marker:text-muted-foreground
          `,
      )}
      aria-label="Allowed bots"
    >
      {access.map((id) => (
        <li
          key={id}
          className={cn("min-w-0 wrap-anywhere", access.length > 1 && "ms-4")}
        >
          <bdi>{labels.get(id)}</bdi>
        </li>
      ))}
    </ul>
  );
}

/** Approval is distinct from whether the node is running. */
export function NodeApproval({ pending }: { readonly pending: boolean }) {
  const Icon = pending ? Clock : ShieldCheck;
  return (
    <span
      className={cn(
        "inline-flex items-center gap-1",
        pending && "text-warning",
      )}
    >
      <Icon aria-hidden="true" className="size-4 shrink-0" />
      {pending ? "Pending approval" : "Approved"}
    </span>
  );
}

/** Label and value columns for nodes in the server list. */
export function AccessGroup({
  label,
  name = label,
  children,
}: {
  readonly label: string;
  readonly name?: string;
  readonly children: ReactNode;
}) {
  return (
    <div
      role="group"
      aria-label={name}
      className="
        flex min-w-0 flex-col gap-1
        sm:flex-row sm:gap-3
      "
    >
      <span
        className="
          shrink-0 text-sm font-medium
          sm:min-w-24
        "
      >
        {label}
      </span>
      {children}
    </div>
  );
}

function AccessSummary({
  label,
  children,
}: {
  readonly label: string;
  readonly children: ReactNode;
}) {
  return (
    <div
      role="group"
      aria-label={label}
      className="
        flex min-w-0 flex-col gap-1 text-sm font-medium text-foreground
      "
    >
      <span className="text-xs text-muted-foreground">{label}</span>
      {children}
    </div>
  );
}

function Permissions({ scopes }: { readonly scopes: number }) {
  if (scopes === 0) return "None";
  return (
    <span>
      {scopeNames(scopes).map((name, index) => (
        <Fragment key={name}>
          {index === 0 ? null : ", "}
          <span>{name}</span>
        </Fragment>
      ))}
    </span>
  );
}

/** What is shared, or will be once the node starts. */
function Shared({
  computer: {
    bots,
    bot_ids: access,
    scopes,
    granted_scopes: granted,
    effective_scopes: effective,
  },
  online,
}: {
  readonly computer: Computer;
  /** Whether the node is connected, so that it tells what works. */
  readonly online: boolean;
}) {
  // A grant can be wider than this computer's choice. Neither alone
  // makes a permission usable, and only a live node tells what works.
  const allowed = scopes & granted;
  const known = online && effective !== null;
  const usable = known ? allowed & effective : allowed;
  const withheld = scopes & ~granted;
  const local = granted & ~scopes;
  const unavailable = allowed & ~usable;
  return (
    <>
      <div
        className="
          grid min-w-0 gap-x-6 gap-y-3
          sm:grid-cols-2 sm:pl-8
        "
      >
        <AccessSummary label={known ? "Current access" : "Saved access"}>
          <Permissions scopes={usable} />
        </AccessSummary>
        {allowed === 0 ? null : (
          <AccessSummary label="Bot access">
            <AllowedBots access={access} bots={bots} />
          </AccessSummary>
        )}
      </div>
      {unavailable === 0 && withheld === 0 && local === 0 ? null : (
        <div
          className="
            flex min-w-0 items-start gap-2 rounded-lg bg-warning/10 p-3
          "
        >
          <CircleAlert
            aria-hidden="true"
            className="size-4 shrink-0 text-warning"
          />
          <div className="flex min-w-0 flex-wrap gap-x-6 gap-y-3">
            {unavailable === 0 ? null : (
              <AccessSummary label="Unavailable now">
                <Permissions scopes={unavailable} />
              </AccessSummary>
            )}
            {withheld === 0 ? null : (
              <AccessSummary label="Off on the server">
                <Permissions scopes={withheld} />
              </AccessSummary>
            )}
            {local === 0 ? null : (
              <AccessSummary label="Off on this computer">
                <Permissions scopes={local} />
              </AccessSummary>
            )}
          </div>
        </div>
      )}
    </>
  );
}

/** The desktop app checks and confirms each request before sharing. */
export function ThisComputer({
  id,
  nodes,
  linkedId,
  route,
  children,
}: {
  readonly id?: string;
  readonly nodes?: readonly NodeInfo[];
  readonly linkedId?: number | undefined;
  readonly route?: SettingsSheet;
  /** Split the server list using the same identity as the local controls. */
  readonly children?: (
    nodeId: number | null | undefined,
    checking: boolean,
  ) => {
    readonly name: string | undefined;
    readonly details: ReactNode;
    readonly rest: ReactNode;
  };
}) {
  const node = useComputer(nodes, linkedId);
  const { state, computer, nodeId, choices, editing, pending, stopping } = node;
  const checking =
    state !== "unsupported" && computer === null && node.failure === null;
  const entries = children?.(nodeId, checking);
  const review = state === "denied" || node.needsApproval;
  const running = isRunning(state);
  const locked = pending !== null || stopping;
  const starting = pending === "start";
  const loaded =
    computer !== null && choices !== null && state !== "unsupported";

  // Enter once per visit, after the app can show its own access. Back drops
  // the draft. Cancel, a successful apply or a changed grant ends the edit
  // first; close the address too, without reopening while Back is in flight.
  const requested = route?.view === "scopes" ? route.id : null;
  const [opened, setOpened] = useState<string | null>(null);
  if (requested !== opened) {
    if (loaded && typeof nodeId === "number" && requested === String(nodeId)) {
      setOpened(requested);
      node.edit(true);
    } else if (opened !== null) {
      setOpened(null);
      if (editing) node.edit(false);
    }
  }
  const close = route?.close;
  useLayoutEffect(() => {
    if (opened !== null && !editing && !locked) close?.();
  }, [opened, editing, locked, close]);

  const openAccess = () => {
    if (route !== undefined && typeof nodeId === "number") {
      route.show(String(nodeId), "scopes");
    } else {
      node.edit(true);
    }
  };

  const form =
    loaded &&
    (editing ||
      state === "orphan" ||
      state === "removed" ||
      pending === "allow" ||
      pending === "apply" ||
      (computer.needs_review && !running));
  const overview = loaded && !form && state !== "off";
  const screen =
    (form && (choices.scopes & SCREEN) !== 0) ||
    (overview && sharesScreen(computer));
  const setup = useMacScreen(screen, running && state !== "connecting");

  const trigger = useRef<HTMLButtonElement>(null);
  const permissions = useRef<HTMLDivElement>(null);
  const screenSetup = useRef<HTMLElement>(null);
  const focusScreen = useRef(false);
  // Wait for the list address as well as the form to close. In Chromium
  // React can commit the new page before Settings finishes blurring the
  // old one in another popstate listener. Focus after that event on travel.
  const active = form || opened !== null;
  const wasOpen = useRef(active);
  const previous = useRef(requested);
  const travel = usePageRevealed();
  const list = route?.id === null;
  useLayoutEffect(() => {
    const arrived = previous.current !== requested;
    previous.current = requested;
    if (active === wasOpen.current) return;
    wasOpen.current = active;
    let target: HTMLElement | null = null;
    if (active && editing) {
      target = (focusScreen.current ? screenSetup : permissions).current;
    } else if (!active && (list || document.activeElement === document.body)) {
      target = trigger.current;
    }
    focusScreen.current = false;
    if (target === null) return;
    if (!travel || !arrived) {
      target.focus();
      return;
    }
    const frame = window.requestAnimationFrame(() => {
      target.focus();
    });
    return () => {
      window.cancelAnimationFrame(frame);
    };
  }, [active, editing, list, requested, travel]);

  const name = entries?.name;
  const shown = NODE_STATES[state ?? ""];
  const approval = entries?.details !== undefined;
  const status =
    state === "waiting" && approval
      ? "Connected"
      : (shown?.text ?? (checking ? "Checking…" : "Status unknown"));
  let text = "";
  if (checking && shown !== undefined) text = "Checking access…";
  else if (computer?.problem !== "folder" || computer.home_available) {
    text = lead(state, computer?.problem ?? null);
  }

  // Keep Stop mounted and usable even while the app checks access, waits
  // for a review, or cannot reach the server.
  let action: ReactNode;
  if (running) {
    action = (
      <Button
        key="stop"
        variant={overview && review ? "secondary" : "default"}
        size="sm"
        aria-busy={stopping}
        onClick={node.stop}
      >
        {stopping ? "Stopping…" : "Stop node"}
      </Button>
    );
  } else if (overview) {
    action = (
      <Button
        key="start"
        variant={review ? "secondary" : "default"}
        size="sm"
        aria-busy={starting}
        disabled={!computer.home_available || (locked && !starting)}
        onClick={node.start}
      >
        {starting ? "Starting…" : "Start node"}
      </Button>
    );
  } else if (loaded && !form) {
    action = (
      <Button
        key="setup"
        ref={trigger}
        size="sm"
        disabled={locked}
        onClick={() => {
          node.edit(true);
        }}
      >
        Set up node
      </Button>
    );
  }

  return (
    <>
      <SettingsSection id={id} busy={checking && !running}>
        <SettingsGroup>
          <div
            role="region"
            aria-label="This computer"
            data-settings-escape={editing ? "" : undefined}
            onKeyDown={(event) => {
              if (
                event.key === "Escape" &&
                editing &&
                !event.nativeEvent.isComposing
              ) {
                event.preventDefault();
                if (!locked) node.edit(false);
              }
            }}
            className="
              flex min-w-0 flex-col gap-3 p-3
              sm:gap-4 sm:p-4
            "
          >
            <div className="flex flex-wrap items-center gap-x-4 gap-y-2">
              <div
                className="
                  flex min-w-0 items-start gap-2
                  max-sm:basis-full
                  sm:flex-1 sm:basis-1/3
                "
              >
                <Monitor
                  aria-hidden="true"
                  className="mt-0.5 size-6 shrink-0"
                />
                <div className="min-w-0 flex-1 wrap-anywhere">
                  <div className="flex flex-wrap items-center gap-x-2">
                    <p className="min-w-0 text-lg font-semibold text-foreground">
                      <bdi>{name ?? "This computer"}</bdi>
                    </p>
                    {entries?.details}
                  </div>
                  <div
                    role="status"
                    className="
                      flex flex-wrap items-center gap-x-3 gap-y-1 text-sm
                      text-muted-foreground
                    "
                  >
                    {name === undefined ? null : <span>This computer</span>}
                    <span className="flex items-center gap-1 text-foreground">
                      <span
                        aria-hidden="true"
                        className={cn(
                          `
                            h-2 w-2 shrink-0 rounded-full
                            forced-color-adjust-none
                          `,
                          shown?.dot ?? "bg-idle",
                        )}
                      />
                      <span>{status}</span>
                    </span>
                    {approval ? (
                      <NodeApproval pending={node.needsApproval} />
                    ) : null}
                  </div>
                </div>
              </div>
              {text === "" ? null : (
                <p
                  className="
                    basis-full text-sm text-muted-foreground
                    sm:order-last sm:pl-8
                  "
                >
                  {text}
                </p>
              )}
              {action === undefined ? null : (
                <div
                  className="
                    grid min-w-0 auto-cols-fr grid-flow-col gap-2
                    max-sm:w-full
                    sm:ml-auto sm:flex sm:flex-wrap
                  "
                >
                  {action}
                  {overview ? (
                    <Button
                      ref={trigger}
                      variant={review ? "default" : "secondary"}
                      size="sm"
                      disabled={locked}
                      onClick={openAccess}
                    >
                      {review ? "Review access" : "Change access"}
                    </Button>
                  ) : null}
                </div>
              )}
            </div>
            {overview ? (
              <Shared
                computer={computer}
                online={state === "ready" || state === "busy"}
              />
            ) : null}
            {overview && screen ? (
              <ScreenNotice
                setup={setup}
                disabled={locked}
                onReview={() => {
                  focusScreen.current = true;
                  openAccess();
                }}
              />
            ) : null}
            {form ? (
              <>
                <AccessForm
                  node={node}
                  computer={computer}
                  choices={choices}
                  setup={setup}
                  permissions={permissions}
                  screen={screenSetup}
                />
                <Problems node={node} starts />
                <AccessActions
                  node={node}
                  computer={computer}
                  choices={choices}
                />
              </>
            ) : (
              <Problems node={node} starts={!running} />
            )}
          </div>
        </SettingsGroup>
      </SettingsSection>
      {entries?.rest}
    </>
  );
}

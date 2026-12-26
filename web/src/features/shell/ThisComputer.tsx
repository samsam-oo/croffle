import {
  CircleAlert,
  FolderSync,
  Monitor,
  Play,
  RotateCw,
  ShieldCheck,
  SlidersHorizontal,
  Square,
  type LucideIcon,
} from "lucide-react";
import {
  useEffect,
  useRef,
  useState,
  type ReactNode,
  type RefObject,
} from "react";

import { inDesktopApp, subscribeShowNode } from "../../desktop";
import {
  Button,
  cn,
  DialogClose,
  DialogFooter,
  usePhoneLayout,
} from "../../ui";
import { botLabels } from "../labels";
import { BROWSER, FILES, MCP, SCREEN, SHELL } from "../screen/scopes";
import type { Access } from "../settings/mcp";
import { botCount } from "../settings/McpPage";
import {
  BotChoices,
  Fact,
  NodeDialog,
  ScopeChoices,
  scopeNames,
} from "../settings/NodesPage";
import { Problem } from "../settings/Problem";
import {
  HOME_PROBLEM,
  isFresh,
  isRunning,
  useComputer,
  type Choices,
  type Computer,
  type ComputerControl,
} from "./computer";
import { useMacScreen, type ScreenSetupControl } from "./macScreen";
import { NODE_STATES } from "./nodeStates";
import { ScreenNotice, ScreenSetup } from "./ScreenSetup";

const EVERY_SCOPE = SHELL | FILES | SCREEN | BROWSER | MCP;
/** With any of these a bot can do what the user can, wherever it is. */
const UNLIMITED = SHELL | SCREEN | MCP;

/** Keep the dialog name stable. The live region announces the state, and
 * the description gives the same server and node ID as the visual title. */
function ComputerTitle({
  status,
  dot,
  identity,
}: {
  readonly status: string;
  readonly dot: string;
  readonly identity: string;
}) {
  return (
    <span className="flex min-w-0 items-center gap-3">
      <span
        aria-hidden="true"
        className="
          flex h-10 w-10 shrink-0 items-center justify-center rounded-lg
          bg-secondary text-secondary-foreground
        "
      >
        <Monitor className="size-5" />
      </span>
      <span className="flex min-w-0 flex-col gap-1">
        Node on this computer
        <span
          aria-hidden="true"
          className="
            flex min-w-0 items-center gap-2 text-xs font-normal tracking-normal
            text-muted-foreground
          "
        >
          <span className="flex shrink-0 items-center gap-1 font-medium">
            <span
              className={cn(
                "h-2 w-2 shrink-0 rounded-full forced-color-adjust-none",
                dot,
              )}
            />
            {status}
          </span>
          {identity === "" ? null : (
            <span dir="ltr" className="truncate" title={identity}>
              {identity}
            </span>
          )}
        </span>
      </span>
    </span>
  );
}

/** What to know or do about a state, where its name does not say it all. */
function lead(state: string | undefined, problem: string | null): string {
  switch (state) {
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
    <div
      className="
        flex max-h-24 min-w-0 gap-2 overflow-y-auto overscroll-contain
        rounded-lg bg-destructive/10 p-3 wrap-anywhere
      "
    >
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

/** Leave room for both action labels even in the narrowest sheet. */
function ActionIcon({ icon: Icon }: { readonly icon: LucideIcon }) {
  return (
    <Icon
      aria-hidden="true"
      className="
        size-4
        max-sm:hidden
      "
    />
  );
}

function StopButton({
  node,
  primary = false,
}: {
  readonly node: ComputerControl;
  readonly primary?: boolean;
}) {
  return (
    <Button
      variant={primary ? "default" : "secondary"}
      aria-busy={node.stopping}
      onClick={node.stop}
    >
      <ActionIcon icon={Square} />
      {node.stopping ? "Stopping…" : "Stop node"}
    </Button>
  );
}

/** What the node may do and for whom, chosen before it starts. */
function AccessForm({
  node,
  computer,
  choices: { scopes, access },
  setup,
  focusScreenRef,
}: {
  readonly node: ComputerControl;
  readonly computer: Computer;
  readonly choices: Choices;
  readonly setup: ScreenSetupControl;
  readonly focusScreenRef: RefObject<boolean>;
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
        roomy
        offered={EVERY_SCOPE}
        value={scopes}
        disabled={locked}
        onChange={(value) => {
          node.choose({ scopes: value, access });
        }}
      />
      {(scopes & SCREEN) === 0 ? null : (
        <ScreenSetup
          ref={(section) => {
            if (section !== null && focusScreenRef.current) {
              focusScreenRef.current = false;
              section.focus();
            }
          }}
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
  const { state, editing, pending, stopping } = node;
  const { scopes, access } = choices;
  const locked = pending !== null || stopping;
  const allowing = pending === "allow";
  let missing: string | null = null;
  if (scopes === 0) missing = "Select at least one permission.";
  else if (access?.length === 0) missing = "Select at least one bot.";

  let back = (
    <DialogClose key="close" asChild>
      <Button variant="ghost" disabled={allowing}>
        Cancel
      </Button>
    </DialogClose>
  );
  const running = isRunning(state);
  if (allowing && running) {
    back = <StopButton key="stop" node={node} />;
  } else if (state === "orphan") {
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
  let action = running ? "Allow and restart" : "Allow and start";
  if (allowing) action = "Starting…";

  return (
    <div className="flex min-w-0 flex-col gap-3">
      <Problems node={node} starts />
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
          {running && !allowing ? (
            <p className="text-muted-foreground">
              Restarting the node ends its current work.
            </p>
          ) : null}
        </div>
      </div>
      <DialogFooter className="flex-row flex-wrap justify-end">
        {back}
        <Button
          // Stays enabled meanwhile to keep the focus.
          aria-busy={allowing}
          disabled={
            missing !== null ||
            !computer.home_available ||
            (locked && !allowing)
          }
          onClick={() => {
            node.allow(choices);
          }}
        >
          <ActionIcon icon={running ? RotateCw : Play} />
          {action}
        </Button>
      </DialogFooter>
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
  const labels = botLabels(bots);
  return (
    <ul className="flex min-w-0 flex-wrap gap-1" aria-label="Allowed bots">
      {access.map((id) => (
        <li
          key={id}
          className="
            min-w-0 rounded-md bg-secondary px-2 py-0.5 text-xs wrap-anywhere
          "
        >
          <bdi>{labels.get(id) ?? `Bot ${String(id)}`}</bdi>
        </li>
      ))}
    </ul>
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
    <div className="flex min-w-0 flex-col gap-2">
      <h3 className="flex items-center gap-2 text-sm font-semibold">
        <ShieldCheck
          aria-hidden="true"
          className="size-4 text-muted-foreground"
        />
        {known ? "Current access" : "Saved access"}
      </h3>
      <dl className="flex flex-col gap-3 rounded-lg bg-input p-3 text-sm">
        <Fact label={known ? "Available now" : "Allowed"}>
          <span className="font-medium">
            {usable === 0 ? "None" : scopeNames(usable).join(", ")}
          </span>
        </Fact>
        {unavailable === 0 ? null : (
          <Fact label="Unavailable now">
            {scopeNames(unavailable).join(", ")}
          </Fact>
        )}
        {withheld === 0 ? null : (
          <Fact label="Off on the server">
            {scopeNames(withheld).join(", ")}
          </Fact>
        )}
        {local === 0 ? null : (
          <Fact label="Off on this computer">
            {scopeNames(local).join(", ")}
          </Fact>
        )}
        {allowed === 0 ? null : (
          <Fact label="Bot access" wide>
            <AllowedBots access={access} bots={bots} />
          </Fact>
        )}
      </dl>
    </div>
  );
}

/**
 * Starting or stopping a node that is set up, and changing its access. While
 * the app has not told about it, a running one can only be stopped. The
 * answer leaves that button in place, so a press at that moment still counts.
 */
function OverviewActions({
  node,
  computer,
}: {
  readonly node: ComputerControl;
  readonly computer: Computer | null;
}) {
  const { state, pending, stopping } = node;
  const running = isRunning(state);
  const starting = pending === "start";
  const locked = pending !== null || stopping;
  const unshared = state === "waiting" || state === "denied";
  return (
    <div className="flex min-w-0 flex-col gap-3">
      <Problems node={node} starts={!running} />
      {state === "busy" ? (
        <p className="text-sm text-muted-foreground">
          Stopping the node ends the current work.
        </p>
      ) : null}
      <DialogFooter className="flex-row flex-wrap justify-end">
        {unshared ? <StopButton key="stop" node={node} /> : null}
        {computer === null ? null : (
          <Button
            key="edit"
            variant={unshared ? "default" : "ghost"}
            disabled={locked}
            onClick={() => {
              node.edit(true);
            }}
          >
            <ActionIcon icon={SlidersHorizontal} />
            {unshared ? "Review access" : "Change access"}
          </Button>
        )}
        {running && !unshared ? (
          <StopButton key="stop" node={node} primary />
        ) : null}
        {computer === null || running ? null : (
          <Button
            key="start"
            aria-busy={starting}
            disabled={!computer.home_available || (locked && !starting)}
            onClick={node.start}
          >
            <ActionIcon icon={Play} />
            {starting ? "Starting…" : "Start node"}
          </Button>
        )}
      </DialogFooter>
    </div>
  );
}

/** Closing it changes nothing about the node, and drops what was chosen. */
function ComputerDialog({
  returnFocus,
  onClose,
}: {
  readonly returnFocus: RefObject<HTMLElement | null>;
  readonly onClose: () => void;
}) {
  const phone = usePhoneLayout();
  const node = useComputer();
  const focusScreenRef = useRef(false);
  const { state, computer, choices, editing, pending } = node;
  const running = isRunning(state);
  const shown = NODE_STATES[state ?? ""];
  const form =
    computer !== null &&
    (isFresh(state) ||
      editing ||
      pending === "allow" ||
      (computer.needs_review && !running));
  let screen = false;
  if (computer !== null && choices !== null && state !== "unsupported") {
    screen = form ? (choices.scopes & SCREEN) !== 0 : sharesScreen(computer);
  }
  const setup = useMacScreen(screen, running && state !== "connecting");

  const checking =
    state !== "unsupported" && computer === null && node.failure === null;
  const status = shown?.text ?? (checking ? "Checking…" : "Status unknown");
  let identity = computer?.origin ?? "";
  if (computer !== null && computer.node_id !== null) {
    identity = `#${String(computer.node_id)} · ${identity}`;
  }
  let text = "";
  let content: ReactNode;
  let footer: ReactNode;
  if (state === "unsupported") {
    // Nothing to set up, now or later.
    content = null;
  } else if (computer === null || choices === null) {
    if (checking && shown !== undefined) text = "Checking access…";
    if (running) footer = <OverviewActions node={node} computer={null} />;
    else content = <Problems node={node} starts />;
  } else if (form) {
    if (isFresh(state)) text = lead(state, computer.problem);
    content = (
      <AccessForm
        node={node}
        computer={computer}
        choices={choices}
        setup={setup}
        focusScreenRef={focusScreenRef}
      />
    );
    footer = (
      <AccessActions node={node} computer={computer} choices={choices} />
    );
  } else {
    if (computer.home_available || computer.problem !== "folder") {
      text = lead(state, computer.problem);
    }
    content = (
      <>
        <Shared
          computer={computer}
          online={state === "ready" || state === "busy"}
        />
        {sharesScreen(computer) ? (
          <ScreenNotice
            setup={setup}
            disabled={pending !== null || node.stopping}
            onReview={() => {
              focusScreenRef.current = true;
              node.edit(true);
            }}
          />
        ) : null}
      </>
    );
    footer = <OverviewActions node={node} computer={computer} />;
  }

  return (
    <NodeDialog
      roomy
      phone={phone}
      title={
        <ComputerTitle
          status={status}
          dot={shown?.dot ?? "bg-idle"}
          identity={identity}
        />
      }
      description={`${identity} ${form ? "Choose permissions and bots." : "Node status and access."}`}
      returnFocus={returnFocus}
      footer={footer}
      onClose={onClose}
    >
      <div className="flex min-w-0 flex-col gap-4">
        <span role="status" className="sr-only">
          Node: {status}
        </span>
        {text === "" ? null : (
          <p className="text-sm text-muted-foreground">{text}</p>
        )}
        {content}
      </div>
    </NodeDialog>
  );
}

/**
 * The dialog about the node on this computer, in the macOS and Windows apps
 * only: setting it up, starting and stopping it, and what it shares. The icon
 * at the foot of the chat list and the menu of the app's icon open it, the
 * latter also before this app is paired. The app asks the user itself before
 * anything is shared.
 */
export function ThisComputer() {
  const [open, setOpen] = useState(false);
  const opener = useRef<HTMLElement>(null);
  useEffect(() => {
    if (open || !inDesktopApp()) return undefined;
    return subscribeShowNode(() => {
      const focused = document.activeElement;
      opener.current = focused instanceof HTMLElement ? focused : null;
      setOpen(true);
    });
  }, [open]);
  return open ? (
    <ComputerDialog
      returnFocus={opener}
      onClose={() => {
        setOpen(false);
      }}
    />
  ) : null;
}

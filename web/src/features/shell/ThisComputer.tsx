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

const list = new Intl.ListFormat("en", { type: "conjunction" });

/** What to know or do about a state, where its name does not say it all. */
function lead(state: string | undefined, problem: string | null): string {
  switch (state) {
    case "removed":
      return "The server no longer accepts this node. Set it up again.";
    case "orphan":
      return "Allow access to set it up again, or cancel the setup.";
    case "busy":
      return "Stopping the node ends the current work.";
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
  return (
    <>
      {starts && computer?.home_available === false ? (
        <Problem onRetry={retry}>
          Your home folder cannot be used right now. Check that you can open it,
          then try again.
        </Problem>
      ) : null}
      <Problem>{problem === failure ? null : problem}</Problem>
      <Problem onRetry={retry}>{failure}</Problem>
    </>
  );
}

function StopButton({ node }: { readonly node: ComputerControl }) {
  return (
    <Button variant="secondary" aria-busy={node.stopping} onClick={node.stop}>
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
}: {
  readonly node: ComputerControl;
  readonly computer: Computer;
  readonly choices: Choices;
  readonly setup: ScreenSetupControl;
}) {
  const locked = node.pending !== null || node.stopping;
  return (
    <>
      {computer.needs_review ? (
        <p className="rounded-lg bg-warning/10 px-3 py-2 text-sm">
          This node now works in your home folder, not the folder it was set up
          with.
        </p>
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
      <Button variant="secondary" disabled={allowing}>
        Cancel
      </Button>
    </DialogClose>
  );
  if (allowing && isRunning(state)) {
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
        variant="secondary"
        disabled={locked}
        onClick={() => {
          node.edit(false);
        }}
      >
        Cancel
      </Button>
    );
  }
  let action = isRunning(state) ? "Allow and restart" : "Allow and start";
  if (allowing) action = "Starting…";

  return (
    <div className="flex min-w-0 flex-col gap-3">
      <p className="text-sm text-foreground">{missing ?? audience(choices)}</p>
      <Problems node={node} starts />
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

/** The bots in `access` by name. */
function names(access: Access, bots: Computer["bots"]): string {
  if (access === null || access.length === 0) {
    return botCount(access?.length ?? null);
  }
  const labels = botLabels(bots);
  return list.format(access.map((id) => labels.get(id) ?? `Bot ${String(id)}`));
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
  // Only what both sides allow.
  const allowed = scopes & granted;
  const usable = online && effective !== null ? allowed & effective : allowed;
  const withheld = scopeNames(scopes & ~granted);
  const failing = scopeNames(allowed & ~usable);
  return (
    <dl className="flex min-w-0 flex-col gap-3 text-sm">
      <Fact label="Permissions">
        {usable === 0 ? "None" : scopeNames(usable).join(", ")}
        {withheld.length === 0 ? null : (
          <span className="block text-muted-foreground">
            Off on the server: {withheld.join(", ")}
          </span>
        )}
        {failing.length === 0 ? null : (
          <span className="block text-muted-foreground">
            Not available right now: {failing.join(", ")}
          </span>
        )}
      </Fact>
      {allowed === 0 ? null : <Fact label="Bots">{names(access, bots)}</Fact>}
    </dl>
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
      <DialogFooter className="flex-row flex-wrap justify-end">
        {running ? <StopButton key="stop" node={node} /> : null}
        {computer === null ? null : (
          <Button
            key="edit"
            variant={unshared ? "default" : "secondary"}
            disabled={locked}
            onClick={() => {
              node.edit(true);
            }}
          >
            {unshared ? "Review access" : "Change access"}
          </Button>
        )}
        {computer === null || running ? null : (
          <Button
            key="start"
            aria-busy={starting}
            disabled={!computer.home_available || (locked && !starting)}
            onClick={node.start}
          >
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

  let text = lead(state, computer?.problem ?? null);
  let content: ReactNode;
  let footer: ReactNode;
  if (state === "unsupported") {
    // Nothing to set up, now or later.
    content = null;
  } else if (computer === null || choices === null) {
    text = node.failure === null ? "Checking the node…" : "";
    if (running) footer = <OverviewActions node={node} computer={null} />;
    else content = <Problems node={node} starts />;
  } else if (form) {
    if (running && pending !== "allow") {
      text = "Restarting the node ends its current work.";
    }
    content = (
      <AccessForm
        node={node}
        computer={computer}
        choices={choices}
        setup={setup}
      />
    );
    footer = (
      <AccessActions node={node} computer={computer} choices={choices} />
    );
  } else {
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
      title="Node on this computer"
      description="Its state, what bots may do on this computer, and which bots may use it."
      returnFocus={returnFocus}
      footer={footer}
      onClose={onClose}
    >
      <div className="flex min-w-0 flex-col gap-4">
        <div className="flex flex-wrap items-center gap-x-3 gap-y-1 text-sm">
          <p
            role="status"
            className="flex items-center gap-2 font-medium text-foreground"
          >
            {shown === undefined ? null : (
              <>
                <span
                  aria-hidden="true"
                  className={cn(
                    "h-2 w-2 shrink-0 rounded-full forced-color-adjust-none",
                    shown.dot,
                  )}
                />
                {shown.text}
              </>
            )}
          </p>
          {text === "" ? null : <p className="text-muted-foreground">{text}</p>}
        </div>
        {content}
      </div>
    </NodeDialog>
  );
}

/**
 * The dialog about the node on this computer, in the macOS and Windows apps
 * only: setting it up, starting and stopping it, and what it shares. The dot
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

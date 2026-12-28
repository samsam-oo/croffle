import {
  Check,
  ClipboardCopy,
  Clock,
  Copy,
  Eye,
  EyeOff,
  Monitor,
  Plus,
  RefreshCw,
  TriangleAlert,
} from "lucide-react";
import { type ReactNode, useEffect, useId, useState } from "react";

import type { Engine } from "../connection";
import {
  Button,
  Dialog,
  DialogClose,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
  DialogTrigger,
  Input,
} from "../../ui";
import {
  INVITE_LIFETIME_MS,
  MACOS_BUNDLE_PAIR,
  MACOS_BUNDLE_SERVICE,
  type Method,
  OPERATING_SYSTEMS,
  type Os,
  guessOs,
  installAndPairCommand,
  inviteError,
  inviteLink,
  isLoopback,
  issueInvite,
  pairCommand,
  TERMINAL_PAIR,
  TERMINAL_RUN,
} from "./invite";

/** What adding a node needs of the engine. */
type AddNodeEngine = Pick<Engine, "status" | "key" | "nodes">;

/**
 * The one-time link of an open dialog. The token lives only here, in memory:
 * never in the page unless the user asks to see it, never logged or stored,
 * and gone once it expires, a node pairs, or the dialog closes.
 */
type Invite =
  | { phase: "loading" }
  | { phase: "ready"; token: string; expires: number; now: number }
  | { phase: "expired" }
  | { phase: "failed"; reason: string }
  | { phase: "paired"; nodeId: number };

const METHODS: readonly { value: Method; label: string }[] = [
  { value: "clipboard", label: "Clipboard" },
  { value: "prompt", label: "Terminal prompt" },
];

/** Whether a Mac node runs with Cua Driver; off unless the user picks it. */
type AiControl = "off" | "on";

const AI_CONTROLS: readonly { value: AiControl; label: string }[] = [
  { value: "off", label: "Off" },
  { value: "on", label: "Let AI see and control this Mac" },
];

function remaining(ms: number): string {
  const seconds = Math.max(0, Math.ceil(ms / 1000));
  return `${String(Math.floor(seconds / 60))}:${String(seconds % 60).padStart(2, "0")}`;
}

function Choices<T extends string>({
  label,
  options,
  value,
  onChange,
}: {
  readonly label: string;
  readonly options: readonly { value: T; label: string }[];
  readonly value: T;
  readonly onChange: (value: T) => void;
}) {
  return (
    <div
      role="group"
      aria-label={label}
      className="flex flex-wrap items-center justify-between gap-x-4 gap-y-1"
    >
      <span className="text-sm font-medium">{label}</span>
      <div className="flex max-w-full flex-wrap gap-1 rounded-lg bg-input p-1">
        {options.map((option) => (
          <Button
            key={option.value}
            variant="ghost"
            size="sm"
            className="max-w-full grow px-2 whitespace-normal"
            aria-pressed={option.value === value}
            onClick={() => {
              onChange(option.value);
            }}
          >
            {option.label}
          </Button>
        ))}
      </div>
    </div>
  );
}

function Command({
  label,
  command,
  onCopy,
}: {
  readonly label: string;
  readonly command: string;
  readonly onCopy: ((command: string) => void) | null;
}) {
  const labelId = useId();
  return (
    <div
      role="group"
      aria-labelledby={labelId}
      className="flex min-w-0 flex-col gap-1 rounded-lg bg-input px-3 py-2"
    >
      <div className="flex items-center justify-between gap-2">
        <p id={labelId} className="min-w-0 text-sm font-medium">
          {label}
        </p>
        {onCopy === null ? null : (
          <Button
            variant="ghost"
            size="sm"
            className="-my-1 -mr-2 px-2"
            onClick={() => {
              onCopy(command);
            }}
          >
            <Copy aria-hidden="true" className="size-4" />
            <span className="max-sm:sr-only">Copy command</span>
          </Button>
        )}
      </div>
      <pre
        className="
          font-mono text-xs leading-normal wrap-anywhere whitespace-pre-wrap
        "
      >
        <code>{command}</code>
      </pre>
    </div>
  );
}

function Step({
  number,
  title,
  children,
}: {
  readonly number: number;
  readonly title: string;
  readonly children: ReactNode;
}) {
  return (
    <div className="flex min-w-0 flex-col gap-2">
      <h3 className="flex items-center gap-2 text-base font-semibold">
        <span
          className="
            flex h-6 w-6 shrink-0 items-center justify-center rounded-full
            bg-secondary text-xs text-secondary-foreground
          "
        >
          {number}
        </span>
        {title}
      </h3>
      {children}
    </div>
  );
}

function Caution({ children }: { readonly children: ReactNode }) {
  return (
    <p
      className="
        flex items-start gap-2 rounded-lg bg-warning/10 px-3 py-2 text-sm
      "
    >
      <TriangleAlert
        aria-hidden="true"
        className="mt-0.5 size-4 shrink-0 text-warning"
      />
      <span className="min-w-0 wrap-anywhere">{children}</span>
    </p>
  );
}

/** What AI screen control risks and what its bundle holds. */
function AiControlRisk() {
  return (
    <>
      <Caution>
        The AI can take screenshots of everything on this Mac’s screen,
        passwords and messages included, and send them to its provider
        (Anthropic or OpenAI). By default, it can click and type anywhere on the
        desktop without asking.
      </Caution>
      <p className="text-xs text-muted-foreground">
        The Mac bundle includes the croffle command and Cua Driver (MIT, by Cua)
        as CuaDriver.app, signed by Cua. Keep both in the same folder. croffle
        checks the app’s signature before using it.
      </p>
    </>
  );
}

/** The steps AI screen control needs after pairing. */
function AiControlSetup() {
  return (
    <ol className="flex list-decimal flex-col gap-1 pl-5 text-sm">
      <li>
        On the Mac, allow Accessibility and {"Screen & System Audio Recording"}{" "}
        for Cua Driver when it asks. Both are in System Settings.
      </li>
      <li>
        Under Nodes, grant this node Screen. To approve each screenshot and
        click, set the bot’s Computer use approval to Manual.
      </li>
    </ol>
  );
}

/**
 * The dialog body. It is mounted only while the dialog is open, so closing
 * the dialog drops the link, and opening it again asks for a new one.
 */
function AddNodeContent({ engine }: { readonly engine: AddNodeEngine }) {
  const deviceKey = engine.key;
  const [os, setOs] = useState<Os>(() => guessOs(navigator.userAgent));
  const [method, setMethod] = useState<Method>("clipboard");
  const [ai, setAi] = useState<AiControl>("off");
  const aiControl = os === "macos" && ai === "on";
  const [invite, setInvite] = useState<Invite>({ phase: "loading" });
  const [attempt, setAttempt] = useState(0);
  const [known, setKnown] = useState<ReadonlySet<number>>(
    () => new Set(engine.nodes.map((node) => node.id)),
  );
  const [shown, setShown] = useState(false);
  const [notice, setNotice] = useState("");
  // Browsers offer the clipboard only on HTTPS or localhost.
  const canCopy = window.isSecureContext && "clipboard" in navigator;
  const loopback = isLoopback(window.location.hostname);

  // A node that appeared while the dialog is open used the link.
  const fresh = engine.nodes.find((node) => !known.has(node.id));
  if (
    fresh !== undefined &&
    !(invite.phase === "paired" && invite.nodeId === fresh.id)
  ) {
    setInvite({ phase: "paired", nodeId: fresh.id });
    setShown(false);
    setNotice("");
  }

  useEffect(() => {
    let live = true;
    const started = Date.now();
    issueInvite(deviceKey).then(
      (token) => {
        if (live) {
          setInvite({
            phase: "ready",
            token,
            expires: started + INVITE_LIFETIME_MS,
            now: Date.now(),
          });
        }
      },
      (error: unknown) => {
        if (live) {
          setInvite({ phase: "failed", reason: inviteError(error) });
        }
      },
    );
    return () => {
      live = false;
    };
  }, [deviceKey, attempt]);

  const ticking = invite.phase === "ready";
  useEffect(() => {
    if (!ticking) {
      return undefined;
    }
    const timer = window.setInterval(() => {
      const now = Date.now();
      setInvite((current) => {
        if (current.phase !== "ready") {
          return current;
        }
        return now >= current.expires
          ? { phase: "expired" }
          : { ...current, now };
      });
    }, 1000);
    return () => {
      window.clearInterval(timer);
    };
  }, [ticking]);

  // Leaving the ready phase drops a link shown on the page.
  if (shown && invite.phase !== "ready") {
    setShown(false);
  }

  const renew = () => {
    setKnown(new Set(engine.nodes.map((node) => node.id)));
    setInvite({ phase: "loading" });
    setNotice("");
    setAttempt((value) => value + 1);
  };

  const copy = (value: string, done: string, failed: string) => {
    navigator.clipboard.writeText(value).then(
      () => {
        setNotice(done);
      },
      () => {
        setNotice(failed);
      },
    );
  };

  const refusedCommand =
    "The browser refused to copy. Select the command and copy it yourself.";
  const copyPairCommand = canCopy
    ? (command: string) => {
        copy(
          command,
          method === "clipboard"
            ? "Command copied. Paste it into the terminal, but do not press Enter yet."
            : "Command copied. Paste it into the terminal and press Enter.",
          refusedCommand,
        );
      }
    : null;
  const copyServiceCommand = canCopy
    ? (command: string) => {
        copy(
          command,
          "Command copied. Paste it into the terminal and press Enter.",
          refusedCommand,
        );
      }
    : null;

  const link =
    invite.phase === "ready"
      ? inviteLink(window.location.origin, invite.token)
      : null;

  let linkStatus: ReactNode;
  switch (invite.phase) {
    case "loading":
      linkStatus = (
        <p className="text-sm text-muted-foreground">
          Creating a one-time link…
        </p>
      );
      break;
    case "ready":
      linkStatus = (
        <p className="flex items-center gap-2 text-sm text-muted-foreground">
          <Clock aria-hidden="true" className="size-4 shrink-0" />
          <span>
            One-time link expires in{" "}
            <span className="font-medium text-foreground tabular-nums">
              {remaining(invite.expires - invite.now)}
            </span>
          </span>
        </p>
      );
      break;
    case "expired":
      linkStatus = (
        <Caution>This link expired. Get a new one to continue.</Caution>
      );
      break;
    case "failed":
      linkStatus = <Caution>{invite.reason}</Caution>;
      break;
    case "paired":
      linkStatus = (
        <p className="flex items-start gap-2 text-sm text-foreground">
          <Check aria-hidden="true" className="size-4 shrink-0 text-success" />
          <span>
            The node is paired and waits for approval. Choose Done, then Review
            under Nodes.
          </span>
        </p>
      );
      break;
  }

  return (
    <>
      <DialogHeader
        className="
          shrink-0 pt-5 pb-3 pl-4
          sm:pr-16 sm:pl-6
        "
      >
        <DialogTitle className="flex items-center gap-2">
          <Monitor aria-hidden="true" className="size-5" />
          Add node
        </DialogTitle>
        <DialogDescription className="sr-only">
          Pair a computer with a one-time link, then approve its access in
          Nodes. The commands never contain the link.
        </DialogDescription>
      </DialogHeader>
      <div
        className="
          flex min-h-0 flex-col gap-5 overflow-y-auto overscroll-contain px-4
          pt-1 pb-4
          sm:px-6
        "
      >
        {loopback ? (
          <Caution>
            This link only works on this computer. To pair another computer,
            open croffle at an address it can reach instead of a loopback
            address.
          </Caution>
        ) : null}
        <Step number={1} title="Computer setup">
          <Choices
            label="Operating system"
            options={OPERATING_SYSTEMS}
            value={os}
            onChange={(next) => {
              setOs(next);
              setNotice("");
            }}
          />
          {os === "macos" ? (
            <Choices
              label="AI screen control"
              options={AI_CONTROLS}
              value={ai}
              onChange={(next) => {
                setAi(next);
                setNotice("");
              }}
            />
          ) : null}
          {aiControl ? <AiControlRisk /> : null}
          <Choices
            label="How the node reads the link"
            options={METHODS}
            value={method}
            onChange={(next) => {
              setMethod(next);
              setNotice("");
            }}
          />
          {method === "clipboard" && os === "linux" ? (
            <p className="text-xs text-muted-foreground">
              Clipboard needs wl-paste, xclip, or xsel in bash or zsh. Over SSH
              or without a desktop, use Terminal prompt.
            </p>
          ) : null}
        </Step>
        <Step number={2} title="Pair in the terminal">
          <p className="text-sm text-muted-foreground">
            {aiControl
              ? "On macOS 14 or later, open Terminal on the Mac itself, not over SSH, in the expanded bundle folder with croffle and CuaDriver.app. Nothing to build."
              : "Open a terminal in a trusted croffle checkout. Building the croffle command requires Rust’s cargo; there are no published binaries."}
          </p>
          {canCopy ? null : (
            <p className="text-sm text-muted-foreground">
              Outside HTTPS or localhost, select and copy the text yourself. Use
              Show link to copy the link.
            </p>
          )}
          <p className="text-sm">
            {method === "clipboard" ? (
              <>
                Paste the command.{" "}
                <strong className="font-semibold">
                  Before pressing Enter,
                </strong>{" "}
                {canCopy ? "choose Copy link" : "copy the one-time link"}. Press
                Enter and leave the clipboard unchanged until pairing finishes.
              </>
            ) : (
              <>
                Paste the command and press Enter. When prompted, copy the link,
                paste it and press Enter. The link appears on screen but stays
                out of shell history.
              </>
            )}
          </p>
          {aiControl ? (
            <>
              <Command
                label="Pair (first time only)"
                command={MACOS_BUNDLE_PAIR[method]}
                onCopy={copyPairCommand}
              />
              <Command
                label="Already paired (no link needed)"
                command={MACOS_BUNDLE_SERVICE}
                onCopy={copyServiceCommand}
              />
              <p className="text-xs text-muted-foreground">
                If this Mac’s node is running in a terminal, stop it there
                first.
              </p>
              <p className="text-sm">
                The node then runs in the background and starts again when you
                sign in to that Mac. It runs from this folder, so keep the
                folder where it is.
              </p>
            </>
          ) : (
            <>
              <Command
                label="Install and pair"
                command={installAndPairCommand(os, method)}
                onCopy={copyPairCommand}
              />
              <Command
                label="Pair only (already installed)"
                command={pairCommand(os, method)}
                onCopy={copyPairCommand}
              />
              <p className="text-xs text-muted-foreground">
                If the link expires during installation, get a new link and use
                Pair only. Neither command contains the link.
              </p>
              <p className="text-sm">
                The node then runs in the background and starts again when{" "}
                {os === "linux"
                  ? "that computer starts, even before you sign in"
                  : "you sign in to that computer"}
                . To run it only in the terminal, use{" "}
                <code>{TERMINAL_PAIR}</code>, then{" "}
                <code>{TERMINAL_RUN[os]}</code>.
              </p>
            </>
          )}
        </Step>
        <Step number={3} title="Approve access">
          <p className="text-sm text-muted-foreground">
            Choose Review under Nodes. The computer can’t act until you approve
            its permissions. With Files access, bots can read and change files
            in your home folder. Shell commands
            {aiControl ? " and AI screen control" : ""} can go beyond it.
          </p>
          {aiControl ? <AiControlSetup /> : null}
          {os === "windows" ? (
            <p className="text-xs text-muted-foreground">
              To share this PC’s main display, include screen in{" "}
              <code>CROFFLE_NODE_SCOPES</code>, run{" "}
              <code>croffle daemon install</code> in the same terminal, and
              grant Screen under Nodes. Approve each viewing and control session
              on the PC. Press Ctrl+Alt+F8 there to stop built-in sharing.
            </p>
          ) : null}
        </Step>
      </div>
      <div
        className="
          flex max-h-1/2 shrink-0 flex-col gap-2 overflow-y-auto bg-input px-4
          py-3
          sm:px-6 sm:py-4
        "
      >
        <div aria-live={invite.phase === "ready" ? "off" : "polite"}>
          {linkStatus}
        </div>
        {shown && link !== null ? (
          <Input
            readOnly
            aria-label="Pairing link"
            value={link}
            autoComplete="off"
            spellCheck={false}
            className="bg-surface-raised font-mono"
            onFocus={(event) => {
              event.currentTarget.select();
            }}
          />
        ) : null}
        <DialogFooter
          className="
            flex-row flex-wrap items-center
            sm:justify-start
          "
        >
          {canCopy ? (
            <Button
              size="sm"
              className="max-sm:px-2"
              disabled={link === null}
              onClick={() => {
                if (link !== null) {
                  copy(
                    link,
                    method === "clipboard"
                      ? "Link copied. Press Enter in the terminal now."
                      : "Link copied. Paste it at the prompt and press Enter.",
                    "The browser refused to copy. Use Show link and copy it yourself.",
                  );
                }
              }}
            >
              <ClipboardCopy aria-hidden="true" className="size-4" />
              Copy link
            </Button>
          ) : null}
          <Button
            size="sm"
            variant={canCopy ? "ghost" : "default"}
            className="max-sm:px-2"
            disabled={link === null}
            aria-expanded={shown}
            onClick={() => {
              setShown(!shown);
            }}
          >
            {shown ? (
              <EyeOff aria-hidden="true" className="size-4" />
            ) : (
              <Eye aria-hidden="true" className="size-4" />
            )}
            {shown ? "Hide link" : "Show link"}
          </Button>
          {invite.phase === "loading" || invite.phase === "ready" ? null : (
            <Button variant="secondary" size="sm" onClick={renew}>
              <RefreshCw aria-hidden="true" className="size-4" />
              New link
            </Button>
          )}
          <DialogClose asChild>
            <Button
              variant={invite.phase === "paired" ? "default" : "ghost"}
              size="sm"
              className="
                ml-auto
                max-sm:px-2
              "
            >
              Done
            </Button>
          </DialogClose>
        </DialogFooter>
        <p
          role="status"
          className="
            text-sm text-foreground
            empty:hidden
          "
        >
          {notice}
        </p>
      </div>
    </>
  );
}

/** The "Add node" button and its dialog. */
export function AddNode({ engine }: { readonly engine: AddNodeEngine }) {
  const [open, setOpen] = useState(false);
  return (
    <Dialog instant open={open} onOpenChange={setOpen}>
      <DialogTrigger asChild>
        <Button size="sm" disabled={engine.status !== "online"}>
          <Plus aria-hidden="true" className="size-4" />
          Add node
        </Button>
      </DialogTrigger>
      <DialogContent
        className="max-h-full node-dialog-width gap-0 overflow-hidden p-0"
        onKeyDown={(event) => {
          // The Settings window underneath has its own keyboard shortcuts.
          event.stopPropagation();
        }}
      >
        {open ? <AddNodeContent engine={engine} /> : null}
      </DialogContent>
    </Dialog>
  );
}

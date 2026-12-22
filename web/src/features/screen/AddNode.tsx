import {
  Check,
  ClipboardCopy,
  Copy,
  Eye,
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
  MACOS_BUNDLE_RUN,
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
  RUN_COMMAND,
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

/** Whether a Mac node starts with Cua Driver; off unless the user picks it. */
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
    <div role="group" aria-label={label} className="flex flex-wrap gap-2">
      {options.map((option) => (
        <Button
          key={option.value}
          variant={option.value === value ? "secondary" : "ghost"}
          size="sm"
          aria-pressed={option.value === value}
          onClick={() => {
            onChange(option.value);
          }}
        >
          {option.label}
        </Button>
      ))}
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
    <div role="group" aria-labelledby={labelId} className="flex flex-col gap-1">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <p id={labelId} className="text-xs font-medium text-foreground">
          {label}
        </p>
        {onCopy === null ? null : (
          <Button
            variant="outline"
            size="sm"
            onClick={() => {
              onCopy(command);
            }}
          >
            <Copy aria-hidden="true" className="size-4" />
            Copy command
          </Button>
        )}
      </div>
      <pre
        className="
          rounded-lg bg-surface-sunken px-3 py-2 font-mono text-sm
          wrap-break-word whitespace-pre-wrap text-foreground
        "
      >
        <code>{command}</code>
      </pre>
    </div>
  );
}

function Steps({
  method,
  bundle,
}: {
  readonly method: Method;
  /** Pairs from the expanded Mac bundle instead of building a checkout. */
  readonly bundle: boolean;
}) {
  const open = bundle
    ? "On the Mac, open Terminal in the expanded croffle bundle folder, the one with croffle-node and CuaDriver.app in it. It needs macOS 14 or later and nothing else to install or build."
    : "Open a terminal in the folder of a croffle checkout you trust. It needs Rust’s cargo; there are no published binaries.";
  const items =
    method === "clipboard"
      ? [
          open,
          "Copy the command and paste it into the terminal. Do not press Enter yet.",
          "Click Copy link, then press Enter. The command reads the link from the clipboard when pairing starts, so copy nothing else until it finishes.",
        ]
      : [
          open,
          "Copy the command, paste it into the terminal, and press Enter.",
          "When it asks for the link, click Copy link, paste the link at the prompt, and press Enter. The link shows on screen but stays out of the shell history.",
        ];
  return (
    <ol className="flex list-decimal flex-col gap-1 pl-5 text-sm">
      {items.map((item) => (
        <li key={item}>{item}</li>
      ))}
    </ol>
  );
}

function Caution({ children }: { readonly children: ReactNode }) {
  return (
    <p className="flex items-start gap-2 text-sm text-warning">
      <TriangleAlert aria-hidden="true" className="size-4 shrink-0" />
      <span>{children}</span>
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
        (Anthropic or OpenAI). It can click and type anywhere on the desktop,
        beyond the working folder, by default without asking.
      </Caution>
      <p className="text-xs text-muted-foreground">
        This uses the croffle bundle for Mac: a ready-to-run croffle-node and
        Cua Driver (MIT, by Cua) as CuaDriver.app, signed by Cua. Keep both in
        the same folder; croffle-node checks the signature of the app next to it
        before using it.
      </p>
    </>
  );
}

/** The steps AI screen control needs after pairing. */
function AiControlSetup() {
  return (
    <ol className="flex list-decimal flex-col gap-1 pl-5 text-sm">
      <li>
        Under Nodes, grant this node Screen. To approve each screenshot and
        click, set the bot’s Computer use approval to Manual.
      </li>
      <li>
        Start the node with the line below in Terminal on this Mac, in the same
        folder and not over SSH.
      </li>
      <li>
        The first time, after the node starts, allow Accessibility and{" "}
        {"Screen & System Audio Recording"} for Cua Driver when it asks. Both
        are in System Settings.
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
  const copyRunCommand = canCopy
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
        <p className="text-sm text-muted-foreground">
          {`Link works once and expires in ${remaining(invite.expires - invite.now)}.${aiControl ? "" : " If the install takes longer, get a new link and run the pairing line alone."}`}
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
            The node is paired and waits for approval. Approve what it may do
            under Nodes, then start it with the line below.
          </span>
        </p>
      );
      break;
  }

  return (
    <>
      <DialogHeader>
        <DialogTitle>Add node</DialogTitle>
        <DialogDescription>
          {aiControl
            ? "Pair the croffle bundle on the Mac it should control with a one-time link. The commands never contain the link."
            : "Install croffle-node on the computer it should control and pair it with a one-time link. The commands never contain the link."}
        </DialogDescription>
      </DialogHeader>
      <div className="flex flex-col gap-3">
        {loopback ? (
          <Caution>
            This app is open at a loopback address, so the link only works for a
            node on this computer. To add another computer, open the app at an
            address that computer can reach and add the node from there.
          </Caution>
        ) : null}
        <Choices
          label="Operating system"
          options={OPERATING_SYSTEMS}
          value={os}
          onChange={setOs}
        />
        {os === "macos" ? (
          <div className="flex flex-col gap-1">
            <p className="text-xs font-medium text-foreground">
              AI screen control (off unless you turn it on)
            </p>
            <Choices
              label="AI screen control"
              options={AI_CONTROLS}
              value={ai}
              onChange={setAi}
            />
          </div>
        ) : null}
        {aiControl ? <AiControlRisk /> : null}
        <Choices
          label="How the node reads the link"
          options={METHODS}
          value={method}
          onChange={setMethod}
        />
        <Steps method={method} bundle={aiControl} />
        {method === "clipboard" && os === "linux" ? (
          <p className="text-xs text-muted-foreground">
            Needs wl-paste, xclip, or xsel in bash or zsh. Over SSH or without a
            desktop, use Terminal prompt.
          </p>
        ) : null}
        {aiControl ? (
          <>
            <Command
              label="Pair (first time only)"
              command={MACOS_BUNDLE_PAIR[method]}
              onCopy={copyPairCommand}
            />
            <p className="text-xs text-muted-foreground">
              Already paired this Mac? Skip the link and this command: the
              bundle uses the pairing saved on this Mac. Stop the node if it is
              running, then continue with the steps below.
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
          </>
        )}
        {canCopy ? null : (
          <p className="text-xs text-muted-foreground">
            This page is not on HTTPS or localhost, so the browser does not let
            it copy. Select the text and copy it yourself, and use Show link for
            the link.
          </p>
        )}
        {linkStatus}
        {shown && link !== null ? (
          <Input
            readOnly
            aria-label="Pairing link"
            value={link}
            autoComplete="off"
            spellCheck={false}
            className="font-mono"
            onFocus={(event) => {
              event.currentTarget.select();
            }}
          />
        ) : null}
        <div className="flex flex-wrap gap-2">
          {canCopy ? (
            <Button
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
          {shown ? null : (
            <Button
              variant="outline"
              disabled={link === null}
              onClick={() => {
                setShown(true);
              }}
            >
              <Eye aria-hidden="true" className="size-4" />
              Show link
            </Button>
          )}
          {invite.phase === "loading" || invite.phase === "ready" ? null : (
            <Button variant="outline" onClick={renew}>
              <RefreshCw aria-hidden="true" className="size-4" />
              New link
            </Button>
          )}
        </div>
        <p role="status" className="text-sm text-foreground">
          {notice}
        </p>
        <p className="text-xs text-muted-foreground">
          {aiControl
            ? "After pairing, the node shows under Nodes as pending approval and does nothing until you approve it. Its commands and files stay inside the folder it is given; AI screen control does not."
            : "After pairing, the node shows under Nodes as pending approval and does nothing until you approve it. Then start it; it works only inside the folder it is given."}
        </p>
        {aiControl ? <AiControlSetup /> : null}
        <Command
          label={
            aiControl
              ? "Start the node with AI screen control"
              : "Start the node"
          }
          command={aiControl ? MACOS_BUNDLE_RUN : RUN_COMMAND[os]}
          onCopy={copyRunCommand}
        />
      </div>
    </>
  );
}

/** The "Add node" button and its dialog. */
export function AddNode({ engine }: { readonly engine: AddNodeEngine }) {
  const [open, setOpen] = useState(false);
  return (
    <Dialog open={open} onOpenChange={setOpen}>
      <DialogTrigger asChild>
        <Button size="sm" disabled={engine.status !== "online"}>
          <Plus aria-hidden="true" className="size-4" />
          Add node
        </Button>
      </DialogTrigger>
      <DialogContent>
        {open ? <AddNodeContent engine={engine} /> : null}
        <DialogFooter>
          <DialogClose asChild>
            <Button variant="ghost">Done</Button>
          </DialogClose>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}

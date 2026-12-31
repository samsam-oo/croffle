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

import { t, tx, type PlainKey } from "../../i18n";
import type { Engine } from "../connection";
import {
  Button,
  Dialog,
  DialogBody,
  DialogCancel,
  DialogClose,
  DialogContent,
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
  | { phase: "failed"; reason: PlainKey }
  | { phase: "paired"; nodeId: number };

const METHODS: readonly { value: Method; label: PlainKey }[] = [
  { value: "clipboard", label: "screen.add.method.clipboard" },
  { value: "prompt", label: "screen.add.method.prompt" },
];

/** Whether a Mac node runs with Cua Driver; off unless the user picks it. */
type AiControl = "off" | "on";

const AI_CONTROLS: readonly { value: AiControl; label: PlainKey }[] = [
  { value: "off", label: "screen.add.ai.off" },
  { value: "on", label: "screen.add.ai.on" },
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
            <span className="max-sm:sr-only">
              {t("screen.add.command.copy")}
            </span>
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

/**
 * What the dialog shows. It is mounted only while the dialog is open, so closing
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
  const [notice, setNotice] = useState<PlainKey | null>(null);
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
    setNotice(null);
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
    setNotice(null);
    setAttempt((value) => value + 1);
  };

  const copy = (value: string, done: PlainKey, failed: PlainKey) => {
    navigator.clipboard.writeText(value).then(
      () => {
        setNotice(done);
      },
      () => {
        setNotice(failed);
      },
    );
  };

  const copyCommand = canCopy
    ? (command: string) => {
        copy(
          command,
          "screen.add.command.copied",
          "screen.add.command.notCopied",
        );
      }
    : null;

  const link =
    invite.phase === "ready"
      ? inviteLink(window.location.origin, invite.token)
      : null;

  const paired = invite.phase === "paired";
  /** Whether there is no link and none on its way. */
  const ended = invite.phase !== "loading" && invite.phase !== "ready";

  let linkStatus: ReactNode;
  switch (invite.phase) {
    case "loading":
      linkStatus = (
        <p className="text-sm text-muted-foreground">
          {t("screen.add.link.creating")}
        </p>
      );
      break;
    case "ready":
      linkStatus = (
        <p className="flex items-center gap-2 text-sm text-muted-foreground">
          <Clock aria-hidden="true" className="size-4 shrink-0" />
          <span>
            {tx("screen.add.link.expires", {
              time: (
                <span className="font-medium text-foreground tabular-nums">
                  {remaining(invite.expires - invite.now)}
                </span>
              ),
            })}
          </span>
        </p>
      );
      break;
    case "expired":
      linkStatus = <Caution>{t("screen.add.link.expired")}</Caution>;
      break;
    case "failed":
      linkStatus = <Caution>{t(invite.reason)}</Caution>;
      break;
    case "paired":
      linkStatus = (
        <p className="flex items-start gap-2 text-sm text-foreground">
          <Check aria-hidden="true" className="size-4 shrink-0 text-success" />
          <span>{t("screen.add.link.paired")}</span>
        </p>
      );
      break;
  }

  return (
    <>
      <DialogHeader>
        <DialogTitle className="flex items-center gap-2">
          <Monitor aria-hidden="true" className="size-5" />
          {t("screen.add")}
        </DialogTitle>
      </DialogHeader>
      <DialogBody>
        {loopback ? <Caution>{t("screen.add.link.loopback")}</Caution> : null}
        <Step number={1} title={t("screen.add.setup")}>
          <Choices
            label={t("screen.add.os")}
            options={OPERATING_SYSTEMS}
            value={os}
            onChange={(next) => {
              setOs(next);
              setNotice(null);
            }}
          />
          {os === "macos" ? (
            <Choices
              label={t("screen.add.ai")}
              options={AI_CONTROLS.map(({ value, label }) => ({
                value,
                label: t(label),
              }))}
              value={ai}
              onChange={(next) => {
                setAi(next);
                setNotice(null);
              }}
            />
          ) : null}
          <Choices
            label={t("screen.add.method")}
            options={METHODS.map(({ value, label }) => ({
              value,
              label: t(label),
            }))}
            value={method}
            onChange={(next) => {
              setMethod(next);
              setNotice(null);
            }}
          />
          {method === "clipboard" && os === "linux" ? (
            <p className="text-xs text-muted-foreground">
              {t("screen.add.method.clipboard.needs")}
            </p>
          ) : null}
        </Step>
        <Step number={2} title={t("screen.add.pair")}>
          <p className="text-sm text-muted-foreground">
            {t(aiControl ? "screen.add.open.mac" : "screen.add.open.checkout")}
          </p>
          <p className="text-sm">
            {t(
              method !== "clipboard"
                ? "screen.add.run"
                : canCopy
                  ? "screen.add.paste.button"
                  : "screen.add.paste",
            )}
          </p>
          {aiControl ? (
            <>
              <Command
                label={t("screen.add.command.first")}
                command={MACOS_BUNDLE_PAIR[method]}
                onCopy={copyCommand}
              />
              <Command
                label={t("screen.add.command.paired")}
                command={MACOS_BUNDLE_SERVICE}
                onCopy={copyCommand}
              />
            </>
          ) : (
            <>
              <Command
                label={t("screen.add.command.install")}
                command={installAndPairCommand(os, method)}
                onCopy={copyCommand}
              />
              <Command
                label={t("screen.add.command.pair")}
                command={pairCommand(os, method)}
                onCopy={copyCommand}
              />
            </>
          )}
        </Step>
        <Step number={3} title={t("screen.add.approve")}>
          {aiControl ? (
            <p className="text-sm">{t("screen.add.approve.mac")}</p>
          ) : null}
          <p className="text-sm">{t("screen.add.approve.review")}</p>
          {os === "windows" ? (
            <p className="text-xs text-muted-foreground">
              {tx("screen.add.approve.windows", {
                variable: <code>CROFFLE_NODE_SCOPES</code>,
                command: <code>croffle daemon install</code>,
              })}
            </p>
          ) : null}
        </Step>
      </DialogBody>
      {/* In sight above the buttons it is about, however far the rest is
          scrolled. */}
      <div
        className="
          flex shrink-0 flex-col gap-2 border-t border-border px-6 pt-4
          max-md:px-5 max-md:pt-3
        "
      >
        <div aria-live={invite.phase === "ready" ? "off" : "polite"}>
          {linkStatus}
        </div>
        {shown && link !== null ? (
          <Input
            readOnly
            aria-label={t("screen.add.link")}
            value={link}
            autoComplete="off"
            spellCheck={false}
            className="font-mono"
            onFocus={(event) => {
              event.currentTarget.select();
            }}
          />
        ) : null}
        <p
          role="status"
          className="
            text-sm text-foreground
            empty:hidden
          "
        >
          {notice && t(notice)}
        </p>
      </div>
      <DialogFooter className="border-t-0">
        {paired ? null : <DialogCancel>{t("screen.done")}</DialogCancel>}
        <Button
          variant={canCopy || ended ? "secondary" : "default"}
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
          {t(shown ? "screen.add.link.hide" : "screen.add.link.show")}
        </Button>
        {canCopy ? (
          <Button
            variant={ended ? "secondary" : "default"}
            disabled={link === null}
            onClick={() => {
              if (link !== null) {
                copy(
                  link,
                  "screen.add.link.copied",
                  "screen.add.link.notCopied",
                );
              }
            }}
          >
            <ClipboardCopy aria-hidden="true" className="size-4" />
            {t("screen.add.link.copy")}
          </Button>
        ) : null}
        {ended ? (
          <Button variant={paired ? "secondary" : "default"} onClick={renew}>
            <RefreshCw aria-hidden="true" className="size-4" />
            {t("screen.add.link.new")}
          </Button>
        ) : null}
        {paired ? (
          <DialogClose asChild>
            <Button>{t("screen.done")}</Button>
          </DialogClose>
        ) : null}
      </DialogFooter>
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
          {t("screen.add")}
        </Button>
      </DialogTrigger>
      <DialogContent
        size="wide"
        dismiss="buttons"
        aria-describedby={undefined}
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

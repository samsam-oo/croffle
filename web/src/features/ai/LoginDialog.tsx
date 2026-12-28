import { invoke, isTauri } from "@tauri-apps/api/core";
import {
  Ban,
  Check,
  CircleAlert,
  CircleCheck,
  Copy,
  ExternalLink,
  LoaderCircle,
} from "lucide-react";
import {
  useEffect,
  useId,
  useRef,
  useState,
  useSyncExternalStore,
  type RefObject,
  type SubmitEvent,
} from "react";

import {
  Button,
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
  Input,
  buttonVariants,
  cn,
} from "../../ui";
import type * as api from "./api";
import { LoginFlow, STAGES, stageOf, type Stage, type View } from "./login";
import { SIGN_IN_ACTIONS, SIGN_IN_NAMES } from "./names";

const WAITING =
  "Waiting for sign-in. Open the page, sign in there, then come back.";
const REFUSED =
  "The browser refused to copy. Select the text and copy it yourself.";

const STAGE_NAMES: Readonly<Record<Stage, string>> = {
  prepare: "Prepare",
  "sign-in": "Sign in",
  verify: "Verify",
  done: "Done",
};

function status(view: View, provider: api.AccountProvider): string {
  switch (view.step) {
    case "creating":
      return "Creating the account…";
    case "starting":
      return "Starting sign-in…";
    case "waiting":
      if (view.url === null) {
        return "Starting sign-in…";
      }
      return provider === "claude"
        ? `${WAITING} Then paste the code it shows.`
        : WAITING;
    case "verifying":
      return "Verifying the connection…";
    case "stopping":
      return "Stopping sign-in…";
    case "cancelled":
      return "Sign-in cancelled.";
    case "failed":
      return "Sign-in did not finish.";
    case "connected":
      return `${SIGN_IN_NAMES[provider]} is connected`;
  }
}

/** Selects all of a read-only field; `select()` alone misses iOS Safari. */
function selectAll(field: HTMLInputElement) {
  field.select();
  field.setSelectionRange(0, field.value.length);
}

/** Selects the text of an element for a manual copy. */
function selectText(element: HTMLElement | null) {
  if (element !== null) {
    window.getSelection()?.selectAllChildren(element);
  }
}

/**
 * The stages in order as a compact bar: finished ones checked, the current
 * one marked (sweeping while croffle waits, still with reduced motion), and
 * the one a cancelled or failed sign-in reached marked as stopped.
 */
function Stages({ view }: { readonly view: View }) {
  const at = STAGES.indexOf(stageOf(view));
  const stopped = view.step === "cancelled" || view.step === "failed";
  const connected = view.step === "connected";
  return (
    <ol aria-label="Sign-in steps" className="grid grid-cols-4 gap-2">
      {STAGES.map((stage, index) => {
        const finished = index < at || connected;
        const current = index === at;
        return (
          <li
            key={stage}
            aria-current={current ? "step" : undefined}
            className="flex min-w-0 flex-col gap-2"
          >
            <span
              aria-hidden="true"
              className={cn(
                "rounded-full",
                // The busy bar takes the strip's own height.
                current && !connected && !stopped
                  ? "progress-strip text-primary"
                  : "h-1",
                !current && (finished ? "bg-primary" : "bg-border"),
                current && connected && "bg-success",
                current && stopped && "bg-destructive",
              )}
            />
            <span
              className={cn(
                "flex min-w-0 items-center gap-1 text-xs",
                finished || current
                  ? "text-foreground"
                  : "text-muted-foreground",
                current && "font-medium",
                current && stopped && "text-destructive",
              )}
            >
              {finished ? (
                // From sm up only: four labels and checks do not fit 320px.
                <Check
                  aria-hidden="true"
                  className={cn(
                    `
                      hidden size-4 shrink-0
                      sm:block
                    `,
                    current && "text-success",
                  )}
                />
              ) : null}
              {STAGE_NAMES[stage]}
              {finished && !current ? (
                <span className="sr-only">, done</span>
              ) : null}
              {current && stopped ? (
                <span className="sr-only">, stopped</span>
              ) : null}
            </span>
          </li>
        );
      })}
    </ol>
  );
}

/**
 * Where the sign-in stands: a busy indicator and text while croffle waits,
 * a check once connected, and the problem of a failed one.
 */
function Status({
  view,
  provider,
  label,
}: {
  readonly view: View;
  readonly provider: api.AccountProvider;
  readonly label: string;
}) {
  const { step } = view;
  const icon = "size-5 shrink-0";
  return (
    <div
      className={cn(
        "flex items-start gap-3 rounded-xl px-4 py-3",
        step === "connected"
          ? "bg-success/10"
          : step === "failed"
            ? "bg-destructive/10"
            : "bg-muted",
      )}
    >
      {step === "connected" ? (
        <CircleCheck aria-hidden="true" className={cn(icon, "text-success")} />
      ) : step === "failed" ? (
        <CircleAlert
          aria-hidden="true"
          className={cn(icon, "text-destructive")}
        />
      ) : step === "cancelled" ? (
        <Ban aria-hidden="true" className={cn(icon, "text-muted-foreground")} />
      ) : (
        <LoaderCircle
          aria-hidden="true"
          className={cn(icon, "sign-in-spinner text-muted-foreground")}
        />
      )}
      <div className="flex min-w-0 flex-col gap-1">
        <p
          role="status"
          className={cn(
            "text-sm text-foreground",
            step === "connected" ? "text-base font-semibold" : "font-medium",
          )}
        >
          {status(view, provider)}
        </p>
        {step === "connected" ? (
          <p className="text-sm text-muted-foreground">
            {`Account ${label} is signed in on this engine.`}
          </p>
        ) : null}
        {view.step === "failed" ? (
          <p role="alert" className="text-sm text-destructive">
            {view.problem}
          </p>
        ) : null}
      </div>
    </div>
  );
}

function AppSignInButton({
  url,
  openRef,
}: {
  readonly url: string;
  readonly openRef: RefObject<HTMLButtonElement | null>;
}) {
  const [state, setState] = useState<"idle" | "opening" | "failed">("idle");

  const open = () => {
    if (state === "opening") return;
    setState("opening");
    invoke("open_ai_sign_in", { url }).then(
      () => {
        setState("idle");
      },
      () => {
        setState("failed");
      },
    );
  };

  return (
    <>
      <Button
        ref={openRef}
        aria-busy={state === "opening"}
        onClick={open}
        className="w-full"
      >
        <ExternalLink aria-hidden="true" className="size-4" />
        Open sign-in page
      </Button>
      {state === "failed" ? (
        <p role="alert" className="text-sm text-destructive">
          Could not open your browser. Copy the sign-in link below and paste it
          into your browser.
        </p>
      ) : null}
    </>
  );
}

/**
 * The waiting sign-in: the Codex device code in large type, the official
 * page as a button and as text to copy, and the masked field for the code
 * a Claude sign-in page shows. Copy buttons exist only where the browser
 * offers the clipboard (HTTPS or localhost); otherwise a tap selects the
 * text for the device's own copy menu. On mount it focuses the next action:
 * the page, or the code field again after a refused code.
 */
function Waiting({
  view,
  provider,
  onSubmit,
}: {
  readonly view: Extract<View, { step: "waiting" }>;
  readonly provider: api.AccountProvider;
  readonly onSubmit: (code: string) => void;
}) {
  const linkId = useId();
  const codeId = useId();
  const pageCodeId = useId();
  const app = isTauri();
  const openButton = useRef<HTMLButtonElement>(null);
  const openLink = useRef<HTMLAnchorElement>(null);
  const linkField = useRef<HTMLInputElement>(null);
  const codeText = useRef<HTMLParagraphElement>(null);
  const pageCodeField = useRef<HTMLInputElement>(null);
  const [pageCode, setPageCode] = useState("");
  const [notice, setNotice] = useState("");
  const [refused] = useState(() => view.problem !== null);
  const canCopy = window.isSecureContext && "clipboard" in navigator;
  const { url, code, problem } = view;

  useEffect(() => {
    const open = app ? openButton : openLink;
    (refused ? pageCodeField : open).current?.focus();
  }, [refused, app]);

  const copy = (value: string, select: () => void) => {
    navigator.clipboard.writeText(value).then(
      () => {
        setNotice("Copied.");
      },
      () => {
        select();
        setNotice(REFUSED);
      },
    );
  };

  const submit = (event: SubmitEvent<HTMLFormElement>) => {
    event.preventDefault();
    const entered = pageCode;
    setPageCode("");
    onSubmit(entered);
  };

  return (
    <div className="flex flex-col gap-4">
      {code === null ? null : (
        <div className="flex flex-col gap-2">
          <p id={codeId} className="text-xs font-medium text-muted-foreground">
            Code to enter
          </p>
          <div className="flex flex-wrap items-center gap-2">
            <p
              ref={codeText}
              aria-labelledby={codeId}
              data-sensitive=""
              className="
                mr-auto rounded-xl bg-surface-sunken px-4 py-2 font-mono
                text-2xl font-semibold tracking-wide text-foreground select-all
                sm:text-3xl
              "
              onClick={() => {
                selectText(codeText.current);
              }}
            >
              {code}
            </p>
            {canCopy ? (
              <Button
                variant="outline"
                onClick={() => {
                  copy(code, () => {
                    selectText(codeText.current);
                  });
                }}
              >
                <Copy aria-hidden="true" className="size-4" />
                Copy code
              </Button>
            ) : null}
          </div>
        </div>
      )}
      {url === null ? null : (
        <div className="flex flex-col gap-2">
          {app ? (
            <AppSignInButton key={url} url={url} openRef={openButton} />
          ) : (
            <a
              ref={openLink}
              href={url}
              target="_blank"
              rel="noreferrer noopener"
              referrerPolicy="no-referrer"
              className={cn(buttonVariants({ variant: "default" }), "w-full")}
            >
              <ExternalLink aria-hidden="true" className="size-4" />
              Open sign-in page
            </a>
          )}
          <label
            htmlFor={linkId}
            className="text-xs font-medium text-muted-foreground"
          >
            Sign-in link
          </label>
          <div className="flex gap-2">
            <Input
              ref={linkField}
              id={linkId}
              readOnly
              value={url}
              data-sensitive=""
              autoComplete="off"
              autoCapitalize="none"
              autoCorrect="off"
              spellCheck={false}
              className="min-w-0 font-mono"
              onFocus={(event) => {
                selectAll(event.currentTarget);
              }}
              onClick={(event) => {
                selectAll(event.currentTarget);
              }}
            />
            {canCopy ? (
              <Button
                variant="outline"
                onClick={() => {
                  copy(url, () => {
                    if (linkField.current !== null) {
                      linkField.current.focus();
                      selectAll(linkField.current);
                    }
                  });
                }}
              >
                <Copy aria-hidden="true" className="size-4" />
                Copy link
              </Button>
            ) : null}
          </div>
        </div>
      )}
      {url !== null && !canCopy ? (
        <p className="text-xs text-muted-foreground">
          Tap the link or code to select it, then copy it.
        </p>
      ) : null}
      <p aria-live="polite" className="text-xs text-muted-foreground">
        {notice}
      </p>
      {provider === "claude" && url !== null ? (
        <form noValidate onSubmit={submit} className="flex flex-col gap-2">
          <label htmlFor={pageCodeId} className="text-sm text-foreground">
            Code from the sign-in page
          </label>
          <div
            className="
              flex flex-col gap-2
              sm:flex-row
            "
          >
            <Input
              ref={pageCodeField}
              id={pageCodeId}
              type="password"
              value={pageCode}
              autoComplete="off"
              autoCapitalize="none"
              autoCorrect="off"
              spellCheck={false}
              enterKeyHint="send"
              className="min-w-0"
              onChange={(event) => {
                setPageCode(event.target.value);
              }}
            />
            <Button type="submit">Submit code</Button>
          </div>
        </form>
      ) : null}
      {problem === null ? null : (
        <p role="alert" className="text-sm text-destructive">
          {problem}
        </p>
      )}
    </div>
  );
}

/**
 * Signs in one AI account as a short setup: prepare, sign in on the
 * provider's page, verify, done. A new account named `label` is created
 * when `accountId` is omitted, else the given one signs in. Mounting it
 * opens it and starts the sign-in at once; the parent unmounts it in
 * `onClose`. `onConnected` runs once, as soon as the engine reports the
 * account signed in and always before `onClose`; the verify stage still
 * shows for a moment before the success. Closing before the sign-in
 * finished cancels it and removes a new account that never signed in; an
 * existing account is kept as it is.
 */
export function LoginDialog({
  engineKey,
  botId,
  provider,
  label,
  accountId,
  onConnected,
  onClose,
  onChanged,
}: {
  readonly engineKey: string;
  /** The bot the sign-in is for; a first sign-in may become its default. */
  readonly botId?: number | undefined;
  readonly provider: api.AccountProvider;
  /** Name of the account; used to create it when `accountId` is omitted. */
  readonly label: string;
  readonly accountId?: number | undefined;
  readonly onConnected: () => void;
  readonly onClose: () => void;
  /** Account metadata changed: created, signed in, or removed. */
  readonly onChanged?: (() => void) | undefined;
}) {
  const [flow] = useState(
    () =>
      new LoginFlow({
        engineKey,
        provider,
        label,
        accountId: accountId ?? null,
        botId,
      }),
  );
  // Bound first, so the flow always calls the newest callbacks.
  useEffect(() => {
    flow.bind({
      onConnected,
      onClose,
      onChanged: onChanged ?? (() => undefined),
    });
  });
  useEffect(() => {
    flow.attach();
    return () => {
      flow.detach();
    };
  }, [flow]);
  const view = useSyncExternalStore(flow.subscribe, flow.snapshot);
  const retry = useRef<HTMLButtonElement>(null);
  const done = useRef<HTMLButtonElement>(null);
  const ended = view.step === "cancelled" || view.step === "failed";
  const connected = view.step === "connected";
  // The next action takes the focus when a stage ends the same way.
  useEffect(() => {
    if (ended) retry.current?.focus();
  }, [ended]);
  useEffect(() => {
    if (connected) done.current?.focus();
  }, [connected]);

  const waiting =
    view.step === "waiting" && (view.url !== null || view.code !== null)
      ? view
      : null;
  const cancellable =
    view.step === "creating" ||
    view.step === "starting" ||
    view.step === "waiting" ||
    (view.step === "verifying" && !view.connected);
  return (
    <Dialog
      instant
      open
      onOpenChange={(isOpen) => {
        if (!isOpen) flow.dismiss();
      }}
    >
      <DialogContent
        closeLabel="Close sign-in"
        className="
          gap-4 p-5
          sm:p-6
        "
        onPointerDownOutside={(event) => {
          // A stray tap must not end a sign-in in progress.
          event.preventDefault();
        }}
      >
        <DialogHeader>
          <DialogTitle>{SIGN_IN_ACTIONS[provider]}</DialogTitle>
          {/* Once connected, the status names the account; no instructions. */}
          <DialogDescription className={cn(connected && "sr-only")}>
            {`Account ${label}. You sign in on the provider's own page; the sign-in stays on this engine.`}
          </DialogDescription>
        </DialogHeader>
        <Stages view={view} />
        <Status view={view} provider={provider} label={label} />
        {waiting === null ? null : (
          <Waiting
            view={waiting}
            provider={provider}
            onSubmit={(code) => {
              flow.submit(code);
            }}
          />
        )}
        <DialogFooter>
          {cancellable ? (
            <Button
              variant="outline"
              onClick={() => {
                flow.cancel();
              }}
            >
              Cancel sign-in
            </Button>
          ) : null}
          {ended ? (
            <>
              <Button
                variant="outline"
                onClick={() => {
                  flow.dismiss();
                }}
              >
                Close
              </Button>
              <Button
                ref={retry}
                onClick={() => {
                  flow.retry();
                }}
              >
                Try again
              </Button>
            </>
          ) : null}
          {connected ? (
            <Button
              ref={done}
              onClick={() => {
                flow.dismiss();
              }}
            >
              Done
            </Button>
          ) : null}
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}

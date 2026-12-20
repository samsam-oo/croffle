import { Copy, ExternalLink } from "lucide-react";
import {
  useEffect,
  useId,
  useRef,
  useState,
  useSyncExternalStore,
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
import { LoginFlow, type View } from "./login";
import { SIGN_IN_ACTIONS, SIGN_IN_NAMES } from "./names";

const WAITING =
  "Waiting for sign-in. Open the page, sign in there, then come back.";
const REFUSED =
  "The browser refused to copy. Select the text and copy it yourself.";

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
      if (view.sending) {
        return "Checking the code…";
      }
      return provider === "claude"
        ? `${WAITING} Then paste the code it shows.`
        : WAITING;
    case "stopping":
      return "Stopping sign-in…";
    case "cancelled":
      return "Sign-in cancelled.";
    case "failed":
      return "";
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
 * The waiting sign-in: the official page as a button and as text to copy,
 * the Codex device code in large type, and the masked field for the code a
 * Claude sign-in page shows. Copy buttons exist only where the browser
 * offers the clipboard (HTTPS or localhost); otherwise a tap selects the
 * text for the device's own copy menu.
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
  const linkField = useRef<HTMLInputElement>(null);
  const codeText = useRef<HTMLParagraphElement>(null);
  const [pageCode, setPageCode] = useState("");
  const [notice, setNotice] = useState("");
  const canCopy = window.isSecureContext && "clipboard" in navigator;
  const { url, code, sending, problem } = view;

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
      {url === null ? null : (
        <div className="flex flex-col gap-2">
          <a
            href={url}
            target="_blank"
            rel="noreferrer noopener"
            referrerPolicy="no-referrer"
            className={cn(buttonVariants({ variant: "default" }), "w-full")}
          >
            <ExternalLink aria-hidden="true" className="size-4" />
            Open sign-in page
          </a>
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
              className="font-mono"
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
                text-3xl font-semibold tracking-wide text-foreground select-all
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
          <div className="flex gap-2">
            <Input
              id={pageCodeId}
              type="password"
              value={pageCode}
              autoComplete="off"
              autoCapitalize="none"
              autoCorrect="off"
              spellCheck={false}
              enterKeyHint="send"
              disabled={sending}
              onChange={(event) => {
                setPageCode(event.target.value);
              }}
            />
            <Button type="submit" disabled={sending}>
              Submit code
            </Button>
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
 * Signs in one AI account: a new one named `label` when `accountId` is
 * omitted, else the given one. Mounting it opens it and starts the sign-in
 * at once; the parent unmounts it in `onClose`. `onConnected` runs once,
 * always before `onClose`. Closing before the sign-in finished cancels it
 * and removes a new account that never signed in; an existing account is
 * kept as it is.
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
  const done = useRef<HTMLButtonElement>(null);
  const connected = view.step === "connected";
  useEffect(() => {
    if (connected) done.current?.focus();
  }, [connected]);

  const ended = view.step === "cancelled" || view.step === "failed";
  return (
    <Dialog
      open
      onOpenChange={(open) => {
        if (!open) flow.dismiss();
      }}
    >
      <DialogContent
        closeLabel="Close sign-in"
        onPointerDownOutside={(event) => {
          // A stray tap must not end a sign-in in progress.
          event.preventDefault();
        }}
      >
        <DialogHeader>
          <DialogTitle>{SIGN_IN_ACTIONS[provider]}</DialogTitle>
          <DialogDescription>
            {`Account ${label}. You sign in on the provider's own page; the sign-in stays on this engine.`}
          </DialogDescription>
        </DialogHeader>
        <p
          role="status"
          className={cn(
            "text-sm text-foreground",
            connected && "text-xl font-semibold",
          )}
        >
          {status(view, provider)}
        </p>
        {view.step === "waiting" ? (
          <Waiting
            view={view}
            provider={provider}
            onSubmit={(code) => {
              flow.submit(code);
            }}
          />
        ) : null}
        {view.step === "failed" ? (
          <p role="alert" className="text-sm text-destructive">
            {view.problem}
          </p>
        ) : null}
        <DialogFooter>
          {view.step === "creating" ||
          view.step === "starting" ||
          view.step === "waiting" ? (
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

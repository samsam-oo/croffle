import { ChevronDown } from "lucide-react";
import { useId, useState, type ReactNode, type SubmitEvent } from "react";

import { inAndroidApp } from "../../android";
import { inDesktopApp } from "../../desktop";
import { inIosApp } from "../../ios";
import { canChangeServer, useServerSetup } from "../../server";
import { Button, Input } from "../../ui";
import { Problem } from "../settings/Problem";
import { CroffleMark } from "../shell/CroffleMark";
import { OpeningLink } from "./LinkEntry";
import { PairingScanner } from "./PairingScanner";

/**
 * The server this device is about to pair with, and the way to another one.
 * Not while pairing: leaving then could use up the link without a key.
 */
function CurrentServer({ pairing }: { readonly pairing: boolean }) {
  const { open, problem } = useServerSetup();
  return (
    <div role="group" aria-label="Server" className="flex flex-col gap-2">
      <div className="flex flex-wrap items-center gap-x-4 gap-y-2">
        <div className="flex min-w-0 flex-1 basis-1/2 flex-col gap-1 text-sm">
          <p className="font-medium text-foreground">Current server</p>
          <p className="wrap-break-word text-muted-foreground">
            {window.location.origin}
          </p>
        </div>
        <Button variant="outline" size="sm" disabled={pairing} onClick={open}>
          Change server…
        </Button>
      </div>
      {problem === null ? null : (
        <p role="alert" className="text-sm text-destructive">
          {problem}
        </p>
      )}
    </div>
  );
}

/** An address identifies the server. Only a link grants access. */
export function PairingPage({
  pairing,
  error,
  connecting,
  onPair,
  corner,
}: {
  readonly pairing: boolean;
  readonly error: string | null;
  /** An app's connection request waits on this page until it is paired. */
  readonly connecting: boolean;
  readonly onPair: (input: string) => void;
  /** Shown in the top right corner; scrolls with the page, off its text. */
  readonly corner: ReactNode;
}) {
  const [paste, setPaste] = useState<"initial" | "open" | "closed">("initial");
  const changeable = canChangeServer();
  const inApp = inAndroidApp() || changeable || inDesktopApp();
  // Opening the link elsewhere would pair a browser instead of the app, or
  // leave behind the connection request this tab is holding.
  const manual = inApp || connecting;
  const showForm = manual || paste === "open";
  const keyPlace = inAndroidApp()
    ? "encrypted on this device"
    : inIosApp()
      ? "in Keychain"
      : "on this computer";
  const keyNotice = inApp
    ? `This app keeps its device key ${keyPlace} until you disconnect or revoke it.`
    : "This browser keeps its device key until you disconnect or revoke it.";

  return (
    <main
      className="
        relative flex min-h-0 min-w-0 flex-1 overflow-y-auto edge-top edge-right
        edge-bottom edge-left px-6 py-12
      "
    >
      <div
        className="
          m-auto flex w-full pairing-width flex-col gap-6
          motion-safe:animate-rise-in
        "
      >
        {pairing ? (
          <OpeningLink />
        ) : (
          <>
            <CroffleMark />
            <div className="flex flex-col gap-2">
              <h1 className="text-2xl font-semibold tracking-tight">
                Sign in to croffle
              </h1>
              {changeable ? null : (
                <p className="text-sm wrap-anywhere text-muted-foreground">
                  {window.location.origin}
                </p>
              )}
            </div>
            {manual ? (
              <p className="text-base text-muted-foreground">
                {connecting
                  ? "An app wants to connect to one of your bots. Scan your pairing code or paste your link here first, then decide."
                  : "Scan a pairing code or paste your sign-up or pairing link to sign in to this app."}
              </p>
            ) : (
              <div className="flex flex-col gap-2">
                <p className="text-base font-medium">
                  Open your sign-up link in this browser to create your account.
                </p>
                <p className="text-sm text-muted-foreground">
                  Need a link? Ask an admin for an invitation. If you already
                  have an account, choose <strong>Pair another device</strong>{" "}
                  on a signed-in device, then scan the code or paste the link
                  here.
                </p>
              </div>
            )}
            {showForm ? null : <Problem>{error}</Problem>}
            {manual || paste !== "open" ? (
              <PairingScanner keyNotice={keyNotice} onPair={onPair}>
                {manual ? null : (
                  <Button
                    className="flex-1"
                    variant="secondary"
                    autoFocus={paste === "closed"}
                    onClick={() => {
                      setPaste("open");
                    }}
                  >
                    Paste a link
                  </Button>
                )}
              </PairingScanner>
            ) : null}
            {showForm ? (
              <LinkForm
                error={error}
                onPair={onPair}
                keyNotice={keyNotice}
                close={
                  manual
                    ? null
                    : () => {
                        setPaste("closed");
                      }
                }
              />
            ) : null}
            <ServerSetup manual={manual} />
          </>
        )}
        {changeable ? <CurrentServer pairing={pairing} /> : null}
      </div>
      <div className="absolute top-3 right-3">{corner}</div>
    </main>
  );
}

function ServerSetup({ manual }: { readonly manual: boolean }) {
  const android = inAndroidApp();
  return (
    <details className="group text-sm text-muted-foreground">
      <summary
        className="
          flex min-h-8 cursor-pointer list-none items-center gap-1 rounded-md
          font-medium
          hover:text-foreground
          focus-visible:outline-2 focus-visible:outline-offset-2
          focus-visible:outline-ring
          pointer-coarse:min-h-11
        "
      >
        <ChevronDown
          aria-hidden="true"
          className="
            size-4 -rotate-90
            group-open:rotate-0
          "
        />
        Server setup
      </summary>
      <div className="flex flex-col gap-3 pt-2">
        <p>
          To set up the first owner or pair another device for that account, run
          this on the engine host:
        </p>
        <code
          className="
            rounded-xl bg-surface-sunken px-4 py-3 font-mono text-sm
            wrap-break-word text-foreground
          "
        >
          croffle-engine pair device{" "}
          {android ? window.location.origin : "<engine-origin>"}
        </code>
        <p>
          {android ? null : (
            <>
              Replace <code>{"<engine-origin>"}</code> with the server address
              shown here, including the scheme and port.{" "}
            </>
          )}
          {manual
            ? "Then paste the printed link above."
            : "Then open the printed link in this browser."}{" "}
          Keep it private. It works once, for five minutes.
        </p>
      </div>
    </details>
  );
}

/** The engine connection validates both the format and the origin. */
function LinkForm({
  error,
  onPair,
  keyNotice,
  close,
}: {
  readonly error: string | null;
  readonly onPair: (input: string) => void;
  readonly keyNotice: string;
  readonly close: (() => void) | null;
}) {
  const [value, setValue] = useState("");
  const [missing, setMissing] = useState(false);
  const fieldId = useId();
  const hintId = useId();
  const errorId = useId();
  const problem = missing ? "Paste a pairing link or token first." : error;

  const submit = (event: SubmitEvent<HTMLFormElement>) => {
    event.preventDefault();
    const input = value.trim();
    if (input.length === 0) {
      setMissing(true);
      return;
    }
    // The token is single-use; do not keep it in the field after submitting.
    setValue("");
    onPair(input);
  };

  return (
    <form noValidate onSubmit={submit} className="flex flex-col gap-4">
      <div className="flex flex-col gap-2">
        <label
          htmlFor={fieldId}
          className="text-sm font-medium text-foreground"
        >
          Pairing link or token
        </label>
        <Input
          id={fieldId}
          value={value}
          autoFocus={close !== null}
          autoComplete="off"
          autoCapitalize="none"
          autoCorrect="off"
          spellCheck={false}
          aria-invalid={problem === null ? undefined : true}
          aria-describedby={problem === null ? hintId : `${errorId} ${hintId}`}
          onChange={(event) => {
            setValue(event.target.value);
            setMissing(false);
          }}
        />
        <Problem id={errorId}>{problem}</Problem>
        <p id={hintId} className="text-xs text-muted-foreground">
          Links work once and expire after five minutes. {keyNotice}
        </p>
      </div>
      <div className="flex flex-wrap gap-3">
        <Button type="submit" className="flex-1">
          Pair device
        </Button>
        {close === null ? null : (
          <Button variant="outline" onClick={close}>
            Cancel
          </Button>
        )}
      </div>
    </form>
  );
}

import { useId, useState, type ReactNode, type SubmitEvent } from "react";
import { inAndroidApp } from "../../android";
import { inIosApp } from "../../ios";
import { canChangeServer, useServerSetup } from "../../server";
import { CroffleMark } from "../shell/CroffleMark";
import { Button, Input } from "../../ui";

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

/**
 * Shown while this browser or app holds no device key. The field takes a
 * pairing link (`…/#pair=<token>`) or the bare token; the engine connection
 * checks the format and the origin.
 */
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
  const [value, setValue] = useState("");
  const [missing, setMissing] = useState(false);
  const fieldId = useId();
  const hintId = useId();
  const errorId = useId();

  const problem = missing ? "Paste a pairing link or token first." : error;
  const android = inAndroidApp();
  const changeable = canChangeServer();
  const inApp = android || changeable;
  const host = inApp ? "this app" : "this browser";
  const keyPlace = android
    ? "encrypted on this device"
    : inIosApp()
      ? "in Keychain"
      : "on this computer";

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
    <main
      className="
        relative flex min-h-0 min-w-0 flex-1 overflow-y-auto edge-top edge-right
        edge-bottom edge-left px-6 py-12
      "
    >
      <div
        className="
          m-auto flex w-full pairing-width flex-col gap-10
          motion-safe:animate-rise-in
        "
      >
        <div className="flex flex-col items-start gap-6">
          <CroffleMark />
          <div className="flex flex-col gap-2">
            <h1 className="text-2xl font-semibold tracking-tight">
              Pair this device
            </h1>
            <p className="text-base text-muted-foreground">
              {connecting
                ? `An app wants to connect to one of your bots. Pair ${host} first, then decide here.`
                : `Connect ${host} to your croffle engine.`}
            </p>
          </div>
        </div>
        <div className="flex flex-col gap-3">
          <p className="text-sm font-medium text-foreground">
            Paste your invitation or a pairing link from another device. To set
            up the owner account or pair another device for that account, run
            this on the engine host:
          </p>
          <code
            className="
              rounded-xl bg-surface-sunken px-4 py-3 font-mono text-sm
              wrap-break-word text-foreground
            "
          >
            croffle-engine pair device{" "}
            {android ? (
              window.location.origin
            ) : (
              <span className="whitespace-nowrap">{"<engine-origin>"}</span>
            )}
          </code>
          <p className="text-sm text-muted-foreground">
            {android ? null : (
              <>
                Replace{" "}
                <code className="font-mono whitespace-nowrap">
                  {"<engine-origin>"}
                </code>{" "}
                with the address you use to open croffle, including the scheme,
                host, and port.{" "}
              </>
            )}
            Then{" "}
            {connecting
              ? "paste the printed link below; this page holds the app's request."
              : inApp
                ? // Opened, it would pair the web browser instead.
                  "paste the printed link below."
                : "open the printed link on this device, or paste it below."}{" "}
            On a new server, the link lets you sign up as the owner. Choose a
            username and display name to create your account and pair this
            device.
          </p>
        </div>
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
              autoComplete="off"
              autoCapitalize="none"
              autoCorrect="off"
              spellCheck={false}
              disabled={pairing}
              aria-invalid={problem === null ? undefined : true}
              aria-describedby={
                problem === null ? hintId : `${errorId} ${hintId}`
              }
              onChange={(event) => {
                setValue(event.target.value);
                setMissing(false);
              }}
            />
            {problem === null ? null : (
              <p
                id={errorId}
                role="alert"
                className="
                  text-sm text-destructive
                  motion-safe:animate-fade-in
                "
              >
                {problem}
              </p>
            )}
            <p id={hintId} className="text-xs text-muted-foreground">
              Links work once and expire after five minutes.{" "}
              {inApp
                ? `This app keeps its device key ${keyPlace} until you disconnect or revoke it.`
                : "This browser keeps its device key until you disconnect or revoke it."}
            </p>
          </div>
          <div role="status" className="sr-only">
            {pairing ? "Pairing…" : ""}
          </div>
          <Button type="submit" disabled={pairing} className="w-full">
            {pairing ? "Pairing…" : "Pair device"}
          </Button>
        </form>
        {changeable ? <CurrentServer pairing={pairing} /> : null}
      </div>
      {/* After the form in focus order. */}
      <div className="absolute top-3 right-3">{corner}</div>
    </main>
  );
}

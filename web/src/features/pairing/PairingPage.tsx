import { useId, useState, type SubmitEvent } from "react";
import { CroffleMark } from "../shell/CroffleMark";
import { Button, Input } from "../../ui";

/**
 * Shown while this browser holds no device key. The field takes a pairing
 * link (`…/#pair=<token>`) or the bare token; the engine connection checks
 * the format and the origin.
 */
export function PairingPage({
  pairing,
  error,
  connecting,
  onPair,
}: {
  readonly pairing: boolean;
  readonly error: string | null;
  /** An app's connection request waits on this page until it is paired. */
  readonly connecting: boolean;
  readonly onPair: (input: string) => void;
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
    <main className="flex min-h-0 min-w-0 flex-1 overflow-y-auto px-6 py-12">
      <div className="m-auto flex w-full pairing-width flex-col gap-10">
        <div className="flex flex-col items-start gap-6">
          <CroffleMark />
          <div className="flex flex-col gap-2">
            <h1 className="text-2xl font-semibold tracking-tight">
              Pair this device
            </h1>
            <p className="text-base text-muted-foreground">
              {connecting
                ? "An app wants to connect to one of your bots. Pair this browser first, then decide here."
                : "Connect this browser to your croffle engine."}
            </p>
          </div>
        </div>
        <div className="flex flex-col gap-3">
          <p className="text-sm font-medium text-foreground">
            On the engine host, run
          </p>
          <code
            className="
              rounded-xl bg-surface-sunken px-4 py-3 font-mono text-sm
              wrap-break-word text-foreground
            "
          >
            {"croffle-engine pair device <engine-origin>"}
          </code>
          <p className="text-sm text-muted-foreground">
            Replace <code className="font-mono">{"<engine-origin>"}</code> with
            the address you use to open croffle, including the scheme, host, and
            port. Then{" "}
            {connecting
              ? "paste the printed link below; this page holds the app's request."
              : "open the printed link on this device, or paste it below."}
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
              <p id={errorId} role="alert" className="text-sm text-destructive">
                {problem}
              </p>
            )}
            <p id={hintId} className="text-xs text-muted-foreground">
              Links work once and expire after five minutes. This browser keeps
              its device key until you disconnect or revoke it.
            </p>
          </div>
          <div role="status" className="sr-only">
            {pairing ? "Pairing…" : ""}
          </div>
          <Button type="submit" disabled={pairing} className="w-full">
            {pairing ? "Pairing…" : "Pair device"}
          </Button>
        </form>
      </div>
    </main>
  );
}

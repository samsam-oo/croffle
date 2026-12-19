import { Link2 } from "lucide-react";
import { useId, useState, type SubmitEvent } from "react";
import {
  Button,
  Card,
  CardContent,
  CardDescription,
  CardHeader,
  CardTitle,
  Input,
} from "../../ui";

/**
 * Shown while this browser holds no device key. The field takes a pairing
 * link (`…/#pair=<token>`) or the bare token; the engine connection checks
 * the format and the origin.
 */
export function PairingPage({
  pairing,
  error,
  onPair,
}: {
  readonly pairing: boolean;
  readonly error: string | null;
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
    <main className="flex flex-1 items-center justify-center p-4">
      <Card
        className="
          w-full
          sm:w-2/3
          md:w-1/2
          lg:w-1/3
        "
      >
        <CardHeader>
          <span
            aria-hidden="true"
            className="
              mb-2 flex h-10 w-10 items-center justify-center rounded-md border
              border-border bg-background text-foreground
            "
          >
            <Link2 className="size-5" />
          </span>
          <CardTitle>
            <h1 className="text-lg">Pair this device</h1>
          </CardTitle>
          <CardDescription className="flex flex-col gap-2">
            <span>On the engine host, run:</span>
            <code
              className="
                rounded-md border border-border bg-background px-2 py-1
                font-mono break-all text-foreground
              "
            >
              {"croffle-engine pair device <engine-origin>"}
            </code>
            <span>
              Replace <code className="font-mono">{"<engine-origin>"}</code>{" "}
              with the address you use to open croffle, with the same scheme,
              host, and port. Open the printed link on this device, or paste it
              below.
            </span>
          </CardDescription>
        </CardHeader>
        <CardContent>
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
              <p id={hintId} className="text-xs text-muted-foreground">
                Links work once and expire after five minutes. This browser
                keeps its device key until you disconnect or revoke it.
              </p>
            </div>
            {problem === null ? null : (
              <p
                id={errorId}
                role="alert"
                className="
                  rounded-md border border-destructive/20 bg-destructive/10 px-3
                  py-2 text-sm text-destructive
                "
              >
                {problem}
              </p>
            )}
            <div role="status" className="sr-only">
              {pairing ? "Pairing…" : ""}
            </div>
            <Button type="submit" disabled={pairing}>
              {pairing ? "Pairing…" : "Pair device"}
            </Button>
          </form>
        </CardContent>
      </Card>
    </main>
  );
}

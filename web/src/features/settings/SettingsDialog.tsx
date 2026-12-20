import { Settings } from "lucide-react";
import {
  useEffect,
  useId,
  useState,
  type ReactNode,
  type SubmitEvent,
} from "react";

import {
  Button,
  Checkbox,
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
import { AiSection } from "../ai/AiSection";
import type { Bot } from "../connection";
import * as api from "./api";
import { REPORT_CONTENTS } from "./TelemetryNotice";
import type { Telemetry } from "./useTelemetry";

/** One-use OLLO code shape the engine accepts. */
const CODE = /^[A-Za-z0-9_-]{1,128}$/u;

function hostedMessage(error: unknown): string {
  switch (error instanceof api.ServiceError ? error.code : "") {
    case "forbidden":
      return "The code was rejected. Get a new code and try again.";
    case "invalid":
      return "Enter the code exactly as shown: letters, digits, - and _.";
    case "conflict":
      return "Already logged in.";
    case "limited":
      return "Too many attempts. Wait a moment and try again.";
    default:
      return "OLLO is unavailable right now. Everything else keeps working.";
  }
}

function Section({
  id,
  title,
  children,
}: {
  readonly id: string;
  readonly title: string;
  readonly children: ReactNode;
}) {
  return (
    <section aria-labelledby={id} className="flex flex-col gap-2">
      <h3 id={id} className="text-sm font-semibold text-foreground">
        {title}
      </h3>
      {children}
    </section>
  );
}

function Problem({ children }: { readonly children: string | null }) {
  return children === null ? null : (
    <p role="alert" className="text-sm text-destructive">
      {children}
    </p>
  );
}

function TelemetrySection({ telemetry }: { readonly telemetry: Telemetry }) {
  const { state } = telemetry;
  return (
    <Section id="settings-telemetry" title="Usage and crash reports">
      {state === null ? (
        <p className="text-sm text-foreground">
          Not available from this engine. Nothing is sent.
        </p>
      ) : (
        <>
          <Checkbox
            label="Send usage and crash reports"
            checked={state.asked && state.enabled}
            disabled={telemetry.saving}
            onCheckedChange={telemetry.choose}
          />
          <p className="text-sm text-foreground">
            {REPORT_CONTENTS} The choice applies to every paired device.
            {state.configured
              ? ""
              : " This engine has no report endpoint, so nothing is sent."}
          </p>
        </>
      )}
      <Problem>
        {telemetry.failed ? "Could not save the choice. Try again." : null}
      </Problem>
    </Section>
  );
}

/**
 * Optional OLLO login. The code is typed into a masked field, sent once,
 * and cleared at once; it is never stored or shown again.
 */
function HostedSection({ engineKey }: { readonly engineKey: string }) {
  const fieldId = useId();
  const [state, setState] = useState<api.HostedState | null>(null);
  const [missing, setMissing] = useState(false);
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);
  const [code, setCode] = useState("");

  useEffect(() => {
    let current = true;
    api.getHosted(engineKey).then(
      (fresh) => {
        if (current) setState(fresh);
      },
      () => {
        if (current) setMissing(true);
      },
    );
    return () => {
      current = false;
    };
  }, [engineKey]);

  const run = (call: Promise<api.HostedState>) => {
    setBusy(true);
    setProblem(null);
    call.then(
      (fresh) => {
        setState(fresh);
        setBusy(false);
      },
      (error: unknown) => {
        setProblem(hostedMessage(error));
        setBusy(false);
      },
    );
  };
  const submit = (event: SubmitEvent<HTMLFormElement>) => {
    event.preventDefault();
    const entered = code.trim();
    setCode("");
    if (!CODE.test(entered)) {
      setProblem(hostedMessage(new api.ServiceError("invalid")));
      return;
    }
    run(api.login(engineKey, entered));
  };

  let body: ReactNode;
  if (missing) {
    body = "Not available from this engine.";
  } else if (state === null) {
    body = "Checking…";
  } else if (!state.configured) {
    body = "Not set up on this engine. croffle works fully without it.";
  }
  return (
    <Section id="settings-hosted" title="OLLO account (optional)">
      {body !== undefined || state === null ? (
        <p className="text-sm text-foreground">{body}</p>
      ) : state.loggedIn ? (
        <div className="flex flex-wrap items-center gap-2">
          <p className="mr-auto text-sm text-foreground">
            Logged in. Approval requests send a generic push notification.
          </p>
          <Button
            variant="outline"
            disabled={busy}
            onClick={() => {
              run(api.logout(engineKey));
            }}
          >
            Log out
          </Button>
        </div>
      ) : (
        <form noValidate onSubmit={submit} className="flex flex-col gap-2">
          <label htmlFor={fieldId} className="text-sm text-foreground">
            One-time code
          </label>
          <div className="flex gap-2">
            <Input
              id={fieldId}
              type="password"
              value={code}
              autoComplete="off"
              autoCapitalize="none"
              autoCorrect="off"
              spellCheck={false}
              disabled={busy}
              onChange={(event) => {
                setCode(event.target.value);
              }}
            />
            <Button type="submit" disabled={busy}>
              Log in
            </Button>
          </div>
          <p className="text-xs text-foreground">
            Optional. Logging in only sends a generic push notice when an
            approval is waiting; no messages, devices, or keys.
          </p>
        </form>
      )}
      <Problem>{problem}</Problem>
    </Section>
  );
}

/**
 * Engine-wide choices: usage and crash reports, the AI of each bot and the
 * engine's AI accounts, and the optional OLLO login.
 */
export function SettingsDialog({
  telemetry,
  engineKey,
  bots,
  aiRevision,
  botId,
  onAccountsChanged,
}: {
  readonly telemetry: Telemetry;
  readonly engineKey: string;
  readonly bots: readonly Bot[];
  /** Cursor of the newest AI setting change seen; a change reloads them. */
  readonly aiRevision: bigint;
  /** The bot the chat shows: chosen first, and the bot a sign-in is for. */
  readonly botId?: number | undefined;
  /** Called after the accounts changed here, so other views reload. */
  readonly onAccountsChanged?: (() => void) | undefined;
}) {
  return (
    <Dialog
      onOpenChange={(open) => {
        // Show the engine's current choice, which any device may change.
        if (open) telemetry.refresh();
      }}
    >
      <DialogTrigger asChild>
        <Button variant="ghost" size="icon" aria-label="Settings">
          <Settings aria-hidden="true" className="size-4" />
        </Button>
      </DialogTrigger>
      <DialogContent>
        <DialogHeader>
          <DialogTitle>Settings</DialogTitle>
          <DialogDescription>
            Choices for this engine. croffle works the same with every option
            off.
          </DialogDescription>
        </DialogHeader>
        <div className="flex flex-col gap-5">
          <TelemetrySection telemetry={telemetry} />
          <Section id="settings-ai" title="AI engines">
            <AiSection
              engineKey={engineKey}
              bots={bots}
              revision={aiRevision}
              botId={botId}
              onAccountsChanged={onAccountsChanged}
            />
          </Section>
          <HostedSection engineKey={engineKey} />
        </div>
        <DialogFooter>
          <DialogClose asChild>
            <Button variant="secondary">Done</Button>
          </DialogClose>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}

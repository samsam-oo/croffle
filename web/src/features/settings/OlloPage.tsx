import { useEffect, useState, type ReactNode, type SubmitEvent } from "react";

import {
  Badge,
  Button,
  Input,
  SettingsGroup,
  SettingsPage,
  SettingsRow,
  SettingsSection,
} from "../../ui";
import * as api from "./api";
import { Problem } from "./Problem";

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

/**
 * Optional OLLO login. The code is typed into a masked field, sent once,
 * and cleared at once; it is never stored or shown again.
 */
export function OlloPage({ engineKey }: { readonly engineKey: string }) {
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

  let label = "OLLO login";
  let description: string;
  let control: ReactNode;
  if (missing) {
    description = "Not available from this engine.";
    control = <Badge variant="secondary">Unavailable</Badge>;
  } else if (state === null) {
    description = "Checking the login…";
    control = <Badge variant="secondary">Checking</Badge>;
  } else if (!state.configured) {
    description = "Not set up on this engine. croffle works fully without it.";
    control = <Badge variant="secondary">Not set up</Badge>;
  } else if (state.loggedIn) {
    description =
      "Logged in. Approval requests send a generic push notification.";
    control = (
      <Button
        variant="outline"
        size="sm"
        disabled={busy}
        onClick={() => {
          run(api.logout(engineKey));
        }}
      >
        Log out
      </Button>
    );
  } else {
    label = "One-time code";
    description = "Get a code from OLLO. It is sent once and never stored.";
    control = (
      <form noValidate onSubmit={submit} className="flex gap-2">
        <Input
          aria-label="One-time code"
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
        <Button type="submit" size="sm" disabled={busy}>
          Log in
        </Button>
      </form>
    );
  }

  return (
    <SettingsPage
      title="OLLO"
      description="Optional push notices when an approval is waiting. croffle works fully without it."
    >
      <SettingsSection
        title="Account"
        description="Logging in only sends a generic push notice when an approval is waiting; no messages, devices, or keys."
      >
        <SettingsGroup>
          <SettingsRow
            id="ollo"
            label={label}
            description={description}
            control={control}
          />
        </SettingsGroup>
        <Problem>{problem}</Problem>
      </SettingsSection>
    </SettingsPage>
  );
}

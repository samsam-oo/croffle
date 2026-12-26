import { Check, Info, TriangleAlert } from "lucide-react";
import { useId, type ReactNode } from "react";

import { Button, cn } from "../../ui";
import { Problem } from "../settings/Problem";
import {
  unsettled,
  type DriverState,
  type ScreenSetupControl,
  type SetupAction,
} from "./macScreen";

/** Where the app's own "Get Cua Driver" leads, to type in without it. */
const DRIVER_PAGE = "cua.ai/docs/cua-driver/quickstart";

const RESTART = "Restart the node so that bots can use Cua Driver.";

const list = new Intl.ListFormat("en", { type: "conjunction" });

const TONES = {
  ready: { icon: Check, color: "text-success" },
  missing: { icon: TriangleAlert, color: "text-warning" },
  open: { icon: Info, color: "text-muted-foreground" },
} as const;

type Tone = keyof typeof TONES;

/** What to do where the app could not open it. */
const REFUSED: Readonly<Record<SetupAction, string>> = {
  recording:
    "Couldn't open it. Go to System Settings → Privacy & Security → Screen Recording.",
  accessibility:
    "Couldn't open it. Go to System Settings → Privacy & Security → Accessibility.",
  driver:
    "Couldn't open Cua Driver. Open it from Applications, then come back.",
  install: `Couldn't open the page. Go to ${DRIVER_PAGE} in your browser.`,
};

interface DriverRow {
  readonly tone: Tone;
  readonly detail: string;
  /** What to do; for `install`, what comes before going on. */
  readonly hint?: string;
  readonly button?: { readonly label: string; readonly action: SetupAction };
}

const DRIVER_ROWS: Readonly<Record<DriverState, DriverRow>> = {
  missing: {
    tone: "missing",
    detail: "Bots need Cua Driver, which is not installed",
    hint: "Put CuaDriver in Applications",
    button: { label: "Get Cua Driver", action: "install" },
  },
  invalid: {
    tone: "missing",
    detail: "The installed Cua Driver could not be verified",
    hint: "Replace CuaDriver in Applications with the official app",
    button: { label: "Get Cua Driver", action: "install" },
  },
  outdated: {
    tone: "missing",
    detail: "The installed Cua Driver is too old",
    hint: "Update it to 0.78.0 or later",
    button: { label: "Update Cua Driver", action: "install" },
  },
  custom: {
    tone: "open",
    detail: "Your own driver, set with CROFFLE_CUA_DRIVER",
    hint: "Check its macOS access yourself.",
  },
  available: {
    tone: "open",
    detail:
      "Installed · Needs Screen Recording and Accessibility for Cua Driver",
    button: { label: "Check access", action: "driver" },
  },
  needs_permissions: {
    tone: "missing",
    detail: "Off · Screen Recording and Accessibility for Cua Driver",
    button: { label: "Allow", action: "driver" },
  },
  ready: {
    tone: "ready",
    detail: "Ready · Screen Recording and Accessibility for Cua Driver",
  },
  unknown: { tone: "open", detail: "Cua Driver could not be checked" },
};

/** One thing the screen is for: whether it works, and what it needs. */
function Row({
  name,
  tone,
  detail,
  hint,
  problem,
  button,
}: {
  readonly name: string;
  readonly tone: Tone;
  readonly detail: string;
  readonly hint: string | null;
  readonly problem: string | null;
  readonly button: ReactNode;
}) {
  const { icon: Icon, color } = TONES[tone];
  return (
    <li className="flex min-w-0 items-center gap-3 text-sm">
      <Icon aria-hidden="true" className={cn("size-4 shrink-0", color)} />
      <div className="min-w-0 flex-1 wrap-break-word">
        <p className="font-medium text-foreground">{name}</p>
        <p className="text-muted-foreground">{detail}</p>
        {hint === null ? null : <p className="text-foreground">{hint}</p>}
        <Problem>{problem}</Problem>
      </div>
      {button}
    </li>
  );
}

/** What to do by hand, without an app that can tell or open anything. */
function ManualSteps() {
  return (
    <ol className="flex list-decimal flex-col gap-1 pl-5 text-sm">
      <li className="wrap-break-word">
        For bots, put CuaDriver 0.78.0 or later in Applications. Get it at{" "}
        <span className="select-all">{DRIVER_PAGE}</span>.
      </li>
      <li>
        In System Settings → Privacy &amp; Security, turn on both croffle and
        CuaDriver under Screen Recording and under Accessibility. Add a missing
        one with +.
      </li>
      <li>Quit and reopen croffle.</li>
    </ol>
  );
}

function Rows({
  setup,
  running,
  disabled,
}: {
  readonly setup: ScreenSetupControl;
  readonly running: boolean;
  readonly disabled: boolean;
}) {
  const { status, pending, opened, refused, restart, act, check } = setup;
  if (status === null) return null;

  const button = (name: string, label: string, action: SetupAction) => {
    const busy = pending === action;
    return (
      <Button
        variant="outline"
        size="sm"
        aria-label={`${busy ? "Opening…" : label}: ${name}`}
        // Stays enabled meanwhile to keep the focus.
        aria-busy={busy}
        disabled={disabled || (pending !== null && !busy)}
        onClick={() => {
          act(action);
        }}
      >
        {busy ? "Opening…" : label}
      </Button>
    );
  };
  const grant = (
    name: string,
    allowed: boolean,
    access: string,
    action: SetupAction,
  ) => (
    <Row
      name={name}
      tone={allowed ? "ready" : "missing"}
      detail={`${allowed ? "Ready" : "Off"} · ${access} for croffle`}
      hint={
        !allowed && opened.includes(action)
          ? "Turn on croffle in System Settings. Already on? Quit and reopen croffle."
          : null
      }
      problem={!allowed && refused === action ? REFUSED[action] : null}
      button={allowed ? null : button(name, "Allow", action)}
    />
  );

  const driver = DRIVER_ROWS[status.driver];
  const step = driver.button;
  let hint = driver.hint ?? null;
  if (step?.action === "install") {
    hint = `${hint ?? ""}, then ${running ? "restart the node" : "come back"}.`;
  } else if (step !== undefined && opened.includes(step.action)) {
    hint =
      "Turn on CuaDriver under both Screen Recording and Accessibility in System Settings.";
  } else if (restart) {
    hint = RESTART;
  }
  let driverButton: ReactNode = null;
  if (step !== undefined) {
    driverButton = button("Computer Use", step.label, step.action);
  } else if (status.driver === "unknown") {
    driverButton = (
      <Button
        variant="outline"
        size="sm"
        aria-label="Check again: Computer Use"
        disabled={disabled || pending !== null}
        onClick={check}
      >
        Check again
      </Button>
    );
  }

  return (
    <ul
      aria-label="Screen on this Mac"
      aria-live="polite"
      className="flex min-w-0 flex-col gap-3"
    >
      {grant("Live view", status.recording, "Screen Recording", "recording")}
      {grant(
        "Take over",
        status.accessibility,
        "Accessibility",
        "accessibility",
      )}
      <Row
        name="Computer Use"
        tone={driver.tone}
        detail={driver.detail}
        hint={hint}
        problem={
          refused !== null && refused === step?.action ? REFUSED[refused] : null
        }
        button={driverButton}
      />
    </ul>
  );
}

/**
 * What macOS still has to allow for Screen, below the permissions while it is
 * selected. It never holds up the node: the other permissions work without
 * it, and so does each row without the others.
 */
export function ScreenSetup({
  setup,
  running,
  disabled,
}: {
  readonly setup: ScreenSetupControl;
  /** Whether the node runs, so that it has to restart to find a new driver. */
  readonly running: boolean;
  readonly disabled: boolean;
}) {
  const titleId = useId();
  const { support, status, failed, check } = setup;
  if (support === null) return null;
  return (
    <section
      aria-labelledby={titleId}
      data-slot="screen-setup"
      className="flex min-w-0 flex-col gap-2 border-t border-border pt-4"
    >
      <h3 id={titleId} className="text-sm font-medium text-foreground">
        Screen on this Mac
      </h3>
      {support === "manual" || failed ? (
        <>
          {failed ? (
            <Problem onRetry={check}>
              Could not check what macOS allows.
            </Problem>
          ) : null}
          <ManualSteps />
        </>
      ) : (
        <>
          <p className="text-sm text-muted-foreground">
            {status === null
              ? "Checking what macOS allows…"
              : "macOS allows croffle and Cua Driver separately."}
          </p>
          <Rows setup={setup} running={running} disabled={disabled} />
        </>
      )}
    </section>
  );
}

/**
 * For a node that is set up, what of its screen is not known to work, with
 * the way to the setup. Nothing while all of it does.
 */
export function ScreenNotice({
  setup: { support, status, failed, restart },
  disabled,
  onReview,
}: {
  readonly setup: ScreenSetupControl;
  readonly disabled: boolean;
  readonly onReview: () => void;
}) {
  if (support !== "app") return null;
  const names = status === null ? [] : unsettled(status);
  let text: string;
  if (failed) {
    text = "Could not check the screen setup.";
  } else if (names.length > 0) {
    text = `Check the screen setup: ${list.format(names)}.`;
  } else if (restart) {
    text = RESTART;
  } else {
    return null;
  }
  return (
    <div
      data-slot="screen-notice"
      className="flex min-w-0 items-center gap-3 text-sm"
    >
      <TriangleAlert
        aria-hidden="true"
        className="size-4 shrink-0 text-warning"
      />
      <p className="min-w-0 flex-1 text-foreground">{text}</p>
      <Button
        variant="outline"
        size="sm"
        disabled={disabled}
        onClick={onReview}
      >
        Set up screen
      </Button>
    </div>
  );
}

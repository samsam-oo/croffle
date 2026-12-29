import {
  CircleCheck,
  CircleDashed,
  Info,
  MonitorCog,
  TriangleAlert,
} from "lucide-react";
import { useId, type ReactNode, type Ref } from "react";

import { Button, cn } from "../../ui";
import { Problem } from "../settings/Problem";
import {
  lacksAccess,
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
  ready: { icon: CircleCheck, color: "text-success" },
  missing: { icon: CircleDashed, color: "text-warning" },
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
    detail: "Cua Driver isn’t installed",
    hint: "Put CuaDriver in Applications",
    button: { label: "Get Cua Driver", action: "install" },
  },
  invalid: {
    tone: "missing",
    detail: "Cua Driver couldn’t be verified",
    hint: "Replace CuaDriver in Applications with the official app",
    button: { label: "Get Cua Driver", action: "install" },
  },
  outdated: {
    tone: "missing",
    detail: "Cua Driver is out of date",
    hint: "Update it to 0.78.0 or later",
    button: { label: "Update Cua Driver", action: "install" },
  },
  custom: {
    tone: "open",
    detail: "Custom driver · CROFFLE_CUA_DRIVER",
    hint: "Check its permissions in System Settings.",
  },
  available: {
    tone: "open",
    detail: "Cua Driver installed · Permissions not checked",
    button: { label: "Check access", action: "driver" },
  },
  needs_permissions: {
    tone: "missing",
    detail: "Off · Screen Recording and Accessibility for Cua Driver",
    button: { label: "Allow", action: "driver" },
  },
  granted: {
    tone: "open",
    detail: "Cua Driver permissions granted · Screen capture not verified",
  },
  ready: {
    tone: "ready",
    detail: "Ready · Screen Recording and Accessibility for Cua Driver",
  },
  included: {
    tone: "ready",
    detail: "Ready · Screen Recording and Accessibility for croffle",
  },
  damaged: {
    tone: "missing",
    detail: "Off · Part of croffle is damaged",
    hint: "Reinstall croffle.",
  },
  unknown: { tone: "open", detail: "Cua Driver could not be checked" },
};

/** The driver inside croffle, until croffle has both permissions. */
const LACKS_ACCESS: DriverRow = {
  tone: "missing",
  detail: "Off · Needs both permissions above",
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
    <li className="flex min-w-0 items-start gap-2 px-2 py-2 text-sm">
      <Icon
        aria-hidden="true"
        className={cn("mt-0.5 size-4 shrink-0", color)}
      />
      <div className="flex min-w-0 flex-1 flex-col gap-1 wrap-anywhere">
        <div className="flex flex-wrap items-center gap-x-3 gap-y-1">
          <div className="min-w-0 grow basis-1/2">
            <p className="font-medium">{name}</p>
            <p className="text-xs text-muted-foreground">{detail}</p>
          </div>
          {button}
        </div>
        {hint === null ? null : <p className="text-xs">{hint}</p>}
        <Problem>{problem}</Problem>
      </div>
    </li>
  );
}

/** What to do by hand, without an app that can tell or open anything. */
function ManualSteps() {
  return (
    <ol
      className="
        flex list-decimal flex-col gap-2 rounded-lg bg-input py-3 pr-3 pl-8
        text-sm
        marker:text-muted-foreground
      "
    >
      <li className="wrap-anywhere">
        For bots, install CuaDriver 0.78.0 or later in Applications.
        <span className="block text-xs text-muted-foreground select-all">
          {DRIVER_PAGE}
        </span>
      </li>
      <li>
        In System Settings → Privacy &amp; Security, turn on both croffle and
        CuaDriver under Screen Recording and Accessibility. Use + to add a
        missing app.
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
  if (status === null) {
    return (
      <p className="rounded-lg bg-input p-3 text-sm text-muted-foreground">
        Checking what macOS allows…
      </p>
    );
  }

  const button = (
    name: string,
    label: string,
    action: SetupAction | "status",
  ) => {
    const busy = pending === action;
    return (
      <Button
        variant="secondary"
        size="sm"
        aria-label={`${busy ? "Opening…" : label}: ${name}`}
        // Stays enabled meanwhile to keep the focus.
        aria-busy={busy}
        disabled={disabled || (pending !== null && !busy)}
        onClick={() => {
          if (action === "status") check();
          else act(action);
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
    action: "recording" | "accessibility",
  ) => {
    const waiting = opened.includes(action);
    let next: ReactNode = null;
    if (!allowed) {
      next = waiting
        ? button(name, "Check again", "status")
        : button(name, "Allow", action);
    }
    return (
      <Row
        name={name}
        tone={allowed ? "ready" : "missing"}
        detail={`${allowed ? "Ready" : "Off"} · ${access} for croffle`}
        hint={
          waiting
            ? "Turn on croffle in System Settings. Already on? Quit and reopen croffle."
            : null
        }
        problem={refused === action ? REFUSED[action] : null}
        button={next}
      />
    );
  };

  const driver = lacksAccess(status)
    ? LACKS_ACCESS
    : DRIVER_ROWS[status.driver];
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
    driverButton = button("Computer Use", "Check again", "status");
  }

  return (
    <ul
      aria-label="Screen on this Mac"
      aria-live="polite"
      className="flex min-w-0 flex-col rounded-lg bg-input p-1"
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
  ref,
  setup,
  running,
  disabled,
}: {
  /** Where "Set up screen" lands in the access form. */
  readonly ref: Ref<HTMLElement>;
  readonly setup: ScreenSetupControl;
  /** Whether the node runs, so that it has to restart to find a new driver. */
  readonly running: boolean;
  readonly disabled: boolean;
}) {
  const titleId = useId();
  const { support, status, failed, check } = setup;
  if (support === null) return null;
  const complete =
    status !== null &&
    status.recording &&
    status.accessibility &&
    (status.driver === "ready" || status.driver === "granted") &&
    !setup.restart;
  return (
    <section
      ref={ref}
      tabIndex={-1}
      aria-labelledby={titleId}
      data-slot="screen-setup"
      className="
        flex min-w-0 flex-col gap-2 rounded-lg
        focus-visible:outline-2 focus-visible:outline-offset-2
        focus-visible:outline-ring
      "
    >
      <div className="flex flex-wrap items-center justify-between gap-2">
        <h3
          id={titleId}
          className="flex items-center gap-2 text-sm font-semibold"
        >
          <MonitorCog
            aria-hidden="true"
            className="size-4 text-muted-foreground"
          />
          Screen on this Mac
        </h3>
        {complete ? null : (
          <span className="text-xs text-muted-foreground">
            Can finish later
          </span>
        )}
      </div>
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
        <Rows setup={setup} running={running} disabled={disabled} />
      )}
    </section>
  );
}

/**
 * For a node that is set up, show only what still needs the user's help.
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
      className="
        flex min-w-0 flex-wrap items-center gap-2 rounded-lg bg-warning/10 px-3
        py-2 text-sm
      "
    >
      <div className="flex min-w-0 grow basis-1/2 items-start gap-2">
        <TriangleAlert
          aria-hidden="true"
          className="mt-0.5 size-4 shrink-0 text-warning"
        />
        <p>{text}</p>
      </div>
      <Button
        variant="secondary"
        size="sm"
        disabled={disabled}
        onClick={onReview}
      >
        Set up screen
      </Button>
    </div>
  );
}

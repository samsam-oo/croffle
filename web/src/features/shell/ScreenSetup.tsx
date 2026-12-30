import {
  CircleCheck,
  CircleDashed,
  Info,
  MonitorCog,
  TriangleAlert,
} from "lucide-react";
import { useId, type ReactNode, type Ref } from "react";

import { listFormat, t, type PlainKey } from "../../i18n";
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

const RESTART: PlainKey = "shell.screen.driver.restart";

const list = listFormat({ type: "conjunction" });

const TONES = {
  ready: { icon: CircleCheck, color: "text-success" },
  missing: { icon: CircleDashed, color: "text-warning" },
  open: { icon: Info, color: "text-muted-foreground" },
} as const;

type Tone = keyof typeof TONES;

/** What to do where the app could not open it. */
function refusal(action: SetupAction): string {
  switch (action) {
    case "recording":
      return t("shell.screen.refused.recording");
    case "accessibility":
      return t("shell.screen.refused.accessibility");
    case "driver":
      return t("shell.screen.refused.driver");
    case "install":
      return t("shell.screen.refused.install", { page: DRIVER_PAGE });
  }
}

interface DriverRow {
  readonly tone: Tone;
  readonly detail: PlainKey;
  /** What to do. */
  readonly hint?: PlainKey;
  /** The same while the node runs, which then has to restart. */
  readonly runningHint?: PlainKey;
  readonly button?: { readonly label: PlainKey; readonly action: SetupAction };
}

const DRIVER_ROWS: Readonly<Record<DriverState, DriverRow>> = {
  missing: {
    tone: "missing",
    detail: "shell.screen.driver.missing",
    hint: "shell.screen.driver.missing.back",
    runningHint: "shell.screen.driver.missing.restart",
    button: { label: "shell.screen.driver.get", action: "install" },
  },
  invalid: {
    tone: "missing",
    detail: "shell.screen.driver.invalid",
    hint: "shell.screen.driver.invalid.back",
    runningHint: "shell.screen.driver.invalid.restart",
    button: { label: "shell.screen.driver.get", action: "install" },
  },
  outdated: {
    tone: "missing",
    detail: "shell.screen.driver.outdated",
    hint: "shell.screen.driver.outdated.back",
    runningHint: "shell.screen.driver.outdated.restart",
    button: { label: "shell.screen.driver.update", action: "install" },
  },
  custom: {
    tone: "open",
    detail: "shell.screen.driver.custom",
  },
  available: {
    tone: "open",
    detail: "shell.screen.driver.available",
    button: { label: "shell.screen.checkAccess", action: "driver" },
  },
  needs_permissions: {
    tone: "missing",
    detail: "shell.screen.driver.needsPermissions",
    button: { label: "shell.screen.allow", action: "driver" },
  },
  granted: {
    tone: "open",
    detail: "shell.screen.driver.granted",
  },
  ready: {
    tone: "ready",
    detail: "shell.screen.driver.ready",
  },
  included: {
    tone: "ready",
    detail: "shell.screen.driver.included",
  },
  damaged: {
    tone: "missing",
    detail: "shell.screen.driver.damaged",
    hint: "shell.screen.driver.damaged.hint",
  },
  unknown: { tone: "open", detail: "shell.screen.driver.unknown" },
};

/** The driver inside croffle, until croffle has both permissions. */
const LACKS_ACCESS: DriverRow = {
  tone: "missing",
  detail: "shell.screen.driver.lacksAccess",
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
  readonly name: PlainKey;
  readonly tone: Tone;
  readonly detail: PlainKey;
  readonly hint: PlainKey | null;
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
            <p className="font-medium">{t(name)}</p>
            <p className="text-xs text-muted-foreground">{t(detail)}</p>
          </div>
          {button}
        </div>
        {hint === null ? null : <p className="text-xs">{t(hint)}</p>}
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
        {t("shell.screen.manual.install")}
        <span className="block text-xs text-muted-foreground select-all">
          {DRIVER_PAGE}
        </span>
      </li>
      <li>{t("shell.screen.manual.allow")}</li>
      <li>{t("shell.screen.manual.reopen")}</li>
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
        {t("shell.screen.checking")}
      </p>
    );
  }

  const button = (
    name: PlainKey,
    label: PlainKey,
    action: SetupAction | "status",
  ) => {
    const busy = pending === action;
    const text = t(busy ? "shell.screen.opening" : label);
    return (
      <Button
        variant="secondary"
        size="sm"
        aria-label={t("shell.screen.buttonOf", {
          action: text,
          name: t(name),
        })}
        // Stays enabled meanwhile to keep the focus.
        aria-busy={busy}
        disabled={disabled || (pending !== null && !busy)}
        onClick={() => {
          if (action === "status") check();
          else act(action);
        }}
      >
        {text}
      </Button>
    );
  };
  const grant = (
    name: PlainKey,
    allowed: boolean,
    action: "recording" | "accessibility",
  ) => {
    const waiting = opened.includes(action);
    let next: ReactNode = null;
    if (!allowed) {
      next = waiting
        ? button(name, "shell.screen.checkAgain", "status")
        : button(name, "shell.screen.allow", action);
    }
    return (
      <Row
        name={name}
        tone={allowed ? "ready" : "missing"}
        detail={`shell.screen.${action}.${allowed ? "ready" : "off"}`}
        hint={waiting ? "shell.screen.turnOn" : null}
        problem={refused === action ? refusal(action) : null}
        button={next}
      />
    );
  };

  const driver = lacksAccess(status)
    ? LACKS_ACCESS
    : DRIVER_ROWS[status.driver];
  const step = driver.button;
  let hint = (running ? driver.runningHint : undefined) ?? driver.hint ?? null;
  if (step?.action !== "install") {
    if (step !== undefined && opened.includes(step.action)) {
      hint = "shell.screen.driver.turnOn";
    } else if (restart) {
      hint = RESTART;
    }
  }
  let driverButton: ReactNode = null;
  if (step !== undefined) {
    driverButton = button("shell.screen.computerUse", step.label, step.action);
  } else if (status.driver === "unknown") {
    driverButton = button(
      "shell.screen.computerUse",
      "shell.screen.checkAgain",
      "status",
    );
  }

  return (
    <ul
      aria-label={t("shell.screen.title")}
      aria-live="polite"
      className="flex min-w-0 flex-col rounded-lg bg-input p-1"
    >
      {grant("shell.screen.liveView", status.recording, "recording")}
      {grant("shell.screen.takeOver", status.accessibility, "accessibility")}
      <Row
        name="shell.screen.computerUse"
        tone={driver.tone}
        detail={driver.detail}
        hint={hint}
        problem={
          refused !== null && refused === step?.action ? refusal(refused) : null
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
  const { support, failed, check } = setup;
  if (support === null) return null;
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
      <h3
        id={titleId}
        className="flex items-center gap-2 text-sm font-semibold"
      >
        <MonitorCog
          aria-hidden="true"
          className="size-4 text-muted-foreground"
        />
        {t("shell.screen.title")}
      </h3>
      {support === "manual" || failed ? (
        <>
          {failed ? (
            <Problem onRetry={check}>{t("shell.screen.macFailed")}</Problem>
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
    text = t("shell.screen.checkFailed");
  } else if (names.length > 0) {
    text = t("shell.screen.check", {
      names: list(names.map((name) => t(name))),
    });
  } else if (restart) {
    text = t(RESTART);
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
        {t("shell.screen.setUp")}
      </Button>
    </div>
  );
}

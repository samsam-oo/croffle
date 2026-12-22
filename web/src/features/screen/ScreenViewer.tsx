import { Hand, LogOut, RotateCw } from "lucide-react";
import {
  lazy,
  type SubmitEvent,
  Suspense,
  useEffect,
  useEffectEvent,
  useId,
  useRef,
  useState,
} from "react";

import { Button, cn, Input } from "../../ui";
import type { Step } from "./lifecycle";
import { MonitorFrame, Moire } from "./Monitor";
import {
  type Credential,
  openScreen,
  type ScreenPhase,
  type ScreenSession,
} from "./screen";
import {
  ViewerFrame,
  type ViewerProps,
  type ViewerStatus,
} from "./ViewerFrame";

/** How long the screen gets to show what a step led to, in ms. */
const SETTLE_MS = 500;

const STATUS: Record<ScreenPhase["kind"], ViewerStatus> = {
  loading: { label: "Loading viewer", tone: "pending" },
  connecting: { label: "Connecting", tone: "pending" },
  handshake: { label: "Starting screen", tone: "pending" },
  credentials: { label: "Login needed", tone: "attention" },
  live: { label: "Live", tone: "live" },
  ended: { label: "Stream ended", tone: "ended" },
  busy: { label: "In use", tone: "ended" },
  failed: { label: "Stream failed", tone: "failed" },
};

/**
 * Design preview only (`#design-preview-app`): a static sample screen stands
 * in for the VNC session, which is never opened. `import.meta.env.DEV` is
 * `false` in builds, so this is `null` there and the sample is not bundled.
 */
const SampleScreen =
  import.meta.env.DEV && window.location.hash === "#design-preview-app"
    ? lazy(() =>
        import("../../preview/ScreenSample").then((module) => ({
          default: module.ScreenSample,
        })),
      )
    : null;

const CREDENTIAL_LABELS: Record<Credential, string> = {
  username: "VNC username",
  password: "VNC password",
};

/** Asks for the VNC login the server requested; the values are sent once and dropped. */
function CredentialsForm({
  fields,
  onSubmit,
}: {
  readonly fields: readonly Credential[];
  readonly onSubmit: (credentials: Partial<Record<Credential, string>>) => void;
}) {
  const id = useId();
  const [values, setValues] = useState<Partial<Record<Credential, string>>>({});
  const submit = (event: SubmitEvent) => {
    event.preventDefault();
    onSubmit(values);
    setValues({});
  };
  return (
    <form className="flex w-full flex-col items-start gap-3" onSubmit={submit}>
      <p className="text-xs text-muted-foreground">
        The screen asks for its own login. croffle does not keep it.
      </p>
      {fields.map((field) => (
        <div key={field} className="flex w-full flex-col gap-1">
          <label
            htmlFor={`${id}-${field}`}
            className="text-xs font-medium text-foreground"
          >
            {CREDENTIAL_LABELS[field]}
          </label>
          <Input
            id={`${id}-${field}`}
            type={field === "password" ? "password" : "text"}
            autoComplete="off"
            required
            value={values[field] ?? ""}
            onChange={(event) => {
              const value = event.target.value;
              setValues((current) => ({ ...current, [field]: value }));
            }}
          />
        </div>
      ))}
      <Button type="submit" size="sm">
        Unlock screen
      </Button>
    </form>
  );
}

/**
 * One screen session of a node in the shared window of `ViewerFrame`. It is
 * view-only until the user takes over in the large view, and again once that
 * is left; while view-only the picture is inert, so no key or pointer input
 * reaches it. The parent remounts it (through `key`) for a new session.
 */
export function ScreenViewer(viewer: ViewerProps) {
  const { node, title, deviceKey, expanded, onRetry, step } = viewer;
  const box = useRef<HTMLDivElement>(null);
  const target = useRef<HTMLDivElement>(null);
  const toggle = useRef<HTMLButtonElement>(null);
  const session = useRef<ScreenSession | null>(null);
  const [phase, setPhase] = useState<ScreenPhase>(
    SampleScreen === null ? { kind: "loading" } : { kind: "live" },
  );
  const [takeover, setTakeover] = useState(false);

  const nodeId = node.id;
  const live = phase.kind === "live";
  const interactive = takeover && live && expanded;
  const over =
    phase.kind === "ended" || phase.kind === "busy" || phase.kind === "failed";

  // Control ends with the large view or the stream, however either ended,
  // and never comes back by itself.
  if (takeover && !interactive) {
    setTakeover(false);
  }

  useEffect(() => {
    const element = target.current;
    const opened =
      element === null || SampleScreen !== null
        ? null
        : openScreen({ nodeId, deviceKey, target: element, onPhase: setPhase });
    session.current = opened;
    return () => {
      opened?.close();
      session.current = null;
    };
  }, [nodeId, deviceKey]);

  useEffect(() => {
    session.current?.setInteractive(interactive);
    if (interactive) {
      session.current?.focus();
    }
  }, [interactive]);

  const settle = useEffectEvent(
    (ended: Step, picture: HTMLCanvasElement | null) => {
      viewer.onStep(ended, picture);
    },
  );
  // Under the user's hands, or without a stream, no picture is the bot's.
  const blocked = interactive || over || phase.kind === "credentials";
  useEffect(() => {
    if (step === null) {
      return;
    }
    if (blocked) {
      settle(step, null);
      return;
    }
    if (!live) {
      return;
    }
    const timer = window.setTimeout(() => {
      // noVNC draws the whole screen on the one canvas it adds.
      settle(step, target.current?.querySelector("canvas") ?? null);
    }, SETTLE_MS);
    return () => {
      window.clearTimeout(timer);
    };
  }, [step, live, blocked]);

  const exit = () => {
    setTakeover(false);
    toggle.current?.focus();
  };

  return (
    <ViewerFrame
      viewer={viewer}
      status={STATUS[phase.kind]}
      interactive={interactive}
      onExit={exit}
      box={box}
      footer={
        expanded || over || phase.kind === "credentials" ? (
          <>
            {phase.kind === "credentials" ? (
              <CredentialsForm
                fields={phase.fields}
                onSubmit={(credentials) => {
                  session.current?.sendCredentials(credentials);
                  // The form goes away with the focus.
                  box.current?.focus({ preventScroll: true });
                }}
              />
            ) : null}
            {phase.kind === "failed" ? (
              <p role="alert" className="text-xs text-destructive">
                {phase.reason}
              </p>
            ) : null}
            {phase.kind === "busy" ? (
              <p className="text-xs text-muted-foreground">{phase.reason}</p>
            ) : null}
            {expanded && live ? (
              <div className="flex min-w-0 flex-1 flex-col text-xs">
                <p
                  className={cn(
                    interactive
                      ? "font-medium text-warning"
                      : "text-muted-foreground",
                  )}
                >
                  {interactive ? "You have control" : "View only"}
                </p>
                {interactive ? (
                  <p className="text-muted-foreground">
                    The bot can still act. Press Shift+Esc to exit.
                  </p>
                ) : null}
              </div>
            ) : null}
            {over ? (
              <Button
                variant="secondary"
                size="sm"
                className="ml-auto"
                onClick={onRetry}
              >
                <RotateCw aria-hidden="true" className="size-4" />
                Reconnect
              </Button>
            ) : expanded ? (
              <Button
                ref={toggle}
                variant={interactive ? "default" : "secondary"}
                size="sm"
                className="ml-auto"
                disabled={!live}
                onClick={() => {
                  if (interactive) {
                    exit();
                  } else {
                    setTakeover(true);
                  }
                }}
              >
                {interactive ? (
                  <LogOut aria-hidden="true" className="size-4" />
                ) : (
                  <Hand aria-hidden="true" className="size-4" />
                )}
                {interactive ? "Exit takeover" : "Take over"}
              </Button>
            ) : null}
          </>
        ) : null
      }
    >
      <MonitorFrame
        role="region"
        aria-label={`Screen of ${title}`}
        aria-busy={!live && !over}
        className={cn(
          "aspect-auto min-h-0 flex-1 rounded-lg",
          interactive && "outline-2 outline-offset-2 outline-warning",
        )}
      >
        {live ? null : <Moire />}
        {SampleScreen === null ? (
          <div
            ref={target}
            inert={!interactive}
            className="relative h-full w-full"
          />
        ) : (
          <Suspense fallback={null}>
            <SampleScreen />
          </Suspense>
        )}
      </MonitorFrame>
    </ViewerFrame>
  );
}

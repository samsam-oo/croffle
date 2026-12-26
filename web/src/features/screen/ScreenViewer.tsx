import { Hand, LogOut, RotateCw } from "lucide-react";
import {
  lazy,
  type RefObject,
  type SubmitEvent,
  Suspense,
  useEffect,
  useEffectEvent,
  useId,
  useRef,
  useState,
} from "react";

import { Button, cn, Input } from "../../ui";
import { useLocalAction } from "../chat/manageLocal";
import { MonitorFrame } from "./Monitor";
import {
  type Credential,
  openScreen,
  type ScreenPhase,
  type ScreenSession,
} from "./screen";
import {
  ViewerContent,
  type ViewerProps,
  type ViewerStatus,
} from "./ViewerFrame";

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

const CONTROL_HINT = "The bot can still act. Press Shift+Esc to exit.";

/**
 * Text in the footer of the large view: beside the buttons, but on an upright
 * phone on a line above them, so that they stay in one row whatever it says.
 */
const LARGE_NOTE = `
  max-sm:order-first max-sm:basis-full
  sm:phone-stage:flex-1
`;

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
 * is minimized; while view-only the picture is inert, so no key or pointer
 * input reaches it. The parent remounts it (through `key`) for a new session.
 */
export function ScreenViewer({
  nodeId,
  title,
  deviceKey,
  expanded,
  onRetry,
  box,
}: ViewerProps & {
  readonly nodeId: number;
  /** The window, which takes the focus of what goes away in it. */
  readonly box: RefObject<HTMLDivElement | null>;
}) {
  const target = useRef<HTMLDivElement>(null);
  const toggle = useRef<HTMLButtonElement>(null);
  const session = useRef<ScreenSession | null>(null);
  const [phase, setPhase] = useState<ScreenPhase>(
    SampleScreen === null ? { kind: "loading" } : { kind: "live" },
  );
  const [takeover, setTakeover] = useState(false);
  const wasInteractive = useRef(false);

  const live = phase.kind === "live";
  const interactive = live && expanded && takeover;
  const over =
    phase.kind === "ended" || phase.kind === "busy" || phase.kind === "failed";

  // Control ends with the large view or the stream, however either ended, and
  // never comes back by itself.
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
    } else if (
      wasInteractive.current &&
      (document.activeElement ?? document.body) === document.body
    ) {
      // A stream that ends takes the picture away with the focus.
      (toggle.current ?? box.current)?.focus({ preventScroll: true });
    }
    wasInteractive.current = interactive;
  }, [box, interactive]);

  const exit = () => {
    setTakeover(false);
    toggle.current?.focus({ preventScroll: true });
  };

  const toggleTakeover = () => {
    if (interactive) {
      exit();
    } else {
      setTakeover(true);
    }
  };

  // Only a press of the user's own takes control.
  useLocalAction("offer_takeover", () => {
    if (!live || interactive) {
      throw new Error("There is no screen to take control of now.");
    }
    if (!expanded) {
      throw new Error(
        "Control is only in the large view. Make the screen large first.",
      );
    }
    toggle.current?.focus({ preventScroll: true });
  });
  useLocalAction("return_control", () => {
    if (!interactive) {
      throw new Error("You do not have control of a screen.");
    }
    exit();
  });

  // The window hears only its own keys, but a press on the backdrop takes the
  // focus out of it, and Shift+Esc exits from there too.
  const onKey = useEffectEvent((event: KeyboardEvent) => {
    if (event.key === "Escape" && event.shiftKey) {
      event.preventDefault();
      event.stopPropagation();
      exit();
    }
  });
  useEffect(() => {
    if (!interactive) {
      return;
    }
    const listener = (event: KeyboardEvent) => {
      onKey(event);
    };
    window.addEventListener("keydown", listener, true);
    return () => {
      window.removeEventListener("keydown", listener, true);
    };
  }, [interactive]);

  const ControlIcon = interactive ? LogOut : Hand;
  const controlText = interactive ? "Exit takeover" : "Take over";

  return (
    <ViewerContent
      title={title}
      status={STATUS[phase.kind]}
      interactive={interactive}
      onExit={exit}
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
              <p
                role="alert"
                className={cn(
                  "min-w-0 text-xs text-destructive",
                  expanded && LARGE_NOTE,
                )}
              >
                {phase.reason}
              </p>
            ) : null}
            {phase.kind === "busy" ? (
              <p
                className={cn(
                  "min-w-0 text-xs text-muted-foreground",
                  expanded && LARGE_NOTE,
                )}
              >
                {phase.reason}
              </p>
            ) : null}
            {expanded && live ? (
              <div
                className={cn(
                  "flex min-w-0 flex-auto flex-col text-xs",
                  // The button beside it already says so on a phone.
                  interactive ? LARGE_NOTE : "max-sm:sr-only",
                )}
              >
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
                  <p className="text-muted-foreground">{CONTROL_HINT}</p>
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
                onClick={toggleTakeover}
              >
                <ControlIcon aria-hidden="true" className="size-4" />
                {controlText}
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
        // noVNC hides the outline of its canvas, which only a takeover by
        // keyboard needs.
        className="
          min-h-0 flex-1
          has-focus-visible:outline-2 has-focus-visible:outline-offset-2
          has-focus-visible:outline-foreground
        "
      >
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
    </ViewerContent>
  );
}

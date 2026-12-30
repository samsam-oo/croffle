import { Hand, LogOut, Monitor, RotateCw } from "lucide-react";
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

import { particle, type PlainKey, t } from "../../i18n";
import { Button, cn, Input } from "../../ui";
import { useLocalAction } from "../chat/manageLocal";
import { MonitorFrame, ViewerNotice } from "./Monitor";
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

const STATUS: Record<
  Exclude<ScreenPhase["kind"], "live">,
  { readonly label: PlainKey; readonly tone: ViewerStatus["tone"] }
> = {
  loading: { label: "screen.loading", tone: "pending" },
  connecting: { label: "screen.connecting", tone: "pending" },
  handshake: { label: "screen.starting", tone: "pending" },
  credentials: { label: "screen.loginNeeded", tone: "attention" },
  ended: { label: "screen.disconnected", tone: "failed" },
  busy: { label: "screen.inUse", tone: "ended" },
  failed: { label: "screen.disconnected", tone: "failed" },
};

/** What lies over the last picture once a stream is over. */
const OVER = {
  ended: "screen.streamEnded",
  busy: "screen.anotherDevice",
  failed: "screen.lost",
} as const;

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

const CREDENTIAL_LABELS = {
  username: "screen.vncUsername",
  password: "screen.vncPassword",
} as const satisfies Record<Credential, PlainKey>;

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
    <form
      className="m-auto flex w-full screen-login flex-col items-start gap-3"
      onSubmit={submit}
    >
      {fields.map((field) => (
        <div key={field} className="flex w-full flex-col gap-1">
          <label
            htmlFor={`${id}-${field}`}
            className="text-xs font-medium text-foreground"
          >
            {t(CREDENTIAL_LABELS[field])}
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
      <Button type="submit" size="sm" className="rounded-full">
        {t("screen.unlock")}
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
  worker,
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
      throw new Error("Make the screen large first.");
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
  let status: ViewerStatus;
  if (phase.kind !== "live") {
    const { label, tone } = STATUS[phase.kind];
    status = { label: t(label), tone };
  } else if (interactive) {
    status = { label: t("screen.controlled"), tone: "control" };
  } else if (worker !== null) {
    const who = particle(worker.name, "이", "가");
    status = { label: t("screen.working", { who }), tone: "working" };
  } else {
    status = { label: t("screen.viewOnly"), tone: "idle" };
  }
  // Where a browser has its address, a computer has its name.
  const name = (
    <p
      className="
        flex h-8 min-w-0 flex-1 items-center gap-2 rounded-full bg-background
        px-3 text-sm
        pointer-coarse:h-11
        phone-stage:h-10
      "
    >
      <Monitor
        aria-hidden="true"
        className="size-4 shrink-0 text-muted-foreground"
      />
      <span className="truncate">{title}</span>
    </p>
  );

  return (
    <ViewerContent
      title={title}
      status={status}
      interactive={interactive}
      onExit={exit}
      navigation={name}
      address={name}
      control={
        over ? null : (
          <Button
            ref={toggle}
            variant={interactive ? "default" : "outline"}
            size="sm"
            className={cn(
              "gap-2 rounded-full px-4 text-sm",
              !interactive && "bg-background",
            )}
            disabled={!live}
            onClick={toggleTakeover}
          >
            <ControlIcon aria-hidden="true" className="size-4" />
            {t(interactive ? "screen.exitTakeover" : "screen.takeOver")}
          </Button>
        )
      }
    >
      <MonitorFrame
        role="region"
        aria-label={t("screen.of", { name: title })}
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
        {phase.kind === "credentials" ? (
          <div
            className="
              absolute inset-0 z-sticky flex overflow-y-auto bg-surface-raised
              p-3
              pointer-coarse:px-6
            "
          >
            <CredentialsForm
              fields={phase.fields}
              onSubmit={(credentials) => {
                session.current?.sendCredentials(credentials);
                // The form goes away with the focus.
                box.current?.focus({ preventScroll: true });
              }}
            />
          </div>
        ) : null}
        {phase.kind === "ended" ||
        phase.kind === "busy" ||
        phase.kind === "failed" ? (
          <ViewerNotice
            over
            title={t(OVER[phase.kind])}
            action={
              <Button
                size="sm"
                className="gap-2 rounded-full px-4 text-sm"
                onClick={onRetry}
              >
                <RotateCw aria-hidden="true" className="size-4" />
                {t("screen.reconnect")}
              </Button>
            }
          >
            {phase.kind === "failed" ? (
              <p
                role="alert"
                className="max-w-full text-xs text-muted-foreground"
              >
                {t(phase.reason)}
              </p>
            ) : null}
          </ViewerNotice>
        ) : null}
      </MonitorFrame>
    </ViewerContent>
  );
}

import { Hand, LogOut, RotateCw, Square } from "lucide-react";
import {
  lazy,
  type SubmitEvent,
  Suspense,
  useEffect,
  useId,
  useRef,
  useState,
} from "react";

import { Badge, type BadgeProps, Button, Input } from "../../ui";
import {
  type Credential,
  openScreen,
  type ScreenPhase,
  type ScreenSession,
} from "./screen";

const STATUS: Record<
  ScreenPhase["kind"],
  { label: string; variant: BadgeProps["variant"] }
> = {
  loading: { label: "Loading viewer", variant: "secondary" },
  connecting: { label: "Connecting", variant: "secondary" },
  handshake: { label: "Starting screen", variant: "secondary" },
  credentials: { label: "Login needed", variant: "warning" },
  live: { label: "Live", variant: "success" },
  ended: { label: "Stream ended", variant: "outline" },
  failed: { label: "Stream failed", variant: "destructive" },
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
    <form className="flex flex-col gap-2" onSubmit={submit}>
      <p className="text-xs text-muted-foreground">
        The screen asks for its own login. croffle does not keep it.
      </p>
      {fields.map((field) => (
        <div key={field} className="flex flex-col gap-1">
          <label
            htmlFor={`${id}-${field}`}
            className="text-sm font-medium text-foreground"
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
      <Button type="submit">Unlock screen</Button>
    </form>
  );
}

/**
 * One screen session of a node: view-only until the user takes over. The
 * parent remounts it (through `key`) for a new session.
 */
export function ScreenViewer({
  nodeId,
  deviceKey,
  onStop,
  onRetry,
}: {
  readonly nodeId: number;
  readonly deviceKey: string;
  readonly onStop: () => void;
  readonly onRetry: () => void;
}) {
  const target = useRef<HTMLDivElement>(null);
  const session = useRef<ScreenSession | null>(null);
  const toggle = useRef<HTMLButtonElement>(null);
  const [phase, setPhase] = useState<ScreenPhase>(
    SampleScreen === null ? { kind: "loading" } : { kind: "live" },
  );
  const [takeover, setTakeover] = useState(false);
  const live = phase.kind === "live";
  const interactive = takeover && live;
  const over = phase.kind === "ended" || phase.kind === "failed";
  const status = STATUS[phase.kind];
  const name = `node ${String(nodeId)}`;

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

  const exit = () => {
    setTakeover(false);
    toggle.current?.focus();
  };

  return (
    <div className="flex flex-col gap-3">
      <div className="flex min-w-0 items-center gap-2">
        <p role="status">
          <Badge variant={status.variant} dot>
            {status.label}
          </Badge>
        </p>
        <span className="truncate text-xs text-muted-foreground">
          {interactive ? "You have control" : "View only"}
        </span>
      </div>

      <div
        role="region"
        aria-label={`Screen of ${name}`}
        aria-busy={!live && !over}
        className="
          relative aspect-video w-full overflow-hidden rounded-xl
          bg-surface-sunken
        "
        onKeyDownCapture={(event) => {
          if (interactive && event.key === "Escape" && event.shiftKey) {
            event.preventDefault();
            event.stopPropagation();
            exit();
          }
        }}
      >
        {SampleScreen === null ? (
          <div ref={target} className="h-full w-full" />
        ) : (
          <Suspense fallback={null}>
            <SampleScreen />
          </Suspense>
        )}
      </div>

      {phase.kind === "failed" ? (
        <p role="alert" className="text-sm text-destructive">
          {phase.reason}
        </p>
      ) : null}

      {phase.kind === "credentials" ? (
        <CredentialsForm
          fields={phase.fields}
          onSubmit={(credentials) => {
            session.current?.sendCredentials(credentials);
          }}
        />
      ) : null}

      {interactive ? (
        <p className="text-xs text-muted-foreground">
          Your keyboard and mouse go to {name}. The bot can still act. Press
          Shift+Esc to exit.
        </p>
      ) : null}

      <div className="flex flex-wrap gap-2">
        {over ? (
          <Button variant="outline" onClick={onRetry}>
            <RotateCw aria-hidden="true" className="size-4" />
            Reconnect
          </Button>
        ) : (
          <Button
            ref={toggle}
            variant={interactive ? "default" : "outline"}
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
        )}
        <Button variant="ghost" onClick={onStop}>
          <Square aria-hidden="true" className="size-4" />
          Stop preview
        </Button>
      </div>
    </div>
  );
}

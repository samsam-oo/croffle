import {
  CircleCheck,
  CircleDashed,
  CircleAlert,
  LoaderCircle,
} from "lucide-react";
import {
  useCallback,
  useEffect,
  useImperativeHandle,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type Ref,
} from "react";

import {
  Button,
  Dialog,
  DialogContent,
  DialogDescription,
  DialogHeader,
  DialogTitle,
  DialogTrigger,
  Switch,
} from "../../ui";
import type { Engine } from "../connection";
import { RequestError } from "../connection/http";
import {
  readContext,
  saveContext,
  type Reading,
  type Preferences,
} from "./context";

const POLLS = 30;
const methods = {
  native: "Native compaction",
  fork: "Compacted copy",
  summary: "Summary",
  excerpts: "Excerpts",
  recovery: "Session recovery",
};

/** A pending replacement has not been measured by the next turn yet. */
function usage(reading: Reading) {
  const { used, window: limit, status } = reading;
  if (status === "ready" || used === null) {
    return { label: "No current reading", fraction: null };
  }
  const amount = used.toLocaleString();
  if (limit === null) {
    return { label: `${amount} tokens used · Limit unknown`, fraction: null };
  }
  const fraction = used / limit;
  return {
    label: `${amount} of ${limit.toLocaleString()} tokens used (${fraction.toLocaleString(undefined, { style: "percent", maximumFractionDigits: 1 })})`,
    fraction,
  };
}

function Meter({
  reading,
  fraction,
}: {
  readonly reading: Reading;
  readonly fraction: number | null;
}) {
  if (reading.status === "compacting") {
    return (
      <LoaderCircle aria-hidden="true" className="size-4 sign-in-spinner" />
    );
  }
  if (reading.status === "failed") {
    return <CircleAlert aria-hidden="true" className="size-4 text-warning" />;
  }
  if (reading.status === "ready") {
    return <CircleCheck aria-hidden="true" className="size-4" />;
  }
  if (fraction === null) {
    return <CircleDashed aria-hidden="true" className="size-4" />;
  }
  return (
    <svg
      aria-hidden="true"
      viewBox="0 0 20 20"
      className="h-4 w-4 fill-none stroke-current"
      strokeWidth="3"
    >
      <circle cx="10" cy="10" r="8" strokeOpacity="0.2" />
      <circle
        cx="10"
        cy="10"
        r="8"
        pathLength="1"
        strokeDasharray={`${String(Math.min(fraction, 1))} 1`}
        transform="rotate(-90 10 10)"
      />
    </svg>
  );
}

function notice(reading: Reading): string | null {
  switch (reading.status) {
    case "busy":
      return "Wait for the chat to finish before compacting.";
    case "compacting":
      return "Compacting context…";
    case "ready":
      return "Shorter context ready for your next message.";
    case "failed":
      return "Could not compact context. Your messages are still here.";
    case "idle":
      if (reading.accountId === null) return "No replies on this account yet.";
      return reading.canCompact
        ? null
        : "Already compacted. Send another message first.";
  }
}

export interface ContextHandle {
  show(command: "/context" | "/compact"): void;
}

/** Mounted for one visible direct chat and keyed to the same pin as Send. */
export function ChatContext({
  ref,
  engineKey,
  sessionId,
  pin,
  accounts,
  bot,
  events,
  replying,
}: {
  readonly ref: Ref<ContextHandle>;
  readonly engineKey: string;
  readonly sessionId: bigint;
  readonly pin: number | undefined;
  readonly accounts: ReadonlyMap<number, string> | null;
  readonly bot: string;
  readonly events: Engine["events"];
  readonly replying: boolean;
}) {
  const [open, setOpen] = useState(false);
  // A fast turn can start and end in one render. Only terminal events
  // change the measurement; never poll on the stream of text or tools.
  const revision = useMemo(
    () =>
      replying
        ? null
        : (events.findLast(
            (event) =>
              event.sessionId === sessionId &&
              (event.kind === "assistant" ||
                event.kind === "ai_cancelled" ||
                event.kind === "ai_failed"),
          )?.cursor ?? 0n),
    [events, sessionId, replying],
  );
  const [snapshot, setSnapshot] = useState<{
    revision: bigint | null;
    value: Reading;
  } | null>(null);
  const reading = snapshot?.revision === revision ? snapshot.value : null;
  const [problem, setProblem] = useState<string | null>(null);
  const [loadingError, setLoadingError] = useState<string | null>(null);
  const [refreshing, setRefreshing] = useState(false);
  const [writing, setWriting] = useState(false);
  const [poll, setPoll] = useState(0);
  const [reload, setReload] = useState(0);
  const started = useRef(0);
  const ready = accounts !== null;
  // Do not continue from a slash command's preflight to a paid request if
  // the user left this chat, picked a different account or began another turn.
  const scope = useRef(0);
  useLayoutEffect(
    () => () => {
      scope.current += 1;
    },
    [revision, engineKey, sessionId, pin, ready],
  );
  const refresh = () => {
    setProblem(null);
    setLoadingError(null);
    setRefreshing(true);
    setReload((previous) => previous + 1);
  };

  // A response for an earlier turn or from before a write cannot undo it.
  // The engine alone knows whether a direct chat belongs to a connected app.
  const load = useCallback(
    (attempt: number) => {
      const mine = ++started.current;
      return readContext(engineKey, sessionId, pin, "context").then(
        (next) => {
          if (mine !== started.current) return;
          setSnapshot({ revision, value: next });
          setLoadingError(null);
          setPoll(attempt);
          setRefreshing(false);
        },
        (error: unknown) => {
          if (mine !== started.current) return;
          setSnapshot(null);
          setLoadingError(
            error instanceof RequestError && error.status === 400
              ? "Context is unavailable for this chat or account."
              : "Could not load context. Try again.",
          );
          setRefreshing(false);
        },
      );
    },
    [engineKey, sessionId, pin, revision],
  );

  useEffect(() => {
    if (!ready || writing) return;
    void load(0);
    const visible = () => {
      if (document.visibilityState === "visible") void load(0);
    };
    document.addEventListener("visibilitychange", visible);
    return () => {
      document.removeEventListener("visibilitychange", visible);
      started.current += 1;
    };
  }, [load, ready, reload, writing]);

  const waiting =
    reading?.status === "compacting" || reading?.status === "busy";
  useEffect(() => {
    if (!waiting || writing || replying || poll >= POLLS) return;
    const timer = window.setTimeout(() => {
      if (document.visibilityState === "visible") void load(poll + 1);
    }, 2000);
    return () => {
      window.clearTimeout(timer);
    };
  }, [waiting, writing, replying, poll, load]);

  const update = async (
    action: Partial<Preferences> | "compact" | "/compact",
  ) => {
    if (writing || accounts === null) return;
    const current = scope.current;
    started.current += 1;
    setWriting(true);
    setProblem(null);
    try {
      if (typeof action !== "string") {
        if (reading === null) return;
        await saveContext(engineKey, sessionId, { ...reading, ...action });
        setSnapshot((previous) =>
          previous === null
            ? null
            : {
                ...previous,
                value: { ...previous.value, ...action },
              },
        );
      } else {
        // The button targets the account the user saw. A slash command
        // resolves the latest answer first, then locks that account too.
        const target =
          action === "/compact"
            ? await readContext(engineKey, sessionId, pin, "context")
            : reading;
        if (scope.current !== current || target === null) return;
        if (
          target.canCompact &&
          target.accountId !== null &&
          accounts.has(target.accountId)
        ) {
          const next = await readContext(
            engineKey,
            sessionId,
            target.accountId,
            "compact",
          );
          setSnapshot({ revision, value: next });
        } else {
          setSnapshot({ revision, value: target });
        }
      }
    } catch (error) {
      setProblem(
        typeof action !== "string"
          ? "Could not save these settings. Try again."
          : error instanceof RequestError && error.status === 409
            ? "This chat isn’t ready to compact. Check its current status."
            : "Could not start compaction. Try again.",
      );
    } finally {
      setWriting(false);
    }
  };

  useImperativeHandle(ref, () => ({
    show(command) {
      setOpen(true);
      if (command === "/compact" && !replying) void update(command);
      else refresh();
    },
  }));

  const error = loadingError ?? problem;
  const locked = writing || refreshing;
  const account = reading?.accountId ?? pin;
  const name = account === undefined ? undefined : accounts?.get(account);
  const meter = reading === null ? null : usage(reading);
  const status = replying
    ? "Waiting for the reply…"
    : reading === null
      ? null
      : notice(reading);
  return (
    <Dialog
      open={open}
      onOpenChange={(next) => {
        setOpen(next);
        if (next) refresh();
      }}
    >
      {reading !== null && meter !== null ? (
        <DialogTrigger asChild>
          <Button
            variant="ghost"
            size="icon"
            aria-label="Context"
            aria-description={meter.label}
            title={["Context", name, meter.label, status]
              .filter(Boolean)
              .join(" · ")}
          >
            <Meter reading={reading} fraction={meter.fraction} />
          </Button>
        </DialogTrigger>
      ) : null}
      <DialogContent
        onOpenAutoFocus={(event) => {
          // Opening a status view must not put a paid action under Enter.
          if (event.currentTarget instanceof HTMLElement) {
            event.preventDefault();
            event.currentTarget.focus();
          }
        }}
      >
        <DialogHeader>
          <DialogTitle>Context</DialogTitle>
          <DialogDescription className="max-lg:text-base">
            Compacting makes room for new messages. The AI may lose details, but
            your chat history stays intact.
          </DialogDescription>
        </DialogHeader>
        {reading !== null && meter !== null ? (
          <>
            <div
              className="
                flex flex-col gap-2 rounded-xl bg-muted p-4 text-base
                wrap-anywhere
                lg:text-sm
              "
            >
              <div
                className="
                  flex items-center gap-2 font-medium
                  max-lg:text-lg
                "
              >
                <Meter reading={reading} fraction={meter.fraction} />
                <span className="min-w-0">
                  {name ??
                    (account === undefined
                      ? "This chat"
                      : "Account unavailable")}
                </span>
              </div>
              <p className="tabular-nums">{meter.label}</p>
              {reading.kind !== null ? (
                <p className="text-xs text-muted-foreground">
                  {methods[reading.kind]}
                  {reading.at === null
                    ? null
                    : ` · ${new Date(reading.at).toLocaleString()}`}
                  {reading.before === null
                    ? null
                    : ` · ${reading.before.toLocaleString()} tokens before`}
                  {` · ${reading.count.toLocaleString()} total`}
                </p>
              ) : null}
              <p role="status">{status}</p>
              <Button
                className="
                  self-start
                  max-lg:text-base
                "
                disabled={
                  locked ||
                  replying ||
                  !reading.canCompact ||
                  name === undefined
                }
                onClick={() => {
                  void update("compact");
                }}
              >
                Compact now
              </Button>
            </div>
            <div
              className="
                flex flex-col gap-3 text-lg wrap-anywhere
                lg:text-sm
              "
            >
              <h3 className="font-medium">Private chats with {bot}</h3>
              <div className="flex items-center justify-between gap-3">
                <div>
                  Auto Compact
                  <p
                    className="
                      text-muted-foreground
                      max-lg:text-base
                    "
                  >
                    Shorten long conversations while idle. Like manual
                    compaction, this can use paid AI quota.
                  </p>
                </div>
                <Switch
                  label="Auto Compact"
                  checked={reading.autoCompact}
                  disabled={locked}
                  onCheckedChange={(autoCompact) => {
                    void update({ autoCompact });
                  }}
                />
              </div>
              <div className="flex items-center justify-between gap-3">
                <div>
                  Keep Warm
                  <p
                    className="
                      text-muted-foreground
                      max-lg:text-base
                    "
                  >
                    Keep a process ready briefly for a faster reply. Uses
                    memory, not AI quota.
                  </p>
                </div>
                <Switch
                  label="Keep Warm"
                  checked={reading.keepWarm}
                  disabled={locked}
                  onCheckedChange={(keepWarm) => {
                    void update({ keepWarm });
                  }}
                />
              </div>
              {reading.recall === null ? null : (
                <div className="flex items-center justify-between gap-3">
                  <div>
                    Recall notes and other chats
                    <p
                      className="
                        text-muted-foreground
                        max-lg:text-base
                      "
                    >
                      Look up related notes and earlier private chats for each
                      message. Matching excerpts go to the AI provider.
                    </p>
                  </div>
                  <Switch
                    label="Recall notes and other chats"
                    checked={reading.recall}
                    disabled={locked}
                    onCheckedChange={(recall) => {
                      void update({ recall });
                    }}
                  />
                </div>
              )}
            </div>
          </>
        ) : error === null ? (
          <p role="status">
            {ready
              ? "Loading context…"
              : "Wait for the AI account to load, then try again."}
          </p>
        ) : null}
        {error === null ? null : (
          <p
            role="alert"
            className="
              text-base text-destructive
              lg:text-sm
            "
          >
            {error}
          </p>
        )}
        {error !== null || (waiting && poll >= POLLS) ? (
          <Button
            variant="secondary"
            disabled={locked}
            onClick={refresh}
            className="max-lg:text-base"
          >
            Refresh context
          </Button>
        ) : null}
      </DialogContent>
    </Dialog>
  );
}

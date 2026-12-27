import { ChevronRight, Lightbulb } from "lucide-react";
import { memo, useEffect, useMemo, useState, type ReactNode } from "react";

import {
  Button,
  Dialog,
  DialogContent,
  DialogDescription,
  DialogHeader,
  DialogTitle,
  DialogTrigger,
} from "../../ui";
import {
  CONFIRMED,
  IDEA_NOTICE,
  LATER_WINDOW,
  STALE_IDEA,
  Suggestions,
} from "../ai/DreamIdeas";
import {
  applyIdea,
  LEARNING,
  loadIdeaBatches,
  subscribeIdeaChanges,
  type IdeaBatch,
  type LearningPolicy,
} from "../ai/learningPolicy";
import { loadPolicies } from "../ai/policyAutosave";
import type { Bot, Engine } from "../connection";
import { botLabels } from "../labels";
import { oneLine } from "../roster/summary";
import { Problem } from "../settings/Problem";

const REFRESH_MS = 5 * 60_000;

interface Group {
  readonly id: number;
  readonly name: string;
  readonly batch: IdeaBatch;
  readonly canSnooze: boolean;
}

/** Neither a pending read nor an open editor belongs to the next pairing. */
export function InboxIdeas({
  engine,
  fallback = null,
}: {
  readonly engine: Engine;
  readonly fallback?: ReactNode;
}) {
  if (engine.status !== "online" || !engine.key || engine.bots.length === 0) {
    return fallback;
  }
  return (
    <AvailableIdeas
      key={engine.key}
      engineKey={engine.key}
      bots={engine.bots}
      fallback={fallback}
    />
  );
}

const AvailableIdeas = memo(function AvailableIdeas({
  engineKey,
  bots,
  fallback,
}: {
  readonly engineKey: string;
  readonly bots: readonly Bot[];
  readonly fallback: ReactNode;
}) {
  const [batches, setBatches] = useState<ReadonlyMap<number, IdeaBatch>>(
    () => new Map(),
  );
  const [now, setNow] = useState(Date.now);
  const [status, setStatus] = useState<"loading" | "ready" | "failed">(
    "loading",
  );
  const [attempt, setAttempt] = useState(0);
  const names = useMemo(() => botLabels(bots), [bots]);

  // Reviews and the end of a snooze have no event. A write or a return to
  // the foreground supersedes even a read still in flight.
  useEffect(() => {
    let version = 0;
    const refresh = () => {
      const mine = ++version;
      if (document.visibilityState === "hidden") return;
      setNow(Date.now());
      loadIdeaBatches(engineKey).then(
        (next) => {
          if (mine !== version) return;
          setBatches(next);
          setNow(Date.now());
          setStatus("ready");
        },
        () => {
          if (mine === version) setStatus("failed");
        },
      );
    };
    const unsubscribe = subscribeIdeaChanges(engineKey, refresh);
    document.addEventListener("visibilitychange", refresh);
    const timer = window.setInterval(refresh, REFRESH_MS);
    queueMicrotask(() => {
      if (version === 0) refresh();
    });
    return () => {
      version++;
      unsubscribe();
      document.removeEventListener("visibilitychange", refresh);
      window.clearInterval(timer);
    };
  }, [engineKey, attempt]);

  const groups: Group[] = [];
  let count = 0;
  let changeAt = Infinity;
  for (const [id, batch] of batches) {
    const name = names.get(id);
    if (name === undefined || batch.expires <= now) continue;
    const cutoff = batch.expires - LATER_WINDOW;
    const canSnooze = cutoff > now;
    changeAt = Math.min(changeAt, canSnooze ? cutoff : batch.expires);
    groups.push({ id, name, batch, canSnooze });
    count += batch.ideas.length;
  }

  // The next local deadline can be earlier than the next poll.
  useEffect(() => {
    if (changeAt === Infinity) return;
    const timer = window.setTimeout(
      () => {
        setNow(Date.now());
      },
      Math.min(changeAt - Date.now(), 24 * 60 * 60_000),
    );
    return () => {
      window.clearTimeout(timer);
    };
  }, [changeAt, now]);

  // A confirmed action must not stay available if the follow-up read fails.
  // A conflict invalidates the batch; the next read can restore its other ideas.
  function remove(id: number, expires: number, idea?: string) {
    setBatches((current) => {
      const batch = current.get(id);
      if (batch?.expires !== expires) return current;
      const next = new Map(current);
      const ideas =
        idea === undefined ? [] : batch.ideas.filter((item) => item !== idea);
      if (ideas.length === 0) next.delete(id);
      else next.set(id, { ideas, expires });
      return next;
    });
  }

  const first = groups[0];
  return (
    <Dialog>
      {first !== undefined ? (
        <div>
          <h3
            className="
              px-2 py-2 text-sm font-semibold text-muted-foreground
              max-lg:text-base max-lg:font-medium
            "
          >
            Ideas
          </h3>
          <DialogTrigger asChild>
            <Button
              variant="ghost"
              className="
                w-full rounded-xl p-3 text-left text-foreground
                max-lg:text-base
              "
            >
              <span
                aria-hidden="true"
                className="
                  flex h-8 w-8 shrink-0 items-center justify-center rounded-full
                  bg-muted text-muted-foreground
                "
              >
                <Lightbulb className="size-4" />
              </span>
              <span className="flex min-w-0 flex-1 flex-col gap-0.5">
                <span
                  className="
                    text-base
                    max-lg:text-lg max-lg:whitespace-normal
                  "
                >
                  {count === 1
                    ? "Review 1 idea"
                    : `Review ${String(count)} ideas`}
                </span>
                <span className="flex font-normal text-muted-foreground">
                  <bdi className="max-w-1/3 shrink-0 truncate">
                    {first.name}
                  </bdi>
                  <bdi className="truncate">
                    : {oneLine(first.batch.ideas[0] ?? "")}
                  </bdi>
                </span>
              </span>
              <ChevronRight
                aria-hidden="true"
                className="size-4 shrink-0 text-muted-foreground"
              />
            </Button>
          </DialogTrigger>
        </div>
      ) : status === "loading" && fallback !== null ? (
        <p
          role="status"
          className="
            py-8 text-center text-sm text-muted-foreground
            max-lg:text-base
          "
        >
          Loading ideas…
        </p>
      ) : (
        fallback
      )}
      <DialogContent>
        <DialogHeader>
          <DialogTitle>Ideas</DialogTitle>
          <DialogDescription>{IDEA_NOTICE}</DialogDescription>
        </DialogHeader>
        <Review
          engineKey={engineKey}
          groups={groups}
          failed={status === "failed"}
          remove={remove}
          refresh={() => {
            setAttempt((n) => n + 1);
          }}
        />
      </DialogContent>
    </Dialog>
  );
});

/** Only mounted while open. One read supplies every bot's automation zone. */
function Review({
  engineKey,
  groups,
  failed,
  remove,
  refresh,
}: {
  readonly engineKey: string;
  readonly groups: readonly Group[];
  readonly failed: boolean;
  readonly remove: (id: number, expires: number, idea?: string) => void;
  readonly refresh: () => void;
}) {
  const [policies, setPolicies] = useState<
    ReadonlyMap<number, LearningPolicy> | "loading" | "failed"
  >("loading");
  const [notice, setNotice] = useState<string | null>(null);
  const [attempt, setAttempt] = useState(0);
  useEffect(() => {
    let current = true;
    queueMicrotask(() => {
      if (!current) return;
      loadPolicies(engineKey, LEARNING).then(
        (next) => {
          if (current) setPolicies(next);
        },
        () => {
          if (current) setPolicies("failed");
        },
      );
    });
    return () => {
      current = false;
    };
  }, [engineKey, attempt]);

  function retry() {
    setPolicies("loading");
    setAttempt((n) => n + 1);
  }

  return (
    <>
      {notice !== null && <p role="status">{notice}</p>}
      {failed && <Problem onRetry={refresh}>Could not refresh ideas.</Problem>}
      {groups.length === 0 ? (
        !failed && <p role="status">No ideas to review.</p>
      ) : policies === "loading" ? (
        <p role="status">Loading ideas…</p>
      ) : policies === "failed" ? (
        <Problem onRetry={retry}>Could not load bot time zones.</Problem>
      ) : (
        groups.map(({ id, name, batch, canSnooze }) => {
          const zone = policies.get(id)?.dream_zone;
          return (
            <section
              key={id}
              aria-label={name}
              className="
                min-w-0 text-sm text-muted-foreground
                max-lg:text-base
              "
            >
              <h3
                className="
                  text-base font-semibold wrap-anywhere text-foreground
                  max-lg:text-lg
                "
              >
                {name}
              </h3>
              {zone === undefined ? (
                <Problem onRetry={retry}>
                  Could not load this bot’s time zone.
                </Problem>
              ) : (
                <Suggestions
                  key={batch.expires}
                  batch={batch}
                  canSnooze={canSnooze}
                  zone={zone}
                  onApply={async (idea, action) => {
                    setNotice(null);
                    await applyIdea(engineKey, id, idea, batch.expires, action);
                    remove(id, batch.expires, idea);
                    setNotice(`${name}: ${CONFIRMED[action.op]}`);
                  }}
                  onStale={() => {
                    setNotice(STALE_IDEA);
                    remove(id, batch.expires);
                    refresh();
                  }}
                />
              )}
            </section>
          );
        })
      )}
    </>
  );
}

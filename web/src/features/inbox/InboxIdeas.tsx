import { Lightbulb } from "lucide-react";
import { memo, useEffect, useMemo, useState, type ReactNode } from "react";

import { RpcMethod } from "../../generated/croffle/v1/rpc_pb";
import { t, useLocale } from "../../i18n";
import {
  Button,
  Dialog,
  DialogBody,
  DialogContent,
  DialogHeader,
  DialogTitle,
  DialogTrigger,
} from "../../ui";
import {
  confirmed,
  LATER_WINDOW,
  staleIdea,
  Suggestions,
} from "../ai/DreamIdeas";
import {
  applyIdea,
  LEARNING,
  loadIdeaBatches,
  subscribeIdeaChanges,
  type IdeaAction,
  type IdeaBatch,
  type LearningPolicy,
} from "../ai/learningPolicy";
import { loadPolicies } from "../ai/policyAutosave";
import type { Bot, Engine } from "../connection";
import { watch } from "../connection/changes";
import { botLabels } from "../labels";
import { oneLine } from "../roster/summary";
import { Problem } from "../settings/Problem";
import { ListHeading, RowLayout, RowMark } from "./InboxRow";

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
  useLocale();
  const [batches, setBatches] = useState<ReadonlyMap<number, IdeaBatch>>(
    () => new Map(),
  );
  const [now, setNow] = useState(Date.now);
  const [status, setStatus] = useState<"loading" | "ready" | "failed">(
    "loading",
  );
  const [attempt, setAttempt] = useState(0);
  const names = useMemo(() => botLabels(bots), [bots]);

  // A push or a return to the foreground supersedes a read still in flight.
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
    const unwatch = watch(engineKey, [RpcMethod.AI_DREAMS_GET], refresh);
    document.addEventListener("visibilitychange", refresh);
    queueMicrotask(() => {
      if (version === 0) refresh();
    });
    return () => {
      version++;
      unsubscribe();
      unwatch();
      document.removeEventListener("visibilitychange", refresh);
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

  // Snooze and expiry are local deadlines, not network reads.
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
          <ListHeading>{t("inbox.ideas")}</ListHeading>
          <DialogTrigger asChild>
            <Button
              variant="ghost"
              className="
                w-full items-start justify-start inbox-row rounded-xl text-left
                font-normal whitespace-normal text-foreground
              "
            >
              <RowLayout
                avatar={<RowMark icon={Lightbulb} />}
                name={t("inbox.ideas.review", { count })}
                beside={first.name}
                quiet
              >
                {oneLine(first.batch.ideas[0] ?? "")}
              </RowLayout>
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
          {t("inbox.ideas.loading")}
        </p>
      ) : (
        fallback
      )}
      <DialogContent size="drawer" aria-describedby={undefined}>
        <DialogHeader>
          <DialogTitle>{t("inbox.ideas")}</DialogTitle>
        </DialogHeader>
        <DialogBody>
          <Review
            engineKey={engineKey}
            groups={groups}
            failed={status === "failed"}
            remove={remove}
            refresh={() => {
              setAttempt((n) => n + 1);
            }}
          />
        </DialogBody>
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
  /** What was done with an idea of the bot `name`, or that it was too late. */
  const [notice, setNotice] = useState<
    { readonly name: string; readonly action: IdeaAction } | "stale" | null
  >(null);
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
      {notice !== null && (
        <p role="status">
          {notice === "stale"
            ? staleIdea()
            : `${notice.name}: ${confirmed(notice.action)}`}
        </p>
      )}
      {failed && <Problem onRetry={refresh}>{t("inbox.ideas.failed")}</Problem>}
      {groups.length === 0 ? (
        !failed && <p role="status">{t("inbox.ideas.empty")}</p>
      ) : policies === "loading" ? (
        <p role="status">{t("inbox.ideas.loading")}</p>
      ) : policies === "failed" ? (
        <Problem onRetry={retry}>{t("inbox.ideas.zonesFailed")}</Problem>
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
                <Problem onRetry={retry}>{t("inbox.ideas.zoneFailed")}</Problem>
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
                    setNotice({ name, action });
                  }}
                  onStale={() => {
                    setNotice("stale");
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

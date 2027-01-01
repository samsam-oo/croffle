import { useEffect, useState } from "react";

import { t, type PlainKey } from "../../i18n";
import { Button, Input, SettingsRow, SettingsSelect, Textarea } from "../../ui";
import { RequestError } from "../connection/http";
import { Problem } from "../settings/Problem";
import {
  applyIdea,
  loadIdeas,
  type IdeaAction,
  type IdeaBatch,
} from "./learningPolicy";

const ZONES = ["UTC", ...Intl.supportedValuesOf("timeZone")].map((value) => ({
  value,
  label: value,
}));

/** A zone chosen on another device may have a different IANA spelling. */
export function ZoneSelect({
  label,
  zone,
  disabled,
  onChange,
}: {
  readonly label: string;
  readonly zone: string;
  readonly disabled: boolean;
  readonly onChange: (zone: string) => void;
}) {
  return (
    <SettingsSelect
      aria-label={label}
      value={zone}
      options={
        ZONES.some(({ value }) => value === zone)
          ? ZONES
          : [{ value: zone, label: zone }, ...ZONES]
      }
      disabled={disabled}
      onValueChange={onChange}
    />
  );
}

type Draft = Extract<IdeaAction, { op: "schedule" | "skill" }>;
export const LATER_WINDOW = 75 * 60_000;

/** HTML maxLength counts code units, but the engine limits UTF-8 bytes. */
function tooLong(action: IdeaAction): PlainKey | null {
  const bytes = new TextEncoder();
  if (action.op === "schedule" && bytes.encode(action.text).length > 2048) {
    return "policies.ideas.problem.promptLong";
  }
  if (action.op === "skill") {
    if (bytes.encode(action.summary).length > 512)
      return "policies.ideas.problem.summaryLong";
    if (bytes.encode(action.content).length > 8192)
      return "policies.ideas.problem.contentLong";
  }
  return null;
}

/** Mounted only while Dream is on, inside the current bot's keyed settings. */
export function Ideas({
  engineKey,
  botId,
  zone,
}: {
  readonly engineKey: string;
  readonly botId: number;
  readonly zone: string;
}) {
  const [attempt, retry] = useState(0);
  const [batch, setBatch] = useState<IdeaBatch | "loading" | "failed" | null>(
    "loading",
  );
  const [canSnooze, setCanSnooze] = useState(false);
  /** What was done last, or that its idea was already gone. */
  const [notice, setNotice] = useState<IdeaAction | "stale" | null>(null);
  useEffect(() => {
    let current = true;
    let expiry: number | undefined;
    let cutoff: number | undefined;
    loadIdeas(engineKey, botId).then(
      (next) => {
        if (!current) return;
        const remaining = next === null ? 0 : next.expires - Date.now();
        if (remaining <= 0) {
          setBatch(null);
          return;
        }
        setBatch(next);
        setCanSnooze(remaining >= LATER_WINDOW);
        if (remaining >= LATER_WINDOW) {
          cutoff = window.setTimeout(() => {
            setCanSnooze(false);
          }, remaining - LATER_WINDOW);
        }
        expiry = window.setTimeout(() => {
          setBatch(null);
        }, remaining);
      },
      () => {
        if (current) setBatch("failed");
      },
    );
    return () => {
      current = false;
      window.clearTimeout(expiry);
      window.clearTimeout(cutoff);
    };
  }, [engineKey, botId, attempt]);

  function refresh(outcome: IdeaAction | "stale" | null) {
    setNotice(outcome);
    setBatch("loading");
    retry((count) => count + 1);
  }

  return (
    <SettingsRow
      label={t("policies.ideas")}
      control={null}
      description={
        <>
          {notice !== null && (
            <p role="status">
              {notice === "stale" ? staleIdea() : confirmed(notice)}
            </p>
          )}
          {batch === "failed" ? (
            <Problem
              onRetry={() => {
                refresh(null);
              }}
            >
              {t("policies.ideas.loadFailed")}
            </Problem>
          ) : batch === "loading" ? (
            t("policies.ideas.loading")
          ) : batch === null ? (
            t("policies.ideas.empty")
          ) : (
            <Suggestions
              batch={batch}
              zone={zone}
              canSnooze={canSnooze}
              onApply={async (idea, action) => {
                setNotice(null);
                await applyIdea(engineKey, botId, idea, batch.expires, action);
                refresh(action);
              }}
              onStale={() => {
                refresh("stale");
              }}
            />
          )}
        </>
      }
    />
  );
}

/** That the engine no longer has the idea acted on. */
export function staleIdea(): string {
  return t("policies.ideas.stale");
}

/** What `action` did, once the engine confirmed it. */
export function confirmed(action: IdeaAction): string {
  switch (action.op) {
    case "later":
      return t("policies.ideas.snoozed");
    case "dismiss":
      return t("policies.ideas.dismissed");
    case "schedule":
      return action.new_chat
        ? t("policies.ideas.scheduled.new")
        : t("policies.ideas.scheduled.existing");
    case "skill":
      return t("policies.ideas.skillSaved");
  }
}

export function Suggestions({
  batch,
  zone,
  canSnooze,
  onApply,
  onStale,
}: {
  readonly batch: IdeaBatch;
  readonly zone: string;
  readonly canSnooze: boolean;
  readonly onApply: (idea: string, action: IdeaAction) => Promise<void>;
  readonly onStale: () => void;
}) {
  const [editing, setEditing] = useState<{ idea: string; draft: Draft } | null>(
    null,
  );
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<PlainKey | null>(null);

  // Another device can act on one idea while the others stay in this
  // batch. Keep the draft only while its exact idea is still available.
  if (editing !== null && !batch.ideas.includes(editing.idea)) {
    setEditing(null);
    setError(null);
  }

  function send(idea: string, action: IdeaAction) {
    const problem = tooLong(action);
    setError(problem);
    if (problem !== null) return;
    setBusy(true);
    onApply(idea, action).then(
      () => {
        setBusy(false);
        setEditing(null);
      },
      (reason: unknown) => {
        setBusy(false);
        if (reason instanceof RequestError && reason.status === 409) {
          setEditing(null);
          onStale();
        } else if (reason instanceof RequestError && reason.status === 429) {
          setError("policies.ideas.problem.limited");
        } else if (
          reason instanceof RequestError &&
          reason.status === 400 &&
          (action.op === "schedule" || action.op === "skill")
        ) {
          setError(
            action.op === "schedule"
              ? "policies.ideas.problem.schedule"
              : "policies.ideas.problem.skill",
          );
        } else {
          setError("policies.ideas.problem.unconfirmed");
        }
      },
    );
  }

  return (
    <>
      <ul className="mt-2 flex min-w-0 flex-col gap-3">
        {batch.ideas.map((idea) => (
          <li key={idea} className="flex flex-col gap-2">
            <p className="wrap-anywhere text-foreground select-text">{idea}</p>
            {editing?.idea === idea ? (
              <IdeaEditor
                draft={editing.draft}
                disabled={busy}
                onChange={(draft) => {
                  setEditing({ idea, draft });
                }}
                onCancel={() => {
                  setError(null);
                  setEditing(null);
                }}
                onConfirm={() => {
                  send(idea, editing.draft);
                }}
              />
            ) : editing === null ? (
              <div className="flex flex-wrap gap-1">
                <Button
                  size="sm"
                  variant="outline"
                  disabled={busy}
                  onClick={() => {
                    setError(null);
                    setEditing({
                      idea,
                      draft: {
                        op: "schedule",
                        text: "",
                        cron: "0 9 * * MON-FRI",
                        zone,
                        new_chat: false,
                      },
                    });
                  }}
                >
                  {t("policies.ideas.schedule")}
                </Button>
                <Button
                  size="sm"
                  variant="outline"
                  disabled={busy}
                  onClick={() => {
                    setError(null);
                    setEditing({
                      idea,
                      draft: {
                        op: "skill",
                        title: "",
                        summary: "",
                        content: idea,
                      },
                    });
                  }}
                >
                  {t("policies.ideas.skill")}
                </Button>
                {canSnooze && (
                  <Button
                    size="sm"
                    variant="ghost"
                    disabled={busy}
                    onClick={() => {
                      send(idea, { op: "later" });
                    }}
                  >
                    {t("policies.ideas.later")}
                  </Button>
                )}
                <Button
                  size="sm"
                  variant="ghost"
                  disabled={busy}
                  onClick={() => {
                    send(idea, { op: "dismiss" });
                  }}
                >
                  {t("policies.ideas.dismiss")}
                </Button>
              </div>
            ) : null}
          </li>
        ))}
      </ul>
      <Problem>{error === null ? null : t(error)}</Problem>
    </>
  );
}

function IdeaEditor({
  draft,
  disabled,
  onChange,
  onCancel,
  onConfirm,
}: {
  readonly draft: Draft;
  readonly disabled: boolean;
  readonly onChange: (draft: Draft) => void;
  readonly onCancel: () => void;
  readonly onConfirm: () => void;
}) {
  const ready =
    draft.op === "schedule"
      ? draft.text.trim() && draft.cron.trim()
      : draft.title.trim() && draft.summary.trim() && draft.content.trim();
  return (
    <>
      {draft.op === "schedule" ? (
        <>
          <label>
            {t("policies.ideas.schedule.prompt")}
            <Textarea
              rows={2}
              maxLength={2048}
              disabled={disabled}
              value={draft.text}
              onChange={(event) => {
                onChange({ ...draft, text: event.currentTarget.value });
              }}
            />
          </label>
          <label>
            {t("policies.ideas.schedule.cron")}
            <Input
              disabled={disabled}
              maxLength={128}
              value={draft.cron}
              onChange={(event) => {
                onChange({ ...draft, cron: event.currentTarget.value });
              }}
            />
          </label>
          <p>{t("policies.ideas.schedule.cron.hint")}</p>
          <div className="flex flex-wrap items-center gap-2">
            {t("policies.ideas.schedule.zone")}
            <ZoneSelect
              label={t("policies.ideas.schedule.zone")}
              disabled={disabled}
              zone={draft.zone}
              onChange={(zone) => {
                onChange({ ...draft, zone });
              }}
            />
          </div>
          <div className="flex flex-wrap items-center gap-2">
            {t("policies.ideas.schedule.place")}
            <SettingsSelect
              aria-label={t("policies.ideas.schedule.place")}
              disabled={disabled}
              value={draft.new_chat ? "new" : "existing"}
              options={[
                {
                  value: "existing",
                  label: t("policies.ideas.schedule.place.existing"),
                },
                { value: "new", label: t("policies.ideas.schedule.place.new") },
              ]}
              onValueChange={(place) => {
                onChange({ ...draft, new_chat: place === "new" });
              }}
            />
          </div>
        </>
      ) : (
        <>
          <label>
            {t("policies.ideas.skill.title")}
            <Input
              maxLength={180}
              disabled={disabled}
              value={draft.title}
              onChange={(event) => {
                onChange({ ...draft, title: event.currentTarget.value });
              }}
            />
          </label>
          <label>
            {t("policies.ideas.skill.summary")}
            <Input
              maxLength={512}
              disabled={disabled}
              value={draft.summary}
              onChange={(event) => {
                onChange({ ...draft, summary: event.currentTarget.value });
              }}
            />
          </label>
          <label>
            {t("policies.ideas.skill.content")}
            <Textarea
              rows={3}
              maxLength={8192}
              disabled={disabled}
              value={draft.content}
              onChange={(event) => {
                onChange({ ...draft, content: event.currentTarget.value });
              }}
            />
          </label>
        </>
      )}
      <div className="flex flex-wrap gap-2">
        <Button size="sm" disabled={disabled || !ready} onClick={onConfirm}>
          {draft.op === "schedule"
            ? t("policies.ideas.schedule.confirm")
            : t("policies.ideas.skill.confirm")}
        </Button>
        <Button
          size="sm"
          variant="outline"
          disabled={disabled}
          onClick={onCancel}
        >
          {t("policies.ideas.cancel")}
        </Button>
      </div>
    </>
  );
}

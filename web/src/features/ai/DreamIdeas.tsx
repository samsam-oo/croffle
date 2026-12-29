import { useEffect, useState } from "react";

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

const PLACES = [
  { value: "existing", label: "Existing chat" },
  { value: "new", label: "New chat each time" },
];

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
function tooLong(action: IdeaAction): string | null {
  const bytes = new TextEncoder();
  if (action.op === "schedule" && bytes.encode(action.text).length > 2048) {
    return "Shorten the prompt to 2,048 bytes or less.";
  }
  if (action.op === "skill") {
    if (bytes.encode(action.summary).length > 512)
      return "Shorten the summary to 512 bytes or less.";
    if (bytes.encode(action.content).length > 8192)
      return "Shorten the instructions to 8,192 bytes or less.";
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
  const [notice, setNotice] = useState<string | null>(null);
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

  function refresh(message: string | null) {
    setNotice(message);
    setBatch("loading");
    retry((count) => count + 1);
  }

  return (
    <SettingsRow
      label="Ideas"
      control={null}
      description={
        <>
          {notice !== null && <p role="status">{notice}</p>}
          {batch === "failed" ? (
            <Problem
              onRetry={() => {
                refresh(null);
              }}
            >
              Could not load ideas.
            </Problem>
          ) : batch === "loading" ? (
            "Loading ideas…"
          ) : batch === null ? (
            "No ideas in the last 24 hours."
          ) : (
            <Suggestions
              batch={batch}
              zone={zone}
              canSnooze={canSnooze}
              onApply={async (idea, action) => {
                setNotice(null);
                await applyIdea(engineKey, botId, idea, batch.expires, action);
                refresh(confirmed(action));
              }}
              onStale={() => {
                refresh(STALE_IDEA);
              }}
            />
          )}
        </>
      }
    />
  );
}

export const STALE_IDEA =
  "That idea changed or expired. Check the latest suggestions.";

/** What `action` did, once the engine confirmed it. */
export function confirmed(action: IdeaAction): string {
  switch (action.op) {
    case "later":
      return "Hidden for one hour.";
    case "dismiss":
      return "This bot won’t suggest that idea again.";
    case "schedule":
      return action.new_chat
        ? "Automation created. Each run opens a new chat."
        : "Automation created for this bot’s primary direct chat.";
    case "skill":
      return "Skill draft saved and disabled.";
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
  const [error, setError] = useState<string | null>(null);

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
          setError("The limit for this action has been reached.");
        } else if (
          reason instanceof RequestError &&
          reason.status === 400 &&
          (action.op === "schedule" || action.op === "skill")
        ) {
          setError(
            action.op === "schedule"
              ? "Check the prompt, five-field cron expression and time zone."
              : "Check the skill title, summary and instructions.",
          );
        } else {
          setError(
            "Could not confirm this action. Check the latest ideas before trying again.",
          );
        }
      },
    );
  }

  return (
    <>
      <ul className="mt-2 flex min-w-0 flex-col gap-3">
        {batch.ideas.map((idea) => (
          <li key={idea} className="flex flex-col gap-2">
            <p className="wrap-anywhere text-foreground">{idea}</p>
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
                  Create automation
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
                  Save skill draft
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
                    Later (1 hour)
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
                  Don’t suggest again
                </Button>
              </div>
            ) : null}
          </li>
        ))}
      </ul>
      <Problem>{error}</Problem>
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
            Prompt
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
            Cron expression
            <Input
              disabled={disabled}
              maxLength={128}
              value={draft.cron}
              onChange={(event) => {
                onChange({ ...draft, cron: event.currentTarget.value });
              }}
            />
          </label>
          <p>Minute, hour, day of month, month, weekday.</p>
          <div className="flex flex-wrap items-center gap-2">
            Automation time zone
            <ZoneSelect
              label="Automation time zone"
              disabled={disabled}
              zone={draft.zone}
              onChange={(zone) => {
                onChange({ ...draft, zone });
              }}
            />
          </div>
          <div className="flex flex-wrap items-center gap-2">
            Runs in
            <SettingsSelect
              aria-label="Runs in"
              disabled={disabled}
              value={draft.new_chat ? "new" : "existing"}
              options={PLACES}
              onValueChange={(place) => {
                onChange({ ...draft, new_chat: place === "new" });
              }}
            />
          </div>
        </>
      ) : (
        <>
          <label>
            Skill title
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
            Summary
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
            Instructions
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
            ? "Confirm automation"
            : "Save disabled draft"}
        </Button>
        <Button
          size="sm"
          variant="outline"
          disabled={disabled}
          onClick={onCancel}
        >
          Cancel
        </Button>
      </div>
    </>
  );
}

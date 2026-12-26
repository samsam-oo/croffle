import { type KeyboardEvent, useId, useRef, useState } from "react";

import {
  Button,
  SettingsGroup,
  SettingsRow,
  SettingsSection,
  SettingsSelect,
} from "../../ui";
import { ASKING_ID, botPanelHref } from "../settings/botPanels";
import { Confirm } from "../settings/McpPage";
import { Problem } from "../settings/Problem";
import {
  ASKING_MODES,
  type AskingMode,
  forgetAnswers,
  isAskingMode,
} from "./askingMode";
import { errorCode } from "./names";
import { shownPolicy } from "./policyAutosave";
import { PolicyNotices, PolicyStatus, type PolicyTexts } from "./PolicyNotices";
import type { PolicySettings } from "./usePolicies";

/** How the page names a mode and when a bot in it asks. */
interface ModeText {
  readonly label: string;
  readonly description: string;
}

const MODES: Readonly<Record<AskingMode, ModeText>> = {
  autonomous: {
    label: "Autonomous",
    description: "Asks only when it cannot go on without your answer.",
  },
  balanced: {
    label: "Balanced",
    description:
      "Asks when your answer matters to the result and it cannot find it out itself.",
  },
  collaborative: {
    label: "Collaborative",
    description: "Also asks about your preferences and choices along the way.",
  },
};

const MODE_OPTIONS = ASKING_MODES.map((value) => ({
  value,
  label: MODES[value].label,
}));

const TEXTS: PolicyTexts = {
  name: "asking mode",
  unavailable: "The asking mode is not available right now.",
  stale: "Could not refresh the asking mode. Showing the last loaded one.",
  missing: "This bot's asking mode is not available yet.",
};

/**
 * Deletes every answer the bot remembers, after asking for confirmation.
 * The focus returns to the button that asked; Escape keeps the answers.
 */
function ForgetRow({
  engineKey,
  botId,
}: {
  readonly engineKey: string;
  readonly botId: number;
}) {
  const [asked, setAsked] = useState(false);
  const [state, setState] = useState<"idle" | "busy" | "done">("idle");
  const [problem, setProblem] = useState<string | null>(null);
  const opener = useRef<HTMLButtonElement>(null);
  const panelId = useId();
  const busy = state === "busy";

  const close = () => {
    setAsked(false);
    opener.current?.focus();
  };
  const forget = () => {
    close();
    setProblem(null);
    setState("busy");
    forgetAnswers(engineKey, botId).then(
      () => {
        setState("done");
      },
      (error: unknown) => {
        setState("idle");
        switch (errorCode(error)) {
          case "invalid":
            setProblem("Not forgotten: the engine refused this.");
            break;
          case "limited":
            setProblem("Not forgotten: too many changes. Retry in a moment.");
            break;
          default:
            setProblem("Not forgotten: the engine is unreachable.");
        }
      },
    );
  };

  /** On both the button and what it opened, as either may have the focus. */
  const escape = (event: KeyboardEvent<HTMLElement>) => {
    if (event.key === "Escape" && asked) {
      event.preventDefault();
      close();
    }
  };

  return (
    <>
      <SettingsRow
        label="Remembered answers"
        description={
          <>
            This bot may remember preferences from your answers for future
            direct chats.{" "}
            <span role="status" aria-label="Remembered answers">
              {busy ? "Forgetting…" : state === "done" ? "Forgotten." : ""}
            </span>
          </>
        }
        control={
          <Button
            ref={opener}
            size="sm"
            variant="secondary"
            aria-expanded={asked}
            aria-controls={asked ? panelId : undefined}
            // Not `disabled`, which would drop the focus it just got back.
            aria-disabled={busy}
            data-settings-escape={asked ? "" : undefined}
            onKeyDown={escape}
            onClick={() => {
              if (!busy) {
                setProblem(null);
                setState("idle");
                setAsked(!asked);
              }
            }}
          >
            <span className="relative">
              Forget{" "}
              {/* On a phone the row's own label beside it says the rest. */}
              <span className="max-sm:sr-only">remembered answers</span>
            </span>
          </Button>
        }
      />
      {asked ? (
        <div
          id={panelId}
          data-settings-escape=""
          onKeyDown={escape}
          className="mx-3 mb-2 rounded-lg bg-surface-sunken p-3"
        >
          <Confirm
            question="Forget every answer this bot remembers? This cannot be undone."
            confirm="Forget answers"
            keep="Keep"
            destructive
            busy={false}
            onConfirm={forget}
            onKeep={close}
          />
        </div>
      ) : null}
      {problem === null ? null : (
        <div className="px-3 pb-2">
          <Problem onRetry={forget}>{problem}</Problem>
        </div>
      )}
    </>
  );
}

/**
 * The Asking section of a bot's settings: how often it asks the user a
 * question, whatever its approvals are, and forgetting the answers it
 * remembers. A mode is saved at once; there is no Save button.
 */
export function Asking({
  settings,
  engineKey,
  botId,
}: {
  readonly settings: PolicySettings<AskingMode>;
  readonly engineKey: string;
  readonly botId: number;
}) {
  const { snapshot, store } = settings;
  const mode = shownPolicy(snapshot, botId);
  return (
    <SettingsSection
      id={ASKING_ID}
      href={botPanelHref(botId, ASKING_ID)}
      title="Asking"
      busy={snapshot.stored === null && snapshot.load === "loading"}
      description={
        <>
          How often this bot asks you questions while it works. This does not
          change its approvals. Changes apply from the bot&apos;s next reply.{" "}
          <PolicyStatus settings={settings} botId={botId} />
        </>
      }
    >
      <PolicyNotices settings={settings} botId={botId} texts={TEXTS} />
      {mode === null ? null : (
        <SettingsGroup>
          <SettingsRow
            label="Asking mode"
            description={MODES[mode].description}
            control={
              <SettingsSelect
                aria-label="Asking mode"
                value={mode}
                options={MODE_OPTIONS}
                onValueChange={(value) => {
                  if (isAskingMode(value)) {
                    store.change(botId, value);
                  }
                }}
              />
            }
          />
          <ForgetRow engineKey={engineKey} botId={botId} />
        </SettingsGroup>
      )}
    </SettingsSection>
  );
}

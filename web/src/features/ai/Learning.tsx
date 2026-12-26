import { useEffect, useState } from "react";

import {
  SettingsGroup,
  SettingsRow,
  SettingsSection,
  SettingsSelect,
} from "../../ui";
import { botPanelHref, LEARNING_ID } from "../settings/botPanels";
import { SwitchRow, TextRow } from "../settings/ChannelRows";
import { Problem } from "../settings/Problem";
import type { ApprovalMode } from "./approvalPolicy";
import {
  loadIdeas,
  MAX_SKILL_STEPS,
  MIN_SKILL_STEPS,
  parseSkillSteps,
  type LearningPolicy,
} from "./learningPolicy";
import { shownPolicy } from "./policyAutosave";
import { PolicyNotices, PolicyStatus, type PolicyTexts } from "./PolicyNotices";
import type { PolicySettings } from "./usePolicies";

const TEXTS: PolicyTexts = {
  name: "automatic learning",
  unavailable: "Automatic learning settings are not available right now.",
  stale:
    "Could not refresh the automatic learning settings. Showing the last loaded ones.",
  missing: "This bot's automatic learning settings are not available yet.",
};

const STEPS_RANGE = `${String(MIN_SKILL_STEPS)} to ${String(MAX_SKILL_STEPS)}`;

const HOURS = Array.from({ length: 24 }, (_, value) => ({
  value,
  label: `${String(value).padStart(2, "0")}:00`,
}));

/** Mounted only while Dream is on. Reopening the page fetches fresh ideas. */
function Ideas({
  engineKey,
  botId,
}: {
  readonly engineKey: string;
  readonly botId: number;
}) {
  const [attempt, retry] = useState(0);
  const [ideas, setIdeas] = useState<string[] | "loading" | "failed">(
    "loading",
  );
  useEffect(() => {
    let current = true;
    let timer: number | undefined;
    loadIdeas(engineKey, botId).then(
      (batch) => {
        if (!current) return;
        const remaining = batch === null ? 0 : batch.expires - Date.now();
        if (batch === null || remaining <= 0) {
          setIdeas([]);
          return;
        }
        setIdeas(batch.ideas);
        timer = window.setTimeout(() => {
          setIdeas([]);
        }, remaining);
      },
      () => {
        if (current) setIdeas("failed");
      },
    );
    return () => {
      current = false;
      window.clearTimeout(timer);
    };
  }, [engineKey, botId, attempt]);

  return (
    <SettingsRow
      label="Ideas"
      control={null}
      description={
        ideas === "failed" ? (
          <Problem
            onRetry={() => {
              setIdeas("loading");
              retry(attempt + 1);
            }}
          >
            Could not load ideas.
          </Problem>
        ) : ideas === "loading" ? (
          "Loading ideas…"
        ) : ideas.length === 0 ? (
          "No ideas in the last 24 hours."
        ) : (
          <>
            Suggestions only. The bot never acts on them. They disappear after
            24 hours.
            <ul className="list-disc pl-5 text-foreground">
              {ideas.map((idea, index) => (
                <li key={index} className="wrap-anywhere">
                  {idea}
                </li>
              ))}
            </ul>
          </>
        )
      }
    />
  );
}

/** Changes save the whole policy, including choices currently disabled. */
export function Learning({
  settings,
  engineKey,
  botId,
  skillsApproval,
}: {
  readonly settings: PolicySettings<LearningPolicy>;
  readonly engineKey: string;
  readonly botId: number;
  /** The bot's Skills approval as the engine has it; null while unknown. */
  readonly skillsApproval: ApprovalMode | null;
}) {
  const { snapshot, store } = settings;
  const learning = shownPolicy(snapshot, botId);
  const saved = snapshot.stored?.get(botId);
  const sending = snapshot.edits.get(botId)?.sending;
  return (
    <SettingsSection
      id={LEARNING_ID}
      href={botPanelHref(botId, LEARNING_ID)}
      title="Automatic learning"
      busy={snapshot.stored === null && snapshot.load === "loading"}
      description={
        <>
          croffle reviews this bot&apos;s direct chats and its Discord
          conversations in the background. The reviews are extra model calls on
          the bot&apos;s AI accounts. What happens while learning is off is not
          reviewed later. <PolicyStatus settings={settings} botId={botId} />
        </>
      }
    >
      <PolicyNotices settings={settings} botId={botId} texts={TEXTS} />
      {learning === null ? null : (
        <SettingsGroup>
          <SwitchRow
            label="Learn memories"
            description="Keeps lasting facts in MEMORY and documents, for later replies. On Discord, only where the channel lets the bot use its memory. Reviews run when the bot's conversations go quiet, or after six turns."
            checked={learning.memory}
            disabled={false}
            onChange={(memory) => {
              store.change(botId, { ...learning, memory });
            }}
          />
          <SwitchRow
            label="Dream"
            description={
              learning.memory
                ? "Compares chats with the same person to spot patterns, update memories and suggest ideas. Uses at most one extra model call a day."
                : "Paused. Turn on Learn memories to let this bot compare chats."
            }
            checked={learning.dream}
            disabled={!learning.memory}
            onChange={(dream) => {
              store.change(botId, { ...learning, dream });
            }}
          />
          <SettingsRow
            label="Dream hour (UTC)"
            description="Reviews start at or after this time, once the bot is idle."
            control={
              <SettingsSelect
                aria-label="Dream hour (UTC)"
                value={learning.dream_hour}
                options={HOURS}
                disabled={!learning.memory || !learning.dream}
                onValueChange={(hour) => {
                  store.change(botId, {
                    ...learning,
                    dream_hour: Number(hour),
                  });
                }}
              />
            }
          />
          {learning.memory &&
          learning.dream &&
          saved?.memory &&
          saved.dream &&
          (!sending || (sending.memory && sending.dream)) ? (
            <Ideas engineKey={engineKey} botId={botId} />
          ) : null}
          <SwitchRow
            label="Learn skills"
            description="Turns work that went well into reusable skills."
            checked={learning.skills}
            disabled={false}
            onChange={(skills) => {
              store.change(botId, { ...learning, skills });
            }}
          />
          {learning.skills ? (
            <>
              <TextRow
                label="Tool steps before a skill review"
                help={`Successful steps in one chat, ${STEPS_RANGE}. Fewer steps mean more model calls.`}
                value={String(learning.skill_steps)}
                placeholder="10"
                maxLength={8}
                numeric
                disabled={false}
                onCommit={(typed) => {
                  const steps = parseSkillSteps(typed);
                  if (steps === null) {
                    return `Enter a whole number from ${STEPS_RANGE}.`;
                  }
                  store.change(botId, { ...learning, skill_steps: steps });
                  return null;
                }}
              />
              <SwitchRow
                label="Turn on new skills"
                description={
                  <>
                    Only while Skills under Approvals is Auto. Changes to
                    existing skills always wait as drafts.
                    {learning.auto_enable && skillsApproval === "manual" ? (
                      <>
                        {" "}
                        <span className="text-warning">
                          Skills is on Manual, so new skills wait as drafts too.
                        </span>
                      </>
                    ) : null}
                  </>
                }
                checked={learning.auto_enable}
                disabled={false}
                onChange={(on) => {
                  store.change(botId, { ...learning, auto_enable: on });
                }}
              />
            </>
          ) : null}
        </SettingsGroup>
      )}
    </SettingsSection>
  );
}

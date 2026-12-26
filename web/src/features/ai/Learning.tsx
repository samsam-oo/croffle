import { useState } from "react";

import {
  Button,
  SettingsGroup,
  SettingsRow,
  SettingsSection,
  SettingsSelect,
} from "../../ui";
import { botPanelHref, LEARNING_ID } from "../settings/botPanels";
import { SwitchRow, TextRow } from "../settings/ChannelRows";
import type { ApprovalMode } from "./approvalPolicy";
import { Ideas, ZoneSelect } from "./DreamIdeas";
import {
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
  const [localZone] = useState(
    () => Intl.DateTimeFormat().resolvedOptions().timeZone,
  );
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
                ? "Compares conversations with the same person to spot patterns, update memories and suggest ideas. One review a day, with up to two extra attempts if it fails."
                : "Paused. Turn on Learn memories to let this bot compare chats."
            }
            checked={learning.dream}
            disabled={!learning.memory}
            onChange={(dream) => {
              store.change(botId, { ...learning, dream });
            }}
          />
          <SettingsRow
            label="Dream hour"
            description="Starts at or after this hour when the bot is idle. Failed reviews can retry after 15 minutes, then 30 minutes."
            control={
              <SettingsSelect
                aria-label="Dream hour"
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
          <SettingsRow
            label="Dream time zone"
            description={
              <div className="flex flex-col items-start gap-1">
                <span className="wrap-anywhere">
                  This device: {localZone}. Changing zones keeps the same hour.
                </span>
                <Button
                  size="sm"
                  variant="outline"
                  className="max-w-full whitespace-normal"
                  disabled={
                    !learning.memory ||
                    !learning.dream ||
                    learning.dream_zone === localZone
                  }
                  onClick={() => {
                    store.change(botId, { ...learning, dream_zone: localZone });
                  }}
                >
                  Use my local time
                </Button>
              </div>
            }
            control={
              <ZoneSelect
                label="Dream time zone"
                zone={learning.dream_zone}
                disabled={!learning.memory || !learning.dream}
                onChange={(dream_zone) => {
                  store.change(botId, { ...learning, dream_zone });
                }}
              />
            }
          />
          {learning.memory &&
          learning.dream &&
          saved?.memory &&
          saved.dream &&
          (!sending || (sending.memory && sending.dream)) ? (
            <Ideas
              engineKey={engineKey}
              botId={botId}
              zone={learning.dream_zone}
            />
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

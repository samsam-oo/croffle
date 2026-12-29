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
  stale: "Could not refresh the automatic learning settings.",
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
      action={<PolicyStatus settings={settings} botId={botId} />}
    >
      <PolicyNotices settings={settings} botId={botId} texts={TEXTS} />
      {learning === null ? null : (
        <SettingsGroup>
          <SwitchRow
            label="Learn memories"
            checked={learning.memory}
            disabled={false}
            onChange={(memory) => {
              store.change(botId, { ...learning, memory });
            }}
          />
          <SwitchRow
            label="Dream"
            description={
              learning.memory ? undefined : "Turn on Learn memories first."
            }
            checked={learning.dream}
            disabled={!learning.memory}
            onChange={(dream) => {
              store.change(botId, { ...learning, dream });
            }}
          />
          <SettingsRow
            label="Dream hour"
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

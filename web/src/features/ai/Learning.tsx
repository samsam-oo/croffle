import { SettingsGroup, SettingsSection } from "../../ui";
import { botPanelHref, LEARNING_ID } from "../settings/botPanels";
import { SwitchRow, TextRow } from "../settings/ChannelRows";
import type { ApprovalMode } from "./approvalPolicy";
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

/**
 * The Automatic learning section of a bot's settings: memories and skills,
 * each on its own. What only matters for skills shows while they are on and
 * is kept while they are off. Every change is saved at once; there is no
 * Save button.
 */
export function Learning({
  settings,
  botId,
  skillsApproval,
}: {
  readonly settings: PolicySettings<LearningPolicy>;
  readonly botId: number;
  /** The bot's Skills approval as the engine has it; null while unknown. */
  readonly skillsApproval: ApprovalMode | null;
}) {
  const { snapshot, store } = settings;
  const learning = shownPolicy(snapshot, botId);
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

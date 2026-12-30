import { useState } from "react";

import { t } from "../../i18n";
import {
  Button,
  SettingsGroup,
  SettingsRow,
  SettingsSection,
  SettingsSelect,
} from "../../ui";
import { botPanelHref, LEARNING_ID } from "../settings/botPanels";
import { SwitchRow, TextRow } from "../settings/ChannelRows";
import { Ideas, ZoneSelect } from "./DreamIdeas";
import {
  MAX_SKILL_STEPS,
  MIN_SKILL_STEPS,
  parseSkillSteps,
  type LearningPolicy,
} from "./learningPolicy";
import { shownPolicy } from "./policyAutosave";
import { PolicyNotices, PolicyStatus } from "./PolicyNotices";
import type { PolicySettings } from "./usePolicies";

const HOURS = Array.from({ length: 24 }, (_, value) => ({
  value,
  label: `${String(value).padStart(2, "0")}:00`,
}));

/** Changes save the whole policy, including choices currently disabled. */
export function Learning({
  settings,
  engineKey,
  botId,
}: {
  readonly settings: PolicySettings<LearningPolicy>;
  readonly engineKey: string;
  readonly botId: number;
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
      title={t("policies.learning")}
      busy={snapshot.stored === null && snapshot.load === "loading"}
      action={<PolicyStatus settings={settings} botId={botId} />}
    >
      <PolicyNotices
        settings={settings}
        botId={botId}
        texts={{
          name: t("policies.learning.name"),
          unavailable: t("policies.learning.unavailable"),
          stale: t("policies.learning.stale"),
          missing: t("policies.learning.missing"),
        }}
      />
      {learning === null ? null : (
        <SettingsGroup>
          <SwitchRow
            label={t("policies.learning.memory")}
            checked={learning.memory}
            disabled={false}
            onChange={(memory) => {
              store.change(botId, { ...learning, memory });
            }}
          />
          <SwitchRow
            label={t("policies.learning.dream")}
            description={
              learning.memory
                ? undefined
                : t("policies.learning.dream.needsMemory")
            }
            checked={learning.dream}
            disabled={!learning.memory}
            onChange={(dream) => {
              store.change(botId, { ...learning, dream });
            }}
          />
          <SettingsRow
            label={t("policies.learning.dream.hour")}
            control={
              <SettingsSelect
                aria-label={t("policies.learning.dream.hour")}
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
            label={t("policies.learning.dream.zone")}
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
                {t("policies.learning.dream.zone.local")}
              </Button>
            }
            control={
              <ZoneSelect
                label={t("policies.learning.dream.zone")}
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
            label={t("policies.learning.skills")}
            checked={learning.skills}
            disabled={false}
            onChange={(skills) => {
              store.change(botId, { ...learning, skills });
            }}
          />
          {learning.skills ? (
            <>
              <TextRow
                label={t("policies.learning.steps")}
                value={String(learning.skill_steps)}
                placeholder="10"
                maxLength={8}
                numeric
                disabled={false}
                onCommit={(typed) => {
                  const steps = parseSkillSteps(typed);
                  if (steps === null) {
                    return () =>
                      t("policies.learning.steps.range", {
                        min: MIN_SKILL_STEPS,
                        max: MAX_SKILL_STEPS,
                      });
                  }
                  store.change(botId, { ...learning, skill_steps: steps });
                  return null;
                }}
              />
              <SwitchRow
                label={t("policies.learning.enable")}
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

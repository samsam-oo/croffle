import { useState } from "react";

import { t, type PlainKey } from "../../i18n";
import { Switch } from "../../ui";
import { MAX_ENABLED_SKILL_BYTES } from "../profile/api";
import {
  actOnSkill,
  skillProblem,
  unfit,
  type Skill,
  type SkillText,
} from "./api";

/** Turns a skill on or off at once, as it is now. */
export function SkillSwitch({
  engineKey,
  skill,
  label,
  disabled,
  onChanged,
  onProblem,
}: {
  readonly engineKey: string;
  readonly skill: Skill;
  readonly label: string;
  readonly disabled: boolean;
  readonly onChanged: (skill: Skill) => void;
  /** Null once it is tried again. */
  readonly onProblem: (problem: PlainKey | null) => void;
}) {
  /** What was chosen, while it is being saved. */
  const [wanted, setWanted] = useState<boolean | null>(null);
  return (
    <Switch
      label={label}
      checked={wanted ?? skill.enabled}
      disabled={disabled}
      onCheckedChange={(next) => {
        if (wanted !== null) return;
        setWanted(next);
        onProblem(null);
        actOnSkill(engineKey, skill, next ? "enable" : "disable")
          .then(onChanged, (error: unknown) => {
            onProblem(skillProblem(error));
          })
          .finally(() => {
            setWanted(null);
          });
      }}
    />
  );
}

/** Why it cannot be turned on or shared as it is. */
export function SkillLimit({
  skill,
}: {
  readonly skill: Pick<SkillText, "summary" | "content">;
}) {
  const reason = unfit(skill);
  return reason === null ? null : (
    <p className="text-sm text-muted-foreground">
      {reason === "long"
        ? t("skills.tooLong", { size: MAX_ENABLED_SKILL_BYTES })
        : t("skills.incomplete")}
    </p>
  );
}

import { Pencil } from "lucide-react";
import { useRef, useState } from "react";

import { t, type PlainKey } from "../../i18n";
import { Button, DialogExit } from "../../ui";
import type { Bot } from "../connection";
import { Problem } from "../settings/Problem";
import { unfit, type SkillText } from "./api";
import { SkillLimit, SkillSwitch } from "./SkillControls";
import { SkillDetail } from "./SkillDetail";

/** What can be done with a skill read in a bot's profile. */
export function BotSkill({
  engineKey,
  online,
  skill,
  bots,
  onChanged,
  onStale,
  onDeleted,
}: {
  readonly engineKey: string;
  readonly online: boolean;
  /** Its current version. */
  readonly skill: SkillText;
  readonly bots: readonly Bot[];
  readonly onChanged: (skill: SkillText) => void;
  /** It is no longer as shown, so it should be read again. */
  readonly onStale: () => void;
  readonly onDeleted: () => void;
}) {
  const button = useRef<HTMLButtonElement>(null);
  const [open, setOpen] = useState(false);
  const [problem, setProblem] = useState<PlainKey | null>(null);
  return (
    <div className="flex min-w-0 flex-col gap-3">
      <div
        className="
          flex items-center justify-between gap-4 rounded-2xl bg-surface p-4
        "
      >
        <div className="flex min-w-0 flex-col">
          <span className="text-base font-medium">{t("skills.switch")}</span>
          <span className="text-sm text-muted-foreground">
            {t("skills.switch.hint")}
          </span>
        </div>
        <SkillSwitch
          engineKey={engineKey}
          skill={skill}
          label={t("skills.switch")}
          disabled={!online || (!skill.enabled && unfit(skill) !== null)}
          onChanged={(next) => {
            onChanged({ ...next, content: skill.content });
          }}
          onProblem={(next) => {
            setProblem(next);
            if (next === "skills.problem.changed") onStale();
          }}
        />
      </div>
      <SkillLimit skill={skill} />
      <Button
        ref={button}
        size="sm"
        variant="secondary"
        className="order-first self-end"
        disabled={!online}
        onClick={() => {
          setProblem(null);
          setOpen(true);
        }}
      >
        <Pencil aria-hidden="true" className="size-4" />
        {t("skills.edit.action")}
      </Button>
      <Problem>{problem === null ? null : t(problem)}</Problem>
      {online ? null : (
        <p role="status" className="text-sm text-muted-foreground">
          {t("skills.offline")}
        </p>
      )}
      <DialogExit>
        {open ? (
          <SkillDetail
            engineKey={engineKey}
            online={online}
            id={skill.id}
            bots={bots}
            revision={skill.version}
            returnFocus={button}
            onChanged={onChanged}
            onDeleted={onDeleted}
            onClose={() => {
              setOpen(false);
            }}
          />
        ) : null}
      </DialogExit>
    </div>
  );
}

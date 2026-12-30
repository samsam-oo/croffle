import { Pencil, Trash2 } from "lucide-react";
import { useRef, useState, type ReactNode } from "react";

import { t, type PlainKey } from "../../i18n";
import {
  Button,
  Dialog,
  DialogClose,
  DialogContent,
  DialogDescription,
  DialogExit,
  DialogFooter,
  DialogHeader,
  DialogTitle,
  DialogTrigger,
  Switch,
} from "../../ui";
import type { Bot } from "../connection";
import { MAX_ENABLED_SKILL_BYTES } from "../profile/api";
import { Problem } from "../settings/Problem";
import {
  actOnSkill,
  conflictOf,
  deleteSkill,
  isConflict,
  skillProblem,
  unfit,
  type Skill,
  type SkillText,
} from "./api";
import { SkillForm } from "./SkillForm";
import { SkillSharing } from "./SkillSharing";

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

/** A button that asks before it does what it says. */
function Ask<T>({
  engineKey,
  skill,
  icon,
  label,
  question,
  detail,
  confirm,
  destructive = false,
  disabled,
  taken = "skills.problem.changed",
  children,
  run,
  onDone,
  onStale,
}: {
  readonly engineKey: string;
  readonly skill: SkillText;
  readonly icon: ReactNode;
  readonly label: string;
  readonly question: string;
  readonly detail: string;
  readonly confirm: string;
  readonly destructive?: boolean;
  readonly disabled: boolean;
  /** What to say when the name is taken where it would go. */
  readonly taken?: PlainKey;
  readonly children?: ReactNode;
  /** Does it to the skill as it was when asked. */
  readonly run: (skill: SkillText) => Promise<T>;
  readonly onDone: (result: T) => void;
  readonly onStale: () => void;
}) {
  /** What was shown when the question came up; null while closed. */
  const [asked, setAsked] = useState<SkillText | null>(null);
  const [busy, setBusy] = useState(false);
  const [failure, setFailure] = useState<PlainKey | null>(null);
  /** It is no longer what was shown, so the same request cannot succeed. */
  const [stale, setStale] = useState(false);

  const act = async (target: SkillText) => {
    setBusy(true);
    setFailure(null);
    try {
      const result = await run(target);
      // Together, so that the question does not change while it leaves.
      setAsked(null);
      onDone(result);
    } catch (error) {
      if (!isConflict(error)) {
        setFailure(skillProblem(error));
      } else if ((await conflictOf(engineKey, target)).taken) {
        setFailure(taken);
      } else {
        setFailure("skills.problem.changed");
        setStale(true);
        onStale();
      }
    } finally {
      setBusy(false);
    }
  };

  return (
    <Dialog
      open={asked !== null}
      onOpenChange={(open) => {
        if (busy) return;
        setAsked(open ? skill : null);
        setFailure(null);
        setStale(false);
      }}
    >
      <DialogTrigger asChild>
        <Button size="sm" variant="secondary" disabled={disabled}>
          {icon}
          {label}
        </Button>
      </DialogTrigger>
      <DialogContent
        aria-busy={busy}
        closeDisabled={busy}
        closeLabel={t("common.close")}
        onKeyDown={(event) => {
          event.stopPropagation();
        }}
      >
        <DialogHeader>
          <DialogTitle>{question}</DialogTitle>
          <DialogDescription>{detail}</DialogDescription>
        </DialogHeader>
        {children}
        <Problem>{failure === null ? null : t(failure)}</Problem>
        <DialogFooter>
          <DialogClose asChild>
            <Button variant="secondary" disabled={busy}>
              {t("skills.cancel")}
            </Button>
          </DialogClose>
          <Button
            variant={destructive ? "destructive" : "default"}
            disabled={busy || stale || disabled}
            aria-busy={busy}
            onClick={() => {
              if (asked !== null) void act(asked);
            }}
          >
            {confirm}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}

/** Everything that can be done with a skill, under its title. */
export function SkillControls({
  engineKey,
  online,
  skill,
  bots,
  botId,
  onChanged,
  onStale,
  onDeleted,
  heading,
}: {
  readonly engineKey: string;
  readonly online: boolean;
  /** Its current version. */
  readonly skill: SkillText;
  readonly bots: readonly Bot[];
  /** The bot whose profile shows it, or the one the chat is with. */
  readonly botId: number | undefined;
  readonly onChanged: (skill: SkillText) => void;
  /** It is no longer as shown, so it should be read again. */
  readonly onStale: () => void;
  readonly onDeleted: () => void;
  readonly heading?: ReactNode;
}) {
  const editButton = useRef<HTMLButtonElement>(null);
  const [editing, setEditing] = useState(false);
  const [problem, setProblem] = useState<PlainKey | null>(null);
  const { content, enabled, shared } = skill;
  const fit = unfit(skill) === null;
  const change = (next: Skill) => {
    onChanged({ ...next, content });
  };
  return (
    <div className="flex min-w-0 flex-col gap-3">
      <div
        className="
          flex items-center justify-between gap-4 rounded-2xl bg-surface p-4
        "
      >
        <div className="flex min-w-0 flex-col">
          <span className="text-base font-medium">{t("skills.switch")}</span>
          <span className="text-sm wrap-anywhere text-muted-foreground">
            {skill.visibility === "selected"
              ? t("skills.activation.selected", {
                  count: new Set([
                    ...(skill.bot_ids ?? []),
                    ...(skill.bot_id === null ? [] : [skill.bot_id]),
                  ]).size,
                })
              : t(
                  skill.visibility === "all"
                    ? "skills.scope.all"
                    : "skills.scope.one",
                )}
          </span>
        </div>
        <SkillSwitch
          engineKey={engineKey}
          skill={skill}
          label={t("skills.switch")}
          disabled={!online || (!enabled && !fit)}
          onChanged={change}
          onProblem={(next) => {
            setProblem(next);
            if (next === "skills.problem.changed") onStale();
          }}
        />
      </div>
      <SkillLimit skill={skill} />
      <SkillSharing
        engineKey={engineKey}
        skill={skill}
        bots={bots}
        fit={fit}
        disabled={!online}
        onChanged={change}
        onStale={onStale}
      />
      <div className="order-first flex items-center justify-between gap-3">
        {heading}
        <div className="ml-auto flex shrink-0 gap-2">
          <Button
            ref={editButton}
            size="sm"
            variant="secondary"
            disabled={!online}
            onClick={() => {
              setProblem(null);
              setEditing(true);
            }}
          >
            <Pencil aria-hidden="true" className="size-4" />
            {t("skills.edit.action")}
          </Button>
          <Ask
            engineKey={engineKey}
            skill={skill}
            disabled={!online}
            icon={<Trash2 aria-hidden="true" className="size-4" />}
            label={t("skills.delete")}
            question={t("skills.delete.question")}
            detail={t(shared ? "skills.delete.all" : "skills.delete.one")}
            confirm={t("skills.delete.confirm")}
            destructive
            run={(from) => deleteSkill(engineKey, from)}
            onDone={onDeleted}
            onStale={onStale}
          />
        </div>
      </div>
      <Problem>{problem === null ? null : t(problem)}</Problem>
      {online ? null : (
        <p role="status" className="text-sm text-muted-foreground">
          {t("skills.offline")}
        </p>
      )}
      <DialogExit>
        {editing ? (
          <SkillForm
            engineKey={engineKey}
            online={online}
            skill={skill}
            botId={botId ?? null}
            bots={bots}
            returnFocus={editButton}
            onSaved={(saved) => {
              setEditing(false);
              onChanged(saved);
            }}
            onStale={onStale}
            onClose={() => {
              setEditing(false);
            }}
          />
        ) : null}
      </DialogExit>
    </div>
  );
}

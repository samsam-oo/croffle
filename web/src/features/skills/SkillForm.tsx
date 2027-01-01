import {
  useEffect,
  useId,
  useRef,
  useState,
  type RefObject,
  type SubmitEvent,
} from "react";

import { t, type PlainKey } from "../../i18n";
import {
  Button,
  DetailPage,
  DialogCancel,
  SettingsSelect,
  Switch,
} from "../../ui";
import type { Bot } from "../connection";
import { botLabels } from "../labels";
import { FormProblem } from "../settings/FormProblem";
import { createSkill, isConflict, skillProblem, type Skill } from "./api";
import { SkillFields, useSkillWords } from "./SkillFields";

/**
 * A new skill, and whether it is on at first. It is only for the bot it is
 * made for.
 */
export function SkillForm({
  engineKey,
  online,
  botId,
  bots = [],
  returnFocus,
  onSaved,
  onClose,
}: {
  readonly engineKey: string;
  readonly online: boolean;
  /** The bot it is for, or that is suggested among `bots`. */
  readonly botId?: number | undefined;
  /** Those to choose from; none where `botId` is the one. */
  readonly bots?: readonly Bot[];
  readonly returnFocus: RefObject<HTMLElement | null>;
  readonly onSaved: (skill: Skill) => void;
  readonly onClose: () => void;
}) {
  const id = useId();
  const working = useRef(false);
  const [busy, setBusy] = useState(false);
  const [failure, setFailure] = useState<PlainKey | null>(null);
  const [enabled, setEnabled] = useState(true);
  const [firstOwner] = useState(botId ?? bots[0]?.id);
  const [owner, setOwner] = useState(firstOwner);
  const words = useSkillWords(null, true);
  const { title, wanted } = words;

  // Only once the page holds the focus; see `ScheduleForm`.
  useEffect(() => {
    const frame = requestAnimationFrame(() => {
      title.current?.focus();
    });
    return () => {
      cancelAnimationFrame(frame);
    };
  }, [title]);

  const submit = (event: SubmitEvent<HTMLFormElement>) => {
    event.preventDefault();
    if (working.current) return;
    setFailure(null);
    if (!words.check() || owner === undefined) return;
    working.current = true;
    setBusy(true);
    createSkill(engineKey, { ...wanted, enabled, bot_id: owner })
      .then(onSaved, (error: unknown) => {
        if (isConflict(error)) {
          setFailure("skills.form.taken");
          title.current?.focus();
        } else setFailure(skillProblem(error));
      })
      .finally(() => {
        working.current = false;
        setBusy(false);
      });
  };

  return (
    <DetailPage
      title={t("skills.new")}
      onClose={onClose}
      returnFocus={returnFocus}
      dirty={!busy && (words.dirty || !enabled || owner !== firstOwner)}
      footer={
        <>
          <DialogCancel />
          <Button
            type="submit"
            form={`${id}-form`}
            disabled={!online}
            aria-busy={busy}
          >
            {t(busy ? "skills.creating" : "skills.create")}
          </Button>
        </>
      }
    >
      <form
        id={`${id}-form`}
        noValidate
        onSubmit={submit}
        className="flex flex-col gap-4"
      >
        <SkillFields id={id} words={words} />
        {bots.length > 0 ? (
          <div className="flex flex-col gap-1">
            <label htmlFor={`${id}-owner`} className="text-sm font-medium">
              {t("skills.bot")}
            </label>
            <SettingsSelect
              id={`${id}-owner`}
              value={owner ?? ""}
              options={[...botLabels(bots)].map(([value, label]) => ({
                value,
                label,
              }))}
              onValueChange={(value) => {
                setOwner(Number(value));
              }}
            />
          </div>
        ) : null}
        <div className="flex items-center justify-between gap-4">
          <span className="text-base font-medium">
            {t("skills.enableOnSave")}
          </span>
          <Switch
            label={t("skills.enableOnSave")}
            checked={enabled}
            onCheckedChange={setEnabled}
          />
        </div>
        {online ? null : (
          <p role="status" className="text-sm text-muted-foreground">
            {t("skills.offline")}
          </p>
        )}
        <FormProblem>{failure === null ? null : t(failure)}</FormProblem>
      </form>
    </DetailPage>
  );
}

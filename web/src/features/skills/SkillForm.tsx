import {
  useEffect,
  useId,
  useRef,
  useState,
  type ReactNode,
  type RefObject,
  type SubmitEvent,
} from "react";

import { formatNumber, t, type PlainKey } from "../../i18n";
import {
  Button,
  DetailDialog,
  DialogCancel,
  Input,
  SettingsSelect,
  Switch,
  Textarea,
} from "../../ui";
import type { Bot } from "../connection";
import { botLabels } from "../labels";
import { exceedsBytes, MAX_ENABLED_SKILL_BYTES } from "../profile/api";
import { FormProblem } from "../settings/FormProblem";
import {
  actOnSkill,
  conflictOf,
  createSkill,
  isConflict,
  MAX_SUMMARY_BYTES,
  MAX_TITLE_CHARS,
  skillProblem,
  updateSkill,
  type Edit,
  type Skill,
  type SkillText,
  type SkillVisibility,
} from "./api";
import { SkillScopeChoices } from "./SkillSharing";

function Field({
  id,
  label,
  hint,
  problem,
  children,
}: {
  readonly id: string;
  readonly label: string;
  readonly hint?: string;
  readonly problem: string | null;
  readonly children: ReactNode;
}) {
  return (
    <div className="flex flex-col gap-1">
      <label htmlFor={id} className="text-sm font-medium">
        {label}
      </label>
      {children}
      {problem !== null ? (
        <p id={`${id}-note`} role="alert" className="text-xs text-destructive">
          {problem}
        </p>
      ) : hint === undefined ? null : (
        <p id={`${id}-note`} className="text-xs text-muted-foreground">
          {hint}
        </p>
      )}
    </div>
  );
}

/**
 * The texts of a new skill or of an existing one, and whether it is on once
 * saved: a change turns a skill off, so saving says so in the same step.
 */
export function SkillForm({
  engineKey,
  online,
  skill,
  botId,
  bots = [],
  returnFocus,
  onSaved,
  onStale,
  onClose,
}: {
  readonly engineKey: string;
  readonly online: boolean;
  /** The one to edit; null for a new one. */
  readonly skill: SkillText | null;
  /**
   * The bot a new one is for, unless it is chosen for all; null where only
   * those for all are made.
   */
  readonly botId: number | null;
  readonly bots?: readonly Bot[];
  readonly returnFocus: RefObject<HTMLElement | null>;
  readonly onSaved: (skill: SkillText) => void;
  /** The one to edit is no longer as shown. */
  readonly onStale: () => void;
  readonly onClose: () => void;
}) {
  const id = useId();
  const title = useRef<HTMLInputElement>(null);
  const summary = useRef<HTMLTextAreaElement>(null);
  const content = useRef<HTMLTextAreaElement>(null);
  const working = useRef(false);
  const [busy, setBusy] = useState(false);
  const [failure, setFailure] = useState<PlainKey | null>(null);
  /**
   * What the edit is of. It stays when the skill changes meanwhile, so that
   * the engine refuses to overwrite that, and only then becomes the new one.
   */
  const [base, setBase] = useState(skill);
  // Without what was not touched, which then shows the skill's own.
  const [typed, setTyped] = useState<Edit>({});
  const [enabled, setEnabled] = useState(skill?.enabled ?? true);
  const [visibility, setVisibility] = useState<SkillVisibility>(
    botId === null ? "all" : "owner",
  );
  const [firstOwner] = useState(botId ?? bots[0]?.id ?? null);
  const [owner, setOwner] = useState(firstOwner);
  const [botIds, setBotIds] = useState<readonly number[]>([]);
  /** Problems show from the first try on, and go as they are solved. */
  const [tried, setTried] = useState(false);

  // Only once the dialog holds the focus; see `ScheduleForm`.
  const creating = skill === null;
  useEffect(() => {
    if (!creating) return;
    const frame = requestAnimationFrame(() => {
      title.current?.focus();
    });
    return () => {
      cancelAnimationFrame(frame);
    };
  }, [creating]);

  const shared = base?.shared ?? visibility !== "owner";
  const shown = {
    title: typed.title ?? base?.title ?? "",
    summary: typed.summary ?? base?.summary ?? "",
    content: typed.content ?? base?.content ?? "",
  };
  const wanted = {
    ...shown,
    title: shown.title.trim(),
    summary: shown.summary.trim(),
  };
  const edit: Edit = {
    ...(typed.title === undefined || wanted.title === base?.title
      ? {}
      : { title: wanted.title }),
    ...(typed.summary === undefined || wanted.summary === base?.summary
      ? {}
      : { summary: wanted.summary }),
    ...(typed.content === undefined || wanted.content === base?.content
      ? {}
      : { content: wanted.content }),
  };
  const dirty =
    shown.title !== (base?.title ?? "") ||
    shown.summary !== (base?.summary ?? "") ||
    shown.content !== (base?.content ?? "") ||
    enabled !== (base?.enabled ?? true) ||
    visibility !== (botId === null ? "all" : "owner") ||
    owner !== firstOwner ||
    botIds.length > 0;
  /** An old text over the limits may stay while the skill stays off. */
  const checks = (field: keyof Edit) =>
    base === null || enabled || shared || edit[field] !== undefined;
  const problems = {
    title: !checks("title")
      ? null
      : wanted.title === ""
        ? t("skills.title.missing")
        : Array.from(wanted.title).length > MAX_TITLE_CHARS
          ? t("skills.title.long", { max: MAX_TITLE_CHARS })
          : null,
    summary: !checks("summary")
      ? null
      : wanted.summary === ""
        ? t("skills.summary.missing")
        : exceedsBytes(wanted.summary, MAX_SUMMARY_BYTES)
          ? t("skills.shorten", { size: MAX_SUMMARY_BYTES })
          : null,
    content: !checks("content")
      ? null
      : wanted.content.trim() === ""
        ? t("skills.content.missing")
        : exceedsBytes(wanted.content, MAX_ENABLED_SKILL_BYTES)
          ? t("skills.shorten", { size: MAX_ENABLED_SKILL_BYTES })
          : null,
  };
  const visible = (field: keyof Edit) => (tried ? problems[field] : null);

  const save = (): Promise<Skill> => {
    if (base === null) {
      if (visibility === "all") {
        return createSkill(engineKey, {
          ...wanted,
          enabled,
          visibility: "all",
          ...(owner === null ? {} : { bot_id: owner }),
        });
      }
      if (owner === null) return Promise.reject(new Error("missing owner"));
      return visibility === "selected"
        ? createSkill(engineKey, {
            ...wanted,
            enabled,
            visibility,
            bot_id: owner,
            bot_ids: botIds,
          })
        : createSkill(engineKey, {
            ...wanted,
            enabled,
            visibility,
            bot_id: owner,
          });
    }
    if (Object.keys(edit).length > 0) {
      return updateSkill(engineKey, base, edit, enabled);
    }
    return enabled === base.enabled
      ? Promise.resolve(base)
      : actOnSkill(engineKey, base, enabled ? "enable" : "disable");
  };

  const refused = async (error: unknown) => {
    if (!isConflict(error)) {
      setFailure(skillProblem(error));
      return;
    }
    const { taken, latest } =
      base === null
        ? { taken: true, latest: null }
        : await conflictOf(engineKey, base);
    if (taken) {
      setFailure("skills.form.taken");
      title.current?.focus();
      return;
    }
    if (latest !== null) setBase(latest);
    setFailure("skills.form.changed");
    onStale();
  };

  const submit = (event: SubmitEvent<HTMLFormElement>) => {
    event.preventDefault();
    if (working.current) return;
    setTried(true);
    setFailure(null);
    const wrong =
      problems.title !== null
        ? title
        : problems.summary !== null
          ? summary
          : problems.content !== null
            ? content
            : null;
    if (wrong !== null) {
      wrong.current?.focus();
      return;
    }
    working.current = true;
    setBusy(true);
    save()
      .then((saved) => {
        onSaved({ ...saved, content: wanted.content });
      }, refused)
      .finally(() => {
        working.current = false;
        setBusy(false);
      });
  };
  const change = (next: Edit) => {
    setTyped((before) => ({ ...before, ...next }));
  };

  return (
    <DetailDialog
      title={t(creating ? "skills.new" : "skills.edit")}
      description={t("skills.skill")}
      action={null}
      onClose={onClose}
      onEscape={undefined}
      returnFocus={returnFocus}
      dirty={dirty}
      footer={
        <>
          <DialogCancel />
          <Button
            type="submit"
            form={`${id}-form`}
            disabled={!online}
            aria-busy={busy}
          >
            {t(
              creating
                ? busy
                  ? "skills.creating"
                  : "skills.create"
                : busy
                  ? "skills.saving"
                  : "skills.save",
            )}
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
        <Field
          id={`${id}-title`}
          label={t("skills.title")}
          problem={visible("title")}
        >
          <Input
            ref={title}
            id={`${id}-title`}
            autoComplete="off"
            value={shown.title}
            aria-invalid={visible("title") !== null}
            aria-describedby={
              visible("title") === null ? undefined : `${id}-title-note`
            }
            onChange={(event) => {
              change({ title: event.currentTarget.value });
            }}
          />
        </Field>
        <Field
          id={`${id}-summary`}
          label={t("skills.summary")}
          hint={t("skills.summary.hint")}
          problem={visible("summary")}
        >
          <Textarea
            ref={summary}
            id={`${id}-summary`}
            rows={2}
            value={shown.summary}
            aria-invalid={visible("summary") !== null}
            aria-describedby={`${id}-summary-note`}
            onChange={(event) => {
              change({ summary: event.currentTarget.value });
            }}
          />
        </Field>
        <Field
          id={`${id}-content`}
          label={t("skills.content")}
          hint={t("skills.content.hint", {
            size: formatNumber(MAX_ENABLED_SKILL_BYTES),
          })}
          problem={visible("content")}
        >
          <Textarea
            ref={content}
            id={`${id}-content`}
            rows={6}
            className="composer-field-large"
            value={shown.content}
            aria-invalid={visible("content") !== null}
            aria-describedby={`${id}-content-note`}
            onChange={(event) => {
              change({ content: event.currentTarget.value });
            }}
          />
        </Field>
        {creating && bots.length > 0 ? (
          <>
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
            <SkillScopeChoices
              visibility={visibility}
              botIds={botIds}
              bots={bots}
              owner={owner}
              disabled={busy || !online}
              onChange={(next, ids) => {
                setVisibility(next);
                setBotIds(ids);
              }}
            />
          </>
        ) : null}
        <div className="flex items-center justify-between gap-4">
          <div className="flex min-w-0 flex-col">
            <span className="text-base font-medium">
              {t("skills.enableOnSave")}
            </span>
            {creating ? null : (
              <span className="text-sm text-muted-foreground">
                {t("skills.enableOnSave.hint")}
              </span>
            )}
          </div>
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
    </DetailDialog>
  );
}

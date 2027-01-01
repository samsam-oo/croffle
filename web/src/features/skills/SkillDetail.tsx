import { Trash2 } from "lucide-react";
import {
  useCallback,
  useId,
  useRef,
  useState,
  type RefObject,
  type SubmitEvent,
} from "react";

import { dateFormat, t, type PlainKey } from "../../i18n";
import {
  Badge,
  Button,
  ConfirmDialog,
  DetailPage,
  DetailFooter,
  SettingsGroup,
  SettingsRow,
  SettingsSection,
  useUnsaved,
} from "../../ui";
import type { Bot } from "../connection";
import { botLabels } from "../labels";
import {
  documentDate,
  DocumentText,
  Pending,
  VersionList,
  VERSIONS,
} from "../profile/DocumentParts";
import { useRead, type Read } from "../profile/useProfileRead";
import { FormProblem } from "../settings/FormProblem";
import { OpenRow } from "../settings/OpenRow";
import { Problem } from "../settings/Problem";
import {
  conflictOf,
  deleteSkill,
  isConflict,
  listVersions,
  readSkill,
  skillProblem,
  unfit,
  updateSkill,
  type SkillText,
} from "./api";
import { SkillLimit, SkillSwitch } from "./SkillControls";
import { SkillFields, useSkillWords } from "./SkillFields";
import { UsedBy } from "./SkillTable";

const day = dateFormat({ month: "long", day: "numeric" });

/** What `useRead` failed with, as text. */
export function failureText(failure: Read<unknown>["failure"]): string | null {
  return failure === null ? null : t(skillProblem(failure.reason));
}

/** As it was, to read only. */
function EarlierVersion({
  engineKey,
  id,
  title,
  version,
  returnFocus,
  onClose,
}: {
  readonly engineKey: string;
  readonly id: number;
  /** What it is called now. */
  readonly title: string;
  readonly version: number;
  readonly returnFocus: RefObject<HTMLElement | null>;
  readonly onClose: () => void;
}) {
  const load = useCallback(
    () => readSkill(engineKey, id, version),
    [engineKey, id, version],
  );
  const { data, failure, refresh } = useRead(load, version);
  return (
    <DetailPage
      local
      title={t("profile.version", { version: String(version) })}
      returnFocus={returnFocus}
      onClose={onClose}
    >
      {data === undefined ? (
        <Pending error={failureText(failure)} refresh={refresh} />
      ) : (
        <>
          {data.title === title ? null : (
            <p className="text-base font-medium wrap-anywhere">{data.title}</p>
          )}
          <div
            className="
              flex flex-wrap items-center gap-2 text-xs text-muted-foreground
            "
          >
            {t("profile.updated", {
              time: documentDate(new Date(data.updated_at)),
            })}
            <Badge variant="secondary">{t("profile.version.earlier")}</Badge>
          </div>
          <DocumentText summary={data.summary} content={data.content} />
        </>
      )}
    </DetailPage>
  );
}

/** Every version of a skill, of which an earlier one opens over the list. */
function History({
  engineKey,
  skill,
  returnFocus,
  onClose,
}: {
  readonly engineKey: string;
  readonly skill: SkillText;
  readonly returnFocus: RefObject<HTMLElement | null>;
  readonly onClose: () => void;
}) {
  const { id, title, version } = skill;
  const [offset, setOffset] = useState(0);
  const [opened, setOpened] = useState<number | null>(null);
  const opener = useRef<HTMLElement | null>(null);
  const load = useCallback(
    () => listVersions(engineKey, id, offset, VERSIONS),
    [engineKey, id, offset],
  );
  const { data, failure, refresh } = useRead(load, version);
  return (
    <DetailPage
      local
      title={t("skills.versions")}
      returnFocus={returnFocus}
      onClose={onClose}
    >
      {data === undefined ? (
        <Pending error={failureText(failure)} refresh={refresh} />
      ) : (
        <VersionList
          data={data}
          offset={offset}
          onPage={setOffset}
          onVersion={(next) => {
            opener.current =
              document.activeElement instanceof HTMLElement
                ? document.activeElement
                : null;
            if (next === undefined) onClose();
            else setOpened(next);
          }}
        />
      )}
      {opened === null ? null : (
        <EarlierVersion
          key={opened}
          engineKey={engineKey}
          id={id}
          title={title}
          version={opened}
          returnFocus={opener}
          onClose={() => {
            setOpened(null);
          }}
        />
      )}
    </DetailPage>
  );
}

/** A button that deletes the skill as it is shown, once that is confirmed. */
function Delete({
  engineKey,
  skill,
  disabled,
  onDone,
  onStale,
}: {
  readonly engineKey: string;
  readonly skill: SkillText;
  readonly disabled: boolean;
  readonly onDone: () => void;
  readonly onStale: () => void;
}) {
  /** What was shown when the question came up; null while closed. */
  const [asked, setAsked] = useState<SkillText | null>(null);
  const [busy, setBusy] = useState(false);
  const [failure, setFailure] = useState<PlainKey | null>(null);
  /** It is no longer what was shown, so the same request cannot succeed. */
  const [stale, setStale] = useState(false);

  const act = (target: SkillText) => {
    setBusy(true);
    setFailure(null);
    deleteSkill(engineKey, target)
      .then(
        () => {
          // Together, so that the question does not change while it leaves.
          setAsked(null);
          onDone();
        },
        (error: unknown) => {
          setFailure(skillProblem(error));
          if (isConflict(error)) {
            setStale(true);
            onStale();
          }
        },
      )
      .finally(() => {
        setBusy(false);
      });
  };

  return (
    <ConfirmDialog
      open={asked !== null}
      onOpenChange={(open) => {
        setAsked(open ? skill : null);
        setFailure(null);
        setStale(false);
      }}
      trigger={
        <Button
          variant="ghost"
          size="sm"
          disabled={disabled}
          className="-ml-3 text-destructive"
        >
          <Trash2 aria-hidden="true" className="size-4" />
          {t("skills.delete.confirm")}
        </Button>
      }
      title={t("skills.delete.question")}
      description={t(skill.shared ? "skills.delete.all" : "skills.delete.one")}
      problem={failure === null ? null : t(failure)}
      confirm={t("skills.delete.confirm")}
      destructive
      busy={busy}
      disabled={stale || disabled}
      onConfirm={() => {
        if (asked !== null) act(asked);
      }}
    />
  );
}

/** One skill with everything about it, to change in place. */
export function SkillDetail({
  engineKey,
  online,
  id,
  bots,
  revision,
  returnFocus,
  onChanged,
  onDeleted,
  onClose,
}: {
  readonly engineKey: string;
  readonly online: boolean;
  readonly id: number;
  readonly bots: readonly Bot[];
  /** Reads it again when it changes. */
  readonly revision: unknown;
  readonly returnFocus: RefObject<HTMLElement | null>;
  readonly onChanged: (skill: SkillText) => void;
  readonly onDeleted: () => void;
  readonly onClose: () => void;
}) {
  const load = useCallback(() => readSkill(engineKey, id), [engineKey, id]);
  const {
    data: skill,
    failure,
    refresh,
    accept,
  } = useRead(online ? load : null, revision);
  const error = failureText(failure);
  return (
    <DetailPage
      title={skill?.title ?? t("skills.skill")}
      returnFocus={returnFocus}
      onClose={onClose}
    >
      {skill !== undefined ? (
        <SkillEditor
          engineKey={engineKey}
          online={online}
          skill={skill}
          bots={bots}
          error={error}
          refresh={refresh}
          onChanged={(next) => {
            accept(next);
            onChanged(next);
          }}
          onDeleted={onDeleted}
        />
      ) : online ? (
        <Pending error={error} refresh={refresh} />
      ) : (
        <p role="status" className="text-sm text-muted-foreground">
          {t("skills.offline")}
        </p>
      )}
    </DetailPage>
  );
}

/** What the page of a skill has, once that is read. */
function SkillEditor({
  engineKey,
  online,
  skill,
  bots,
  error,
  refresh,
  onChanged,
  onDeleted,
}: {
  readonly engineKey: string;
  readonly online: boolean;
  /** As last read. */
  readonly skill: SkillText;
  readonly bots: readonly Bot[];
  /** Why it could not be read again. */
  readonly error: string | null;
  readonly refresh: () => void;
  readonly onChanged: (skill: SkillText) => void;
  readonly onDeleted: () => void;
}) {
  const id = useId();
  const working = useRef(false);
  const [busy, setBusy] = useState(false);
  const [saved, setSaved] = useState(false);
  const [problem, setProblem] = useState<PlainKey | null>(null);
  /**
   * What the edit is of. It stays when the skill changes meanwhile, so that
   * the engine refuses to overwrite that, and only then becomes the new one.
   */
  const [base, setBase] = useState(skill);
  const words = useSkillWords(base, base.enabled || base.shared);
  const { edit, dirty, title, wanted } = words;
  if (!dirty && !busy && base !== skill) setBase(skill);
  useUnsaved(dirty && !busy);
  const historyButton = useRef<HTMLButtonElement>(null);
  const [reading, setReading] = useState(false);
  const versions = useCallback(
    () => listVersions(engineKey, skill.id, 0, 1),
    [engineKey, skill.id],
  );
  const { data: history } = useRead(online ? versions : null, skill.version);
  const earlier = (history?.total ?? 1) - 1;

  const refused = async (reason: unknown) => {
    if (!isConflict(reason)) {
      setProblem(skillProblem(reason));
      return;
    }
    const { taken, latest } = await conflictOf(engineKey, base);
    if (taken) {
      setProblem("skills.form.taken");
      title.current?.focus();
      return;
    }
    if (latest !== null) setBase(latest);
    setProblem("skills.form.changed");
    refresh();
  };
  const submit = (event: SubmitEvent<HTMLFormElement>) => {
    event.preventDefault();
    if (working.current || !dirty) return;
    setProblem(null);
    setSaved(false);
    if (!words.check()) return;
    if (Object.keys(edit).length === 0) {
      // Only blanks around the same texts.
      words.reset();
      return;
    }
    working.current = true;
    setBusy(true);
    updateSkill(engineKey, base, edit, base.enabled)
      .then((next) => {
        const now = { ...next, content: wanted.content };
        setBase(now);
        words.reset();
        setSaved(true);
        onChanged(now);
      }, refused)
      .finally(() => {
        working.current = false;
        setBusy(false);
      });
  };

  return (
    <>
      <SettingsSection>
        <SettingsGroup>
          <SettingsRow
            label={t("skills.switch")}
            description={t("skills.switch.hint")}
            control={
              <SkillSwitch
                engineKey={engineKey}
                skill={skill}
                label={t("skills.switch")}
                disabled={
                  !online || busy || (!skill.enabled && unfit(skill) !== null)
                }
                onChanged={(next) => {
                  const now = { ...next, content: skill.content };
                  // An edit goes on from what this turned on or off.
                  if (base.version === skill.version) setBase(now);
                  onChanged(now);
                }}
                onProblem={(next) => {
                  setProblem(next);
                  if (next === "skills.problem.changed") refresh();
                }}
              />
            }
          />
          <SettingsRow
            label={t("skills.column.bots")}
            description={t(
              skill.visibility === "all"
                ? "skills.usedBy.all"
                : skill.visibility === "selected"
                  ? "skills.usedBy.selected"
                  : "skills.usedBy.one",
            )}
            control={
              <UsedBy
                skill={skill}
                bots={bots}
                names={botLabels(bots)}
                wide
                large
              />
            }
          />
        </SettingsGroup>
        <SkillLimit skill={skill} />
        <Problem onRetry={refresh}>{error}</Problem>
      </SettingsSection>
      <form
        id={`${id}-form`}
        noValidate
        onSubmit={submit}
        className="flex flex-col gap-4"
      >
        <SkillFields id={id} words={words} />
        {online ? null : (
          <p role="status" className="text-sm text-muted-foreground">
            {t("skills.offline")}
          </p>
        )}
        <FormProblem>{problem === null ? null : t(problem)}</FormProblem>
        <p role="status" className="sr-only">
          {saved && !dirty ? t("skills.saved") : ""}
        </p>
      </form>
      <SettingsSection>
        <SettingsGroup>
          {earlier < 1 ? null : (
            <OpenRow
              ref={historyButton}
              label={t("skills.versions")}
              description={t("skills.versions.changed", {
                day: day(new Date(skill.updated_at)),
              })}
              value={t("skills.versions.count", { count: earlier })}
              onOpen={() => {
                setReading(true);
              }}
            />
          )}
          <SettingsRow
            label={
              <Delete
                engineKey={engineKey}
                skill={skill}
                disabled={!online || busy}
                onDone={onDeleted}
                onStale={refresh}
              />
            }
            control={null}
          />
        </SettingsGroup>
      </SettingsSection>
      {reading ? (
        <History
          engineKey={engineKey}
          skill={skill}
          returnFocus={historyButton}
          onClose={() => {
            setReading(false);
          }}
        />
      ) : null}
      {dirty ? (
        <DetailFooter>
          <p role="status" className="mr-auto text-sm">
            {t("skills.unsaved")}
          </p>
          <Button
            variant="ghost"
            size="sm"
            disabled={busy}
            onClick={() => {
              words.reset();
              setProblem(null);
            }}
          >
            {t("skills.revert")}
          </Button>
          <Button
            type="submit"
            size="sm"
            form={`${id}-form`}
            disabled={!online}
            aria-busy={busy}
          >
            {t(busy ? "skills.saving" : "skills.save")}
          </Button>
        </DetailFooter>
      ) : null}
    </>
  );
}

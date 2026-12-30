import { ArrowLeft, FileText, ShieldCheck } from "lucide-react";
import {
  useCallback,
  useId,
  useState,
  type ReactNode,
  type RefObject,
} from "react";

import { t } from "../../i18n";
import { Badge, Button } from "../../ui";
import type { Bot } from "../connection";
import {
  documentDate,
  DocumentText,
  Pending,
  VersionList,
  VERSIONS,
} from "../profile/DocumentParts";
import { useRead, type Read } from "../profile/useProfileRead";
import { ChannelPanel, ChannelTabs } from "../settings/ChannelTabs";
import { ConnectionDialog } from "../settings/ConnectionDialog";
import { Problem } from "../settings/Problem";
import { listVersions, readSkill, skillProblem, type SkillText } from "./api";
import { SkillControls } from "./SkillControls";

/** What `useRead` failed with, as text. */
export function failureText(failure: Read<unknown>["failure"]): string | null {
  return failure === null ? null : t(skillProblem(failure.reason));
}

function Updated({ skill }: { readonly skill: SkillText }) {
  const updated = documentDate(new Date(skill.updated_at));
  return (
    <>
      <span>{t("profile.updated", { time: updated })}</span>
      <span>{t("profile.version", { version: String(skill.version) })}</span>
    </>
  );
}

function Facts({ children }: { readonly children: ReactNode }) {
  return (
    <div
      className="
        flex flex-wrap items-center gap-2 text-xs text-muted-foreground
      "
    >
      {children}
    </div>
  );
}

/** As it was, to read only. */
function EarlierVersion({
  engineKey,
  id,
  title,
  version,
}: {
  readonly engineKey: string;
  readonly id: number;
  /** What it is called now. */
  readonly title: string;
  readonly version: number;
}) {
  const load = useCallback(
    () => readSkill(engineKey, id, version),
    [engineKey, id, version],
  );
  const { data, failure, refresh } = useRead(load, version);
  if (data === undefined) {
    return <Pending error={failureText(failure)} refresh={refresh} />;
  }
  return (
    <>
      {data.title === title ? null : (
        <p className="text-base font-medium wrap-anywhere">{data.title}</p>
      )}
      <Facts>
        <Updated skill={data} />
        <Badge variant="secondary">{t("profile.version.earlier")}</Badge>
      </Facts>
      <DocumentText summary={data.summary} content={data.content} />
    </>
  );
}

function History({
  engineKey,
  skill,
  offset,
  onPage,
  onVersion,
}: {
  readonly engineKey: string;
  readonly skill: SkillText;
  readonly offset: number;
  readonly onPage: (offset: number) => void;
  readonly onVersion: (version?: number) => void;
}) {
  const { id, version } = skill;
  const load = useCallback(
    () => listVersions(engineKey, id, offset, VERSIONS),
    [engineKey, id, offset],
  );
  const { data, failure, refresh } = useRead(load, version);
  return data === undefined ? (
    <Pending error={failureText(failure)} refresh={refresh} />
  ) : (
    <VersionList
      data={data}
      offset={offset}
      onPage={onPage}
      onVersion={onVersion}
    />
  );
}

/** One skill with everything about it: a dialog, on a phone a sheet. */
export function SkillDetail({
  engineKey,
  online,
  id,
  bots,
  botId,
  revision,
  returnFocus,
  onChanged,
  onDeleted,
  onClose,
  embedded = false,
}: {
  readonly engineKey: string;
  readonly online: boolean;
  readonly id: number;
  readonly embedded?: boolean;
  readonly bots: readonly Bot[];
  /** The bot the chat shows. */
  readonly botId: number | undefined;
  /** Reads it again when it changes. */
  readonly revision: unknown;
  readonly returnFocus: RefObject<HTMLElement | null>;
  readonly onChanged: (skill: SkillText) => void;
  readonly onDeleted: () => void;
  readonly onClose: () => void;
}) {
  const base = useId();
  const load = useCallback(() => readSkill(engineKey, id), [engineKey, id]);
  const {
    data: skill,
    failure,
    refresh,
    accept,
  } = useRead(online ? load : null, revision);
  const [view, setView] = useState<"read" | "history">("read");
  const [version, setVersion] = useState<number>();
  const [offset, setOffset] = useState(0);
  const error = failureText(failure);
  const heading = (
    <div className="flex min-w-0 items-center gap-3">
      <FileText aria-hidden="true" className="size-6 shrink-0" />
      <div className="flex min-w-0 flex-col gap-1">
        <p className="text-xl font-semibold wrap-anywhere">
          {skill?.title ?? t("skills.skill")}
        </p>
        <p className="text-xs text-muted-foreground">
          {skill?.bot_id === null
            ? t("skills.ownerRemoved")
            : t("skills.owner", {
                bot:
                  bots.find((bot) => bot.id === skill?.bot_id)?.name ??
                  t("skills.bot"),
              })}
        </p>
        {skill === undefined ? null : (
          <span className="text-xs text-muted-foreground">
            {t("profile.version", { version: String(skill.version) })}
          </span>
        )}
      </div>
    </div>
  );
  const body = (
    <>
      {embedded && (skill === undefined || version !== undefined)
        ? heading
        : null}
      {skill === undefined ? (
        online ? (
          <Pending error={error} refresh={refresh} />
        ) : (
          <p role="status" className="text-sm text-muted-foreground">
            {t("skills.offline")}
          </p>
        )
      ) : version !== undefined ? (
        <>
          <Button
            size="sm"
            variant="ghost"
            className="-ml-2 self-start px-2"
            onClick={() => {
              setVersion(undefined);
            }}
          >
            <ArrowLeft aria-hidden="true" className="size-4" />
            {t("profile.version.toCurrent")}
          </Button>
          <EarlierVersion
            key={version}
            engineKey={engineKey}
            id={id}
            title={skill.title}
            version={version}
          />
        </>
      ) : (
        <>
          {embedded ? null : (
            <Facts>
              <Updated skill={skill} />
              <Badge variant="secondary">
                {t(
                  skill.visibility === "all"
                    ? "skills.allBots"
                    : skill.visibility === "selected"
                      ? "skills.selectedBots"
                      : "skills.thisBot",
                )}
              </Badge>
            </Facts>
          )}
          <Problem onRetry={refresh}>{error}</Problem>
          <SkillControls
            heading={embedded ? heading : undefined}
            engineKey={engineKey}
            online={online}
            skill={skill}
            bots={bots}
            botId={botId}
            onChanged={(next) => {
              accept(next);
              setOffset(0);
              onChanged(next);
            }}
            onStale={refresh}
            onDeleted={onDeleted}
          />
          <ChannelTabs<typeof view>
            base={base}
            label={t("skills.views")}
            tabs={[
              { id: "read", label: t("profile.view.read") },
              { id: "history", label: t("profile.view.history") },
            ]}
            active={view}
            onChange={setView}
          />
          <ChannelPanel base={base} id="read" active={view === "read"}>
            <DocumentText summary={skill.summary} content={skill.content} />
          </ChannelPanel>
          <ChannelPanel base={base} id="history" active={view === "history"}>
            {view === "history" && (
              <History
                key={offset}
                engineKey={engineKey}
                skill={skill}
                offset={offset}
                onPage={setOffset}
                onVersion={setVersion}
              />
            )}
          </ChannelPanel>
        </>
      )}
      <p className="flex items-start gap-2 text-xs text-muted-foreground">
        <ShieldCheck aria-hidden="true" className="size-4 shrink-0" />
        {t("skills.security")}
      </p>
    </>
  );
  return embedded ? (
    <div className="flex min-w-0 flex-col gap-6">{body}</div>
  ) : (
    <ConnectionDialog
      title={skill?.title ?? t("skills.skill")}
      description={t("skills.skill")}
      action={null}
      onClose={onClose}
      onEscape={undefined}
      returnFocus={returnFocus}
    >
      {body}
    </ConnectionDialog>
  );
}

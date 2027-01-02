import { ArrowLeft, ChevronRight } from "lucide-react";
import {
  useCallback,
  useEffect,
  useId,
  useMemo,
  useRef,
  useState,
} from "react";

import { t, tx, useT, type PlainKey } from "../../i18n";
import { Badge, Button } from "../../ui";
import { PlainText } from "../chat/PlainText";
import { displayLabels } from "../labels";
import { ChannelPanel, ChannelTabs } from "../settings/ChannelTabs";
import { Problem } from "../settings/Problem";
import { reaches, type SkillText } from "../skills/api";
import { BotSkill } from "../skills/BotSkill";
import { SkillLimit } from "../skills/SkillControls";
import {
  listHistory,
  listSources,
  readDoc,
  type BrowseProps,
  type Doc,
} from "./api";
import {
  documentDate,
  DocumentText,
  Pending,
  VersionList,
  VERSIONS,
} from "./DocumentParts";
import { MemoryChange } from "./MemoryChange";
import { useProfileRead } from "./useProfileRead";

/** The related memories shown at first, and with each "Show more". */
const PAGE = 10;

type Props = BrowseProps & { readonly id: number; readonly onBack: () => void };

const VIEWS = {
  read: "profile.view.read",
  sources: "profile.view.sources",
  history: "profile.view.history",
} as const satisfies Readonly<Record<string, PlainKey>>;
type View = keyof typeof VIEWS;
/** The states of a document as the engine names them, but for "active". */
const STATUSES: Readonly<Partial<Record<string, PlainKey>>> = {
  proposed: "profile.status.proposed",
  accepted: "profile.status.accepted",
  superseded: "profile.status.superseded",
  archived: "profile.status.archived",
};
const ALL_VIEWS = ["read", "sources", "history"] as const;
const USER_VIEWS = ["read", "history"] as const;

/** The document as a skill to act on, or null for what is none here. */
function skillOf(doc: Doc | undefined): SkillText | null {
  if (doc?.skill !== true || doc.shared === undefined) return null;
  const { id, version, title, summary, content, updated_at, shared } = doc;
  return {
    id,
    version,
    title,
    summary,
    content,
    updated_at,
    shared,
    enabled: doc.enabled ?? false,
    bot_id: doc.bot_id ?? null,
    visibility: doc.visibility ?? (shared ? "all" : "owner"),
    bot_ids: doc.bot_ids ?? null,
  };
}

function Sources({ engine, bot, id, onSource }: Props) {
  const read = useCallback(
    (key: string, botId: number) => listSources(key, botId, id),
    [id],
  );
  const result = useProfileRead(engine.key, bot.id, read, id);
  const { data } = result;
  if (data === undefined) return <Pending {...result} />;
  if (data.length === 0) {
    return (
      <p className="text-sm text-muted-foreground">
        {t("profile.document.sources.empty")}
      </p>
    );
  }
  return (
    <section className="flex min-w-0 flex-col gap-2">
      {data.map(({ cursor, session_id, created_at_ms, preview }) => (
        <Button
          key={cursor}
          variant="ghost"
          className="
            w-full rounded-xl px-2 py-2 text-left whitespace-normal
            text-foreground
          "
          onClick={() => {
            onSource(session_id, cursor);
          }}
        >
          <span className="flex min-w-0 flex-1 flex-col gap-1">
            {created_at_ms > 0 && (
              <span className="text-xs font-normal text-muted-foreground">
                {documentDate(created_at_ms)}
              </span>
            )}
            <bdi className="line-clamp-3 wrap-anywhere">
              <PlainText text={preview || t("profile.document.sources.open")} />
            </bdi>
          </span>
          <ChevronRight
            aria-hidden="true"
            className="size-4 text-muted-foreground"
          />
        </Button>
      ))}
    </section>
  );
}

interface Playback {
  readonly offset: number;
  readonly onPage: (offset: number) => void;
  readonly onVersion: (version?: number) => void;
}

function Versions({
  engine,
  bot,
  id,
  offset,
  onPage,
  onVersion,
}: Props & Playback) {
  const read = useCallback(
    (key: string, botId: number) =>
      listHistory(key, botId, id, offset, VERSIONS),
    [id, offset],
  );
  const result = useProfileRead(engine.key, bot.id, read, offset);
  const { data } = result;
  if (data === undefined) return <Pending {...result} />;
  return (
    <VersionList
      data={data}
      offset={offset}
      onPage={onPage}
      onVersion={onVersion}
    />
  );
}

function Related({
  doc,
  memoryId,
  onOpen,
}: {
  readonly doc: Doc;
  readonly memoryId: number;
  readonly onOpen: BrowseProps["onOpen"];
}) {
  const t = useT();
  const [count, setCount] = useState(PAGE);
  const names = useMemo(
    () =>
      displayLabels(doc.related, ({ id, title }) =>
        id === memoryId ? t("profile.coreMemory") : title,
      ),
    [doc.related, memoryId, t],
  );
  return (
    <section className="flex flex-col gap-1">
      <h4 className="mb-1 text-sm font-semibold">
        {t("profile.document.related")}
      </h4>
      {doc.related.slice(0, count).map(({ id, title }) => (
        <Button
          key={id}
          variant="ghost"
          className="
            justify-between rounded-lg bg-surface px-3 py-2 text-left
            whitespace-normal text-foreground
          "
          onClick={() => {
            onOpen(id);
          }}
        >
          <bdi className="min-w-0 wrap-anywhere">
            <PlainText text={names.get(id) ?? title} />
          </bdi>
          <ChevronRight
            aria-hidden="true"
            className="size-4 shrink-0 text-muted-foreground"
          />
        </Button>
      ))}
      {doc.related.length > count && (
        <Button
          variant="ghost"
          size="sm"
          onClick={() => {
            setCount(count + PAGE);
          }}
        >
          {t("profile.document.related.more")}
        </Button>
      )}
    </section>
  );
}

function Reading({
  doc,
  memoryId,
  onOpen,
}: {
  readonly doc: Doc;
  readonly memoryId: number;
  readonly onOpen: BrowseProps["onOpen"];
}) {
  return (
    <>
      <DocumentText summary={doc.summary} content={doc.content} />
      {doc.tags.length > 0 && (
        <div className="flex flex-wrap gap-1">
          {doc.tags.map((tag) => (
            <Badge key={tag} variant="secondary" className="max-w-full">
              <bdi className="truncate">
                #<PlainText text={tag} />
              </bdi>
            </Badge>
          ))}
        </div>
      )}
      {doc.related.length > 0 && (
        <Related doc={doc} memoryId={memoryId} onOpen={onOpen} />
      )}
      <p className="text-xs text-muted-foreground">
        {tx("profile.document.created", {
          time: (
            <time dateTime={doc.created_at}>
              {documentDate(new Date(doc.created_at))}
            </time>
          ),
        })}
      </p>
    </>
  );
}

function DocumentPage(
  props: Props & Playback & { readonly version: number | undefined },
) {
  const {
    engine: { key },
    bot: { id: botId },
    id,
    version,
    onVersion,
    onBack,
    onOpen,
    onChanged,
    profile,
  } = props;
  const base = useId();
  const [view, setView] = useState<View>("read");
  const read = useCallback(
    (token: string, bot: number) => readDoc(token, bot, id, version),
    [id, version],
  );
  // A background profile refresh must not move the version under an open edit.
  const result = useProfileRead(key, botId, read, version);
  const { data: doc, error, refresh, accept } = result;
  const skill = version === undefined ? skillOf(doc) : null;
  const status = STATUSES[doc?.status ?? ""];
  // Of a skill it may: its form keeps what it is an edit of.
  const live = skill !== null;
  const seen = useRef(profile);
  useEffect(() => {
    if (seen.current === profile) return;
    seen.current = profile;
    if (live) refresh();
  }, [profile, live, refresh]);
  return (
    <article className="flex min-w-0 flex-col gap-4">
      <div className="flex flex-wrap items-center gap-1">
        <Button
          size="sm"
          variant="ghost"
          className="mr-auto -ml-2 px-2"
          onClick={onBack}
        >
          <ArrowLeft aria-hidden="true" className="size-4" />{" "}
          {t("profile.back")}
        </Button>
        {version !== undefined ? (
          <Button
            size="sm"
            variant="outline"
            onClick={() => {
              onVersion();
            }}
          >
            {t("profile.version.toCurrent")}
          </Button>
        ) : doc !== undefined && !doc.skill && doc.role !== "soul" ? (
          <MemoryChange
            engineKey={key}
            botId={botId}
            doc={doc}
            onDone={(next) => {
              onChanged();
              if (next === null) onBack();
              else {
                accept(next);
                setView("read");
                props.onPage(0);
              }
            }}
          />
        ) : null}
      </div>
      {doc === undefined ? (
        <Pending {...result} />
      ) : (
        <>
          <header className="flex flex-col items-start gap-1">
            <h3
              className="
                text-xl leading-tight font-semibold tracking-tight wrap-anywhere
              "
            >
              {doc.role === "user" ? (
                t("profile.aboutYou")
              ) : doc.role === "memory" ? (
                t("profile.coreMemory")
              ) : (
                <PlainText text={doc.title} />
              )}
            </h3>
            <div
              className="
                flex flex-wrap items-center gap-2 text-xs text-muted-foreground
              "
            >
              <span>
                {tx("profile.updated", {
                  time: (
                    <time dateTime={doc.updated_at}>
                      {documentDate(new Date(doc.updated_at))}
                    </time>
                  ),
                })}
              </span>
              <span>
                {t("profile.version", { version: String(doc.version) })}
              </span>
              {doc.shared === true && (
                <Badge variant="secondary">
                  {t(
                    doc.visibility === "selected"
                      ? "skills.selectedBots"
                      : "skills.allBots",
                  )}
                </Badge>
              )}
              {version !== undefined ? (
                <Badge variant="secondary">
                  {t("profile.version.earlier")}
                </Badge>
              ) : (
                doc.skill &&
                doc.shared !== true && (
                  <Badge variant="secondary">
                    {t(live ? "skills.skill" : "skills.readOnly")}
                  </Badge>
                )
              )}
              {doc.status !== "active" && (
                <Badge variant="secondary">
                  {status === undefined ? doc.status : t(status)}
                </Badge>
              )}
            </div>
          </header>
          {skill === null ? (
            version === undefined && doc.skill && <SkillLimit skill={doc} />
          ) : (
            <>
              <Problem onRetry={refresh}>{error}</Problem>
              <BotSkill
                engineKey={key}
                online={props.engine.status === "online"}
                skill={skill}
                bots={props.engine.bots}
                onChanged={(next) => {
                  onChanged();
                  if (!reaches(next, botId)) {
                    // Other bots still have it, so it is gone only here.
                    onBack();
                    return;
                  }
                  accept({ ...doc, ...next });
                  props.onPage(0);
                }}
                onStale={onChanged}
                onDeleted={() => {
                  onChanged();
                  onBack();
                }}
              />
            </>
          )}
          <ChannelTabs<View>
            base={base}
            label={t("profile.document.views")}
            tabs={(doc.role === "user" ? USER_VIEWS : ALL_VIEWS).map((id) => ({
              id,
              label: t(VIEWS[id]),
            }))}
            active={view}
            onChange={setView}
          />
          <ChannelPanel base={base} id="read" active={view === "read"}>
            {view === "read" && (
              <Reading
                doc={doc}
                memoryId={props.profile.memory.id}
                onOpen={onOpen}
              />
            )}
          </ChannelPanel>
          {doc.role !== "user" && (
            <ChannelPanel base={base} id="sources" active={view === "sources"}>
              {view === "sources" && <Sources {...props} />}
            </ChannelPanel>
          )}
          <ChannelPanel base={base} id="history" active={view === "history"}>
            {view === "history" && <Versions {...props} key={props.offset} />}
          </ChannelPanel>
        </>
      )}
    </article>
  );
}

/** The profile keys this pane by document. A revision is always a fresh, read-only page. */
export function MemoryDetail(props: Props) {
  const [page, setPage] = useState<{
    version?: number | undefined;
    visit: number;
  }>({ visit: 0 });
  const [offset, setOffset] = useState(0);
  return (
    <DocumentPage
      key={page.visit}
      {...props}
      version={page.version}
      onVersion={(version) => {
        setPage({ version, visit: page.visit + 1 });
      }}
      offset={offset}
      onPage={setOffset}
    />
  );
}

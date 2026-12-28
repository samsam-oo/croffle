import { ArrowLeft, ChevronRight } from "lucide-react";
import { useCallback, useId, useMemo, useState } from "react";

import { Badge, Button } from "../../ui";
import { Markdown } from "../chat/Markdown";
import { PlainText } from "../chat/PlainText";
import { displayLabels } from "../labels";
import { ChannelPanel, ChannelTabs } from "../settings/ChannelTabs";
import { Problem } from "../settings/Problem";
import {
  exceedsBytes,
  listHistory,
  listSources,
  MAX_ENABLED_SKILL_BYTES,
  readDoc,
  type BrowseProps,
  type Doc,
} from "./api";
import { MemoryChange } from "./MemoryChange";
import { useProfileRead, type ProfileRead } from "./useProfileRead";

const date = new Intl.DateTimeFormat(undefined, {
  dateStyle: "medium",
  timeStyle: "short",
});
const PAGE = 10;

type Props = BrowseProps & { readonly id: number; readonly onBack: () => void };

const VIEWS = [
  { id: "read", label: "Read" },
  { id: "sources", label: "Sources" },
  { id: "history", label: "History" },
] as const;
const USER_VIEWS = VIEWS.filter(({ id }) => id !== "sources");
type View = (typeof VIEWS)[number]["id"];

function Pending({
  error,
  refresh,
}: Pick<ProfileRead<unknown>, "error" | "refresh">) {
  return error === null ? (
    <p role="status" className="text-sm text-muted-foreground">
      Loading…
    </p>
  ) : (
    <Problem onRetry={refresh}>{error}</Problem>
  );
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
        No linked direct chat messages are available.
      </p>
    );
  }
  return (
    <section className="flex min-w-0 flex-col gap-2">
      <p className="text-sm text-muted-foreground">
        These direct chat messages are linked to the whole document, not to
        individual facts or versions.
      </p>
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
                {date.format(created_at_ms)}
              </span>
            )}
            <bdi className="line-clamp-3 wrap-anywhere">
              <PlainText text={preview || "Open message"} />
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
    (key: string, botId: number) => listHistory(key, botId, id, offset, PAGE),
    [id, offset],
  );
  const result = useProfileRead(engine.key, bot.id, read, offset);
  const { data } = result;
  if (data === undefined) return <Pending {...result} />;
  const more = offset + data.items.length < data.total;
  return (
    <section className="flex flex-col gap-1">
      {data.items.map(({ version, updated_at }, index) => {
        const current = offset === 0 && index === 0;
        const updated = date.format(new Date(updated_at));
        return (
          <Button
            key={version}
            variant="ghost"
            aria-label={`Version ${String(version)}${current ? ", current" : ""}, ${updated}`}
            className="flex-wrap justify-start px-2 py-2 text-foreground"
            onClick={() => {
              onVersion(current ? undefined : version);
            }}
          >
            Version {version}
            {current && <Badge variant="secondary">Current</Badge>}
            <time
              dateTime={updated_at}
              className="ml-auto text-xs font-normal text-muted-foreground"
            >
              {updated}
            </time>
            <ChevronRight
              aria-hidden="true"
              className="size-4 text-muted-foreground"
            />
          </Button>
        );
      })}
      {(offset > 0 || more) && (
        <div className="mt-2 flex flex-wrap items-center justify-between gap-2">
          <Button
            size="sm"
            variant="outline"
            disabled={offset === 0}
            onClick={() => {
              onPage(offset - PAGE);
            }}
          >
            Newer
          </Button>
          <span className="text-xs text-muted-foreground">
            {offset + 1}–{offset + data.items.length} of {data.total}
          </span>
          <Button
            size="sm"
            variant="outline"
            disabled={!more || offset >= 10_000}
            onClick={() => {
              onPage(offset + PAGE);
            }}
          >
            Older
          </Button>
        </div>
      )}
      {more && offset >= 10_000 && (
        <p className="text-xs text-muted-foreground">
          Older versions are outside the browsing limit.
        </p>
      )}
    </section>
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
  const [count, setCount] = useState(PAGE);
  const names = useMemo(
    () =>
      displayLabels(doc.related, ({ id, title }) =>
        id === memoryId ? "Core memory" : title,
      ),
    [doc.related, memoryId],
  );
  return (
    <section className="flex flex-col gap-1">
      <h4 className="mb-1 text-sm font-semibold">Related memories</h4>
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
          Show more related memories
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
      {doc.summary !== "" && doc.summary !== doc.content && (
        <p
          className="
            text-sm wrap-anywhere whitespace-pre-wrap text-muted-foreground
          "
        >
          <PlainText text={doc.summary} />
        </p>
      )}
      {doc.content.trim() === "" ? (
        <p className="text-sm text-muted-foreground">Nothing saved here yet.</p>
      ) : (
        <div
          className="
            flex min-w-0 flex-col gap-3 text-base leading-normal wrap-anywhere
            whitespace-pre-wrap select-text
          "
        >
          <Markdown text={doc.content} />
        </div>
      )}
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
        Created{" "}
        <time dateTime={doc.created_at}>
          {date.format(new Date(doc.created_at))}
        </time>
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
  } = props;
  const base = useId();
  const [view, setView] = useState<View>("read");
  const read = useCallback(
    (token: string, bot: number) => readDoc(token, bot, id, version),
    [id, version],
  );
  // A background profile refresh must not move the version under an open edit.
  const result = useProfileRead(key, botId, read, version);
  const { data: doc, accept } = result;
  return (
    <article className="flex min-w-0 flex-col gap-4">
      <div className="flex flex-wrap items-center gap-1">
        <Button
          size="sm"
          variant="ghost"
          className="mr-auto -ml-2 px-2"
          onClick={onBack}
        >
          <ArrowLeft aria-hidden="true" className="size-4" /> Back
        </Button>
        {version !== undefined ? (
          <Button
            size="sm"
            variant="outline"
            onClick={() => {
              onVersion();
            }}
          >
            Current version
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
                "About you"
              ) : doc.role === "memory" ? (
                "Core memory"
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
                Updated{" "}
                <time dateTime={doc.updated_at}>
                  {date.format(new Date(doc.updated_at))}
                </time>
              </span>
              <span>Version {doc.version}</span>
              {version !== undefined ? (
                <Badge variant="secondary">Earlier version · Read only</Badge>
              ) : (
                doc.skill && (
                  <Badge variant="secondary">Skill · Read only</Badge>
                )
              )}
              {doc.status !== "active" && (
                <Badge variant="secondary">{doc.status}</Badge>
              )}
            </div>
            {doc.role === "user" && (
              <p className="text-sm text-muted-foreground">
                Shared by all bots on your account.
              </p>
            )}
            {version === undefined &&
              doc.skill &&
              exceedsBytes(doc.content, MAX_ENABLED_SKILL_BYTES) && (
                <p className="text-sm text-muted-foreground">
                  Before enabling this skill, ask the bot in a private chat to
                  shorten it to {MAX_ENABLED_SKILL_BYTES.toLocaleString()} bytes
                  or less.
                </p>
              )}
          </header>
          <ChannelTabs<View>
            base={base}
            label="Memory views"
            tabs={doc.role === "user" ? USER_VIEWS : VIEWS}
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

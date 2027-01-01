import {
  Check,
  FileCode2,
  Search,
  SquareTerminal,
  type LucideIcon,
} from "lucide-react";
import { useId, useState, type ReactNode } from "react";

import { useT } from "../../i18n";
import { Button, cn, LiveSearchInput } from "../../ui";
import { PlainText } from "../chat/PlainText";
import { JobIcon } from "../jobs/JobIcon";
import type { Job } from "../jobs/jobs";
import { useChatJobs, useRunningJobs } from "../jobs/useJobs";
import { useWorkHere, useWorks } from "./useWork";
import { tabKey, type Tab } from "./views";
import { stateWord, WorkIcon } from "./WorkIcon";
import { isOver, splitPath, type Work } from "./work";

/** One thing to open, by its name, what it is and the chat it is of. */
export function ListRow({
  icon,
  title,
  detail,
  end,
  current = false,
  onPress,
}: {
  readonly icon: ReactNode;
  readonly title: ReactNode;
  readonly detail: ReactNode;
  readonly end?: ReactNode;
  readonly current?: boolean;
  readonly onPress: () => void;
}) {
  return (
    <li className="flex min-w-0">
      <Button
        variant="ghost"
        aria-current={current || undefined}
        onClick={onPress}
        className={cn(
          `
            w-full min-w-0 justify-start gap-3 rounded-lg px-3 py-1 text-left
            font-normal
          `,
          current && "bg-selected",
        )}
      >
        {icon}
        <span className="flex min-w-0 flex-1 flex-col">
          <span className="truncate font-medium text-foreground">{title}</span>
          <span className="truncate text-xs text-muted-foreground">
            {detail}
          </span>
        </span>
        {end}
        {current ? (
          <Check
            aria-hidden="true"
            className="size-4 shrink-0 text-foreground"
          />
        ) : null}
      </Button>
    </li>
  );
}

/** Rows under a heading of their own. */
export function ListGroup({
  title,
  children,
}: {
  readonly title: string;
  readonly children: ReactNode;
}) {
  const id = useId();
  return (
    <section aria-labelledby={id} className="flex min-w-0 flex-col">
      <h3 id={id} className="px-3 py-1 text-xs text-muted-foreground">
        {title}
      </h3>
      <ul className="flex min-w-0 flex-col">{children}</ul>
    </section>
  );
}

const fits = (query: string, ...words: readonly (string | null)[]) =>
  query === "" ||
  words.some((word) => word?.toLocaleLowerCase().includes(query) === true);

/**
 * Everything there is to open, of all chats, found by its name: what waits for
 * the user, the open tabs where there are any, what is at work, and what ended.
 * Nothing is decided here.
 */
export function WorkList({
  chat,
  tabs,
  front,
  browser,
  onOpen,
  onJob,
}: {
  readonly chat: bigint;
  /** The open tabs; empty on a phone, which has none. */
  readonly tabs: readonly Tab[];
  readonly front: Tab | null;
  /** The rows of a browser's tabs that fit the search, if it is open. */
  readonly browser?: (fits: (...words: string[]) => boolean) => ReactNode;
  readonly onOpen: (tab: Tab) => void;
  readonly onJob: (id: number, opener: HTMLElement | null) => void;
}) {
  const t = useT();
  const { store, chatTitle } = useWorkHere();
  const works = useWorks();
  const here = useChatJobs(chat);
  const running = useRunningJobs();
  const [query, setQuery] = useState("");
  const sought = query.trim().toLocaleLowerCase();
  const byId = new Map(works.map((work) => [work.id, work]));
  const open = new Set(tabs.map(tabKey));
  const shown = front === null ? null : tabKey(front);
  /** The chat it is of: this one where it belongs to several. */
  const place = (work: Work) =>
    chatTitle(work.chats.includes(Number(chat)) ? Number(chat) : work.chatId);
  const workRow = (work: Work) => {
    const tab: Tab = { kind: "work", id: work.id };
    const title = place(work);
    return fits(sought, work.title, work.agent, title) ? (
      <ListRow
        key={work.id}
        icon={<WorkIcon state={work.state} />}
        title={<PlainText text={work.title} />}
        detail={[work.agent, title].filter((word) => word !== null).join(" · ")}
        end={
          work.needsUser ? (
            <span className="shrink-0 text-xs text-waiting">
              {stateWord(work.state)}
            </span>
          ) : null
        }
        current={shown === tabKey(tab)}
        onPress={() => {
          onOpen(tab);
        }}
      />
    ) : null;
  };
  const tabRow = (tab: Tab) => {
    const work = byId.get(tab.id);
    if (tab.kind === "work") return work === undefined ? null : workRow(work);
    const name = tab.kind === "file" ? splitPath(tab.file, "").name : tab.title;
    const Icon: LucideIcon = tab.kind === "file" ? FileCode2 : SquareTerminal;
    return fits(sought, name, work?.title ?? null) ? (
      <ListRow
        key={tabKey(tab)}
        icon={
          <Icon
            aria-hidden="true"
            className="size-4 shrink-0 text-muted-foreground"
          />
        }
        title={<PlainText text={name} />}
        detail={[
          t(tab.kind === "file" ? "work.file" : "jobs.log.output"),
          work?.title,
        ]
          .filter((word) => word !== undefined)
          .join(" · ")}
        current={shown === tabKey(tab)}
        onPress={() => {
          onOpen(tab);
        }}
      />
    ) : null;
  };
  const jobRow = (job: Job) => {
    const name = job.name ?? t("jobs.unnamed", { id: String(job.id) });
    const title = chatTitle(Number(job.sessionId));
    return fits(sought, name, title) ? (
      <ListRow
        key={`job:${String(job.id)}`}
        icon={<JobIcon state={job.state} />}
        title={<PlainText text={name} />}
        detail={[t("work.job"), title]
          .filter((word) => word !== null)
          .join(" · ")}
        onPress={() => {
          const focused = document.activeElement;
          onJob(job.id, focused instanceof HTMLElement ? focused : null);
        }}
      />
    ) : null;
  };
  const isOpen = (work: Work) =>
    open.has(tabKey({ kind: "work", id: work.id }));
  const rest = works.filter((work) => !work.needsUser && !isOpen(work));
  const groups: readonly {
    readonly key: string;
    readonly title: string;
    readonly rows: readonly ReactNode[];
  }[] = [
    {
      key: "waiting",
      title: t("work.list.waiting"),
      rows: works.filter(({ needsUser }) => needsUser).map(workRow),
    },
    {
      key: "tabs",
      title: t("work.list.tabs"),
      rows: [
        browser?.((...words) => fits(sought, ...words)),
        ...tabs
          .filter(
            (tab) =>
              tab.kind !== "work" || byId.get(tab.id)?.needsUser !== true,
          )
          .map(tabRow),
      ],
    },
    {
      key: "working",
      title: t("work.list.working"),
      rows: [
        ...rest.filter(({ state }) => !isOver(state)).map(workRow),
        ...running.map(jobRow),
      ],
    },
    {
      key: "ended",
      title: t("work.list.ended"),
      rows: [
        ...rest.filter(({ state }) => isOver(state)).map(workRow),
        ...here.filter((job) => !running.includes(job)).map(jobRow),
      ],
    },
  ];
  const filled = groups.filter(({ rows }) =>
    rows.some((row) => row !== null && row !== undefined),
  );
  return (
    <div className="flex min-h-0 min-w-0 flex-1 flex-col">
      <div className="mx-auto work-column w-full shrink-0 px-3 py-2">
        <div className="relative">
          <Search
            aria-hidden="true"
            className="
              pointer-events-none absolute inset-y-0 left-3 my-auto size-4
              text-muted-foreground
            "
          />
          <LiveSearchInput
            value={query}
            aria-label={t("work.list.search")}
            placeholder={t("work.list.search")}
            className="pl-10"
            onChange={(event) => {
              setQuery(event.currentTarget.value);
            }}
          />
        </div>
      </div>
      <div className="min-h-0 flex-1 overflow-y-auto overscroll-contain">
        <div className="mx-auto flex work-column flex-col gap-2 px-1 pb-3">
          {filled.map(({ key, title, rows }) => (
            <ListGroup key={key} title={title}>
              {rows}
            </ListGroup>
          ))}
          {filled.length === 0 ? (
            <p
              role="status"
              className="px-3 py-2 text-sm text-muted-foreground"
            >
              {t(sought === "" ? "work.list.empty" : "work.list.none")}
            </p>
          ) : null}
          {store.more() ? (
            <Button
              variant="ghost"
              className="self-start font-normal"
              onClick={() => {
                store.loadMore();
              }}
            >
              {t("work.list.more")}
            </Button>
          ) : null}
        </div>
      </div>
    </div>
  );
}

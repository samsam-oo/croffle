import { FileCode2, Globe, SquareTerminal, X } from "lucide-react";
import { useEffect, useRef, type ReactNode } from "react";

import { useT } from "../../i18n";
import { Button, cn } from "../../ui";
import { PlainText } from "../chat/PlainText";
import { useChatJobs, useOpenLog, useRunningJobs } from "../jobs/useJobs";
import type { FrameWork, ListedTab } from "../screen/ViewerFrame";
import { useWide } from "../shell/useWide";
import { FileEdits, OutputLines, usePlaced } from "./FileView";
import {
  useFront,
  useWorkAccess,
  useWorkHere,
  useWorks,
  useWorkTabs,
} from "./useWork";
import { useWorkDetail } from "./useWorkDetail";
import { tabKey, type Tab } from "./views";
import {
  StopWork,
  useWorkActing,
  WorkContent,
  WorkHeading,
} from "./WorkContent";
import { Counts, WorkIcon } from "./WorkIcon";
import { isOver, splitPath, type Work } from "./work";
import { ListRow, WorkList } from "./WorkList";

/** The top of a page beside the chat. */
function PageHead({ children }: { readonly children: ReactNode }) {
  return (
    <div className="shrink-0 border-b border-border">
      <div
        className="
          mx-auto flex min-h-12 work-column items-center gap-3 px-4 py-2
        "
      >
        {children}
      </div>
    </div>
  );
}

/** What a page is called, in the element that names it. */
function PageTitle({
  title,
  detail,
  code = false,
}: {
  readonly title: string;
  readonly detail: string;
  readonly code?: boolean;
}) {
  return (
    <div className="flex min-w-0 flex-1 flex-col">
      <h2
        title={title}
        className={cn("truncate text-base font-semibold", code && "font-mono")}
      >
        <PlainText text={title} />
      </h2>
      {detail === "" ? null : (
        <p
          className={cn(
            "truncate text-xs text-muted-foreground",
            code && "font-mono",
          )}
        >
          <PlainText text={detail} />
        </p>
      )}
    </div>
  );
}

function WorkPage({
  chat,
  id,
  onOpen,
}: {
  readonly chat: bigint;
  readonly id: number;
  readonly onOpen: (tab: Tab) => void;
}) {
  const { store } = useWorkHere();
  const state = useWorkDetail(id);
  const acting = useWorkActing(state);
  const work = state.detail?.work ?? store.work(id);
  return (
    <>
      {work === undefined ? null : (
        <PageHead>
          <WorkHeading
            work={work}
            title={(name) => (
              <h2 className="truncate text-base font-semibold">{name}</h2>
            )}
          />
          {isOver(work.state) || work.needsUser ? null : (
            <StopWork work={work} acting={acting} />
          )}
        </PageHead>
      )}
      <WorkContent
        chat={chat}
        state={state}
        acting={acting}
        onOpen={onOpen}
        onDecided={noop}
      />
    </>
  );
}

const noop = () => undefined;

function FilePage({ tab }: { readonly tab: Extract<Tab, { kind: "file" }> }) {
  const placed = usePlaced(tab.id, tab.file);
  const { name, dir } = splitPath(tab.file, tab.folder);
  return (
    <>
      <PageHead>
        <PageTitle code title={name} detail={dir} />
        {placed.file === null ? null : (
          <Counts added={placed.file.added} removed={placed.file.removed} />
        )}
      </PageHead>
      <div className="min-h-0 flex-1 overflow-y-auto overscroll-contain">
        <FileEdits workId={tab.id} placed={placed} name={name} />
      </div>
    </>
  );
}

function OutputPage({
  tab,
}: {
  readonly tab: Extract<Tab, { kind: "output" }>;
}) {
  const t = useT();
  return (
    <>
      <PageHead>
        <PageTitle code title={tab.title} detail={t("jobs.log.output")} />
      </PageHead>
      <div className="min-h-0 flex-1 overflow-y-auto overscroll-contain">
        <OutputLines workId={tab.id} step={tab.step} />
      </div>
    </>
  );
}

/** One tab of the work, like one of a browser's. */
function WorkTab({
  tab,
  work,
  aside,
  shown,
  onShow,
  onClose,
}: {
  readonly tab: Tab;
  readonly work: Work | undefined;
  /** The chat it is of, where that is another one. */
  readonly aside: string | null;
  readonly shown: boolean;
  readonly onShow: () => void;
  readonly onClose: () => void;
}) {
  const t = useT();
  const element = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (shown && typeof element.current?.scrollIntoView === "function") {
      element.current.scrollIntoView({ block: "nearest", inline: "nearest" });
    }
  }, [shown]);
  const name =
    tab.kind === "work"
      ? (work?.title ?? t("work.title"))
      : tab.kind === "file"
        ? splitPath(tab.file, "").name
        : tab.title;
  const Icon = tab.kind === "file" ? FileCode2 : SquareTerminal;
  return (
    <div
      ref={element}
      data-work=""
      data-shown={shown}
      data-sight={tabKey(tab)}
      className="flex window-tab items-stretch"
    >
      <Button
        variant="ghost"
        size="sm"
        aria-current={shown || undefined}
        title={[name, aside].filter((word) => word !== null).join(", ")}
        onClick={onShow}
        className={cn(
          "min-w-0 flex-1 justify-start gap-2 window-tab-fill px-3 text-sm",
          shown
            ? `
              text-foreground
              hover:bg-transparent
              active:bg-transparent
            `
            : `
              font-normal
              hover:bg-foreground/8
              active:bg-foreground/12
            `,
        )}
      >
        {tab.kind === "work" ? (
          <WorkIcon state={work?.state ?? "running"} />
        ) : (
          <Icon aria-hidden="true" className="size-4 shrink-0" />
        )}
        <span className="min-w-0 truncate">
          <PlainText text={name} />
        </span>
        {aside === null ? null : (
          <span
            className="
              max-w-24 min-w-0 shrink truncate font-normal text-muted-foreground
            "
          >
            {aside}
          </span>
        )}
      </Button>
      {shown ? (
        <span className="flex items-center pr-1">
          <Button
            variant="ghost"
            size="icon"
            aria-label={t("browser.closeTab", { tab: name })}
            onClick={onClose}
            className="
              screen-button
              hover:bg-foreground/8
              active:bg-foreground/12
            "
          >
            <X aria-hidden="true" className="size-4" />
          </Button>
        </span>
      ) : null}
    </div>
  );
}

/**
 * The work in the window beside the chat `chat`, or null where there is none
 * to show: on a narrow screen it has a sheet of its own (WorkSheet). Each
 * open session, file and output is a tab, and so is each session that waits
 * for the user, of whatever chat. `onUncover` runs as what is under it comes
 * to the front again.
 */
export function useWorkFrame(
  chat: bigint,
  onUncover: () => void,
): FrameWork | null {
  const t = useT();
  const wide = useWide();
  const access = useWorkAccess();
  const works = useWorks();
  const opened = useWorkTabs();
  const front = useFront(chat);
  const openLog = useOpenLog();
  const running = useRunningJobs();
  const here = useChatJobs(chat);
  if (access === null || !wide) return null;
  const { views, coding, chatTitle } = access;
  const byId = new Map(works.map((work) => [work.id, work]));
  const isOpen = new Set(opened.map(tabKey));
  const waiting = works.filter(({ needsUser }) => needsUser);
  const tabs: readonly Tab[] = [
    ...opened,
    ...waiting
      .map(({ id }): Tab => ({ kind: "work", id }))
      .filter((tab) => !isOpen.has(tabKey(tab))),
  ];
  // A command has no tab: its log opens over the chat.
  const shown = front === null || front.kind === "job" ? null : front;
  const tab =
    shown === null ? null : shown.kind === "list" ? shown.over : shown;
  const open = (next: Tab) => {
    views.open(chat, next);
  };
  const aside = (work: Work | undefined) =>
    work === undefined || work.chats.includes(Number(chat))
      ? null
      : chatTitle(work.chatId);
  const nameOf = (one: Tab) =>
    one.kind === "work"
      ? (byId.get(one.id)?.title ?? t("work.title"))
      : one.kind === "file"
        ? splitPath(one.file, "").name
        : one.title;
  const page = (one: Tab) => {
    switch (one.kind) {
      case "work":
        return <WorkPage key={one.id} chat={chat} id={one.id} onOpen={open} />;
      case "file":
        return <FilePage key={tabKey(one)} tab={one} />;
      case "output":
        return <OutputPage key={tabKey(one)} tab={one} />;
    }
  };
  const list = (listed: readonly ListedTab[]) => (
    <WorkList
      chat={chat}
      tabs={tabs}
      front={tab}
      browser={(fits) => {
        const rows = listed.filter(({ title, detail }) => fits(title, detail));
        return rows.length === 0
          ? null
          : rows.map(({ key, title, detail, current, show }) => (
              <ListRow
                key={`b:${key}`}
                icon={
                  <Globe
                    aria-hidden="true"
                    className="size-4 shrink-0 text-muted-foreground"
                  />
                }
                title={title}
                detail={detail}
                current={current && tab === null}
                onPress={() => {
                  show();
                  onUncover();
                  views.show(chat, null);
                }}
              />
            ));
      }}
      onOpen={open}
      onJob={(id, from) => {
        if (from !== null) openLog(id, from);
      }}
    />
  );
  const jobs = new Set([...running, ...here].map(({ id }) => id));
  const unopened = works.filter(
    ({ id, needsUser }) =>
      !needsUser && !isOpen.has(tabKey({ kind: "work", id })),
  );
  return {
    content:
      shown === null ? null : shown.kind === "list" ? list : () => page(shown),
    title: shown === null || tab === null ? t("work.all") : nameOf(tab),
    tabs: tabs.map((one) => {
      const work = byId.get(one.id);
      return (
        <WorkTab
          key={tabKey(one)}
          tab={one}
          work={work}
          aside={one.kind === "work" ? aside(work) : null}
          shown={tab !== null && tabKey(tab) === tabKey(one)}
          onShow={() => {
            open(one);
          }}
          onClose={() => {
            views.close(one);
          }}
        />
      );
    }),
    waiting: waiting.map(({ id }) => ({
      sight: tabKey({ kind: "work", id }),
      open: () => {
        open({ kind: "work", id });
      },
    })),
    list:
      coding || front !== null
        ? {
            open: shown?.kind === "list",
            count: tabs.length + unopened.length + jobs.size,
            onPress: () => {
              if (shown?.kind !== "list") {
                views.show(chat, { kind: "list", over: tab });
              } else if (shown.over === null) {
                onUncover();
                views.show(chat, null);
              } else views.show(chat, shown.over);
            },
          }
        : null,
    onLeave: () => {
      onUncover();
      views.show(chat, null);
    },
  };
}

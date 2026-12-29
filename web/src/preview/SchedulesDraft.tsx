import {
  Archive,
  Blocks,
  Bot as BotIcon,
  Cable,
  CalendarClock,
  ChevronRight,
  Globe,
  KeyRound,
  MessageCircle,
  MessagesSquare,
  Monitor,
  MonitorSmartphone,
  Bell,
  Plus,
  Settings,
  UserRound,
  Users,
  Vault,
  type LucideIcon,
} from "lucide-react";
import { useEffect, useRef, useState, type ReactNode } from "react";
import { flushSync } from "react-dom";

import {
  ChatDetails,
  DetailList,
  DetailMember,
} from "../features/chat/ChatDetails";
import { BotAvatar } from "../features/bots/BotAvatar";
import { LoadingRows } from "../features/settings/LoadingRows";
import { Problem } from "../features/settings/Problem";
import { ChatAvatar } from "../features/roster/ChatAvatar";
import { NavigationButton } from "../features/shell/MobileNavigation";
import {
  Button,
  Dialog,
  DialogExit,
  SettingsGroup,
  SettingsPage,
  SettingsSection,
  SettingsSelect,
  SettingsShell,
  usePhoneLayout,
  type SettingsShellPlace,
} from "../ui";
import { useFixtureEngine } from "./fixtures";
import { PreviewFrame } from "./PreviewFrame";
import { ScheduleDetail } from "./ScheduleDetail";
import { ScheduleForm, type ScheduleDraft } from "./ScheduleForm";
import { botName, chatName, ScheduleRow, type Places } from "./ScheduleParts";
import {
  CHAT_ID,
  CHAT_SCHEDULE_ID,
  FAILED_ID,
  groupOf,
  GROUPS,
  nextRun,
  NOW,
  PAUSED_ID,
  SCHEDULES,
  type Run,
  type Schedule,
} from "./schedules";

/** What the frame starts with, as its `state` query names it. */
const STATES = [
  { value: "many", label: "Many schedules" },
  { value: "empty", label: "No schedules" },
  { value: "loading", label: "Loading" },
  { value: "load-failed", label: "Load failed" },
  { value: "detail", label: "One schedule" },
  { value: "paused", label: "Paused" },
  { value: "run-failed", label: "Last run failed" },
  { value: "new", label: "New schedule" },
  { value: "chat", label: "Chat details" },
] as const;
type State = (typeof STATES)[number]["value"];

/** Tells the bar outside the frame which chat would open. */
const OPENS = "croffle-draft-opens";

/**
 * Dev-only draft of a page to manage schedules (ADR 0330, proposed), at
 * `#design-preview-schedules`. The bar outside the frame chooses the state,
 * and names the chat that a press in the frame would open.
 */
export function SchedulesDraft() {
  const [state, setState] = useState<State>("many");
  const [opens, setOpens] = useState<string | null>(null);
  useEffect(() => {
    const onMessage = ({ origin, data }: MessageEvent<unknown>) => {
      if (
        origin === window.location.origin &&
        typeof data === "object" &&
        data !== null &&
        OPENS in data
      ) {
        setOpens(String(data[OPENS]));
      }
    };
    window.addEventListener("message", onMessage);
    return () => {
      window.removeEventListener("message", onMessage);
    };
  }, []);
  return (
    <PreviewFrame
      title="Schedules draft"
      src={`/?state=${state}#design-preview-schedules-app`}
    >
      <SettingsSelect
        aria-label="State"
        value={state}
        options={STATES}
        onValueChange={(value) => {
          const picked = STATES.find((entry) => entry.value === value);
          if (picked === undefined) return;
          setOpens(null);
          setState(picked.value);
        }}
      />
      <span role="status" className="text-xs text-muted-foreground">
        {opens === null ? "" : `Would open the chat “${opens}”`}
      </span>
    </PreviewFrame>
  );
}

const SCHEDULES_PAGE = "schedules";

function section(id: string, title: string, group: string, icon: LucideIcon) {
  return { id, title, group, icon, items: [] };
}

/** The pages of Settings in rail order, for the place of the new one. */
const SECTIONS = [
  section("general", "General", "", Settings),
  section("ai-accounts", "AI Accounts", "", KeyRound),
  section("integrations", "Integrations", "", Blocks),
  section("vault", "Vault", "", Vault),
  {
    ...section(SCHEDULES_PAGE, "Schedules", "", CalendarClock),
    items: [
      {
        id: SCHEDULES_PAGE,
        title: "Schedules",
        keywords:
          "automation routine reminder prompt cron repeat time daily weekly pause run now new chat",
      },
    ],
  },
  section("bot-settings", "Bots", "Bots", BotIcon),
  section("nodes", "Nodes", "Connections", Monitor),
  section("devices", "Devices", "Connections", MonitorSmartphone),
  section("channels", "Channels", "Connections", MessagesSquare),
  section("server", "Server", "Connections", Cable),
  section("members", "Members", "Administration", Users),
  section("federation", "Federation", "Administration", Globe),
  section("archived-chats", "Archived chats", "Other", Archive),
];

type Load = "ready" | "loading" | "failed";

/** Settings → Schedules: every schedule of every bot, soonest first. */
function SchedulesPage({
  load,
  schedules,
  places,
  onRetry,
  onOpen,
  onNew,
}: {
  readonly load: Load;
  readonly schedules: readonly Schedule[];
  readonly places: Places;
  readonly onRetry: () => void;
  readonly onOpen: (id: number) => void;
  readonly onNew: () => void;
}) {
  const [filter, setFilter] = useState(0);
  const used = places.bots.filter(({ id }) =>
    schedules.some(({ bot }) => bot === id),
  );
  // The last schedule of the bot shown may be gone.
  const shown = used.some(({ id }) => id === filter) ? filter : 0;
  const rows = schedules
    .filter(({ bot }) => shown === 0 || bot === shown)
    .map((schedule) => {
      const next = schedule.paused ? null : nextRun(schedule);
      return { schedule, next, group: next === null ? null : groupOf(next) };
    })
    .sort((a, b) => (a.next ?? 0) - (b.next ?? 0));
  const groups = [...GROUPS, null].map((group) => ({
    title: group ?? "Paused",
    members: rows.filter((row) => row.group === group),
  }));
  const add = (
    <Button size="sm" disabled={load !== "ready"} onClick={onNew}>
      <Plus aria-hidden="true" className="size-4" />
      New schedule
    </Button>
  );
  const empty = load === "ready" && schedules.length === 0;
  return (
    <SettingsPage
      title="Schedules"
      action={empty ? undefined : add}
      scope={
        load === "ready" && used.length > 1 ? (
          <SettingsSelect
            aria-label="Bot"
            value={shown}
            options={[
              { value: 0, label: "All bots" },
              ...used.map(({ id, name }) => ({ value: id, label: name })),
            ]}
            onValueChange={(value) => {
              setFilter(Number(value));
            }}
          />
        ) : undefined
      }
    >
      {load === "ready" ? null : (
        <SettingsSection id={SCHEDULES_PAGE} busy={load === "loading"}>
          {load === "loading" ? (
            <SettingsGroup>
              <LoadingRows>Loading the schedules…</LoadingRows>
            </SettingsGroup>
          ) : (
            <Problem onRetry={onRetry}>Could not load the schedules.</Problem>
          )}
        </SettingsSection>
      )}
      {empty ? (
        <SettingsSection id={SCHEDULES_PAGE}>
          <SettingsGroup>
            <div className="flex flex-col items-center gap-3 p-6 text-center">
              <p className="text-base font-medium">No schedules yet.</p>
              <p className="text-sm text-muted-foreground">
                Have a bot do something at a set time, once or again and again.
              </p>
              {add}
            </div>
          </SettingsGroup>
        </SettingsSection>
      ) : null}
      {load !== "ready"
        ? null
        : groups.map(({ title, members }) =>
            members.length === 0 ? null : (
              <SettingsSection key={title} title={title}>
                <SettingsGroup>
                  <ul>
                    {members.map(({ schedule }) => (
                      <li key={schedule.id}>
                        <ScheduleRow
                          grouped
                          schedule={schedule}
                          places={places}
                          onOpen={() => {
                            onOpen(schedule.id);
                          }}
                        />
                      </li>
                    ))}
                  </ul>
                </SettingsGroup>
              </SettingsSection>
            ),
          )}
    </SettingsPage>
  );
}

function OtherPage({ title }: { readonly title: string }) {
  return (
    <SettingsPage title={title}>
      <SettingsSection description="Not part of this draft.">
        {null}
      </SettingsSection>
    </SettingsPage>
  );
}

/** The app around the page: its list and chat, empty, and the phone's bar. */
function Backdrop({
  tab,
  bar,
  onSettings,
  children,
}: {
  readonly tab: "Chats" | "Settings";
  /** Whether the phone shows its bar, as it does on lists. */
  readonly bar: boolean;
  readonly onSettings: () => void;
  readonly children?: ReactNode;
}) {
  const phone = usePhoneLayout();
  return (
    <div
      className="
        app-viewport flex flex-col overflow-clip bg-sidebar font-sans
        text-foreground
      "
    >
      <div className="flex min-h-0 flex-1">
        <div
          className="
            hidden w-1/5 flex-col justify-end p-3
            md:flex
          "
        >
          <Button
            variant="ghost"
            size="icon"
            aria-label="Settings"
            onClick={onSettings}
          >
            <Settings aria-hidden="true" className="size-4" />
          </Button>
        </div>
        <main
          className="
            relative flex min-w-0 flex-1 flex-col bg-background
            md:my-2 md:mr-2 md:overflow-clip md:rounded-xl
          "
        >
          {children}
        </main>
      </div>
      {phone && bar ? (
        <nav
          aria-label="Main"
          className="
            workspace-tabs shrink-0 grid-cols-4 border-t border-t-border/60
            bg-sidebar nav-bottom
          "
        >
          <NavigationButton icon={UserRound} label="Friends" />
          <NavigationButton
            icon={MessageCircle}
            label="Chats"
            current={tab === "Chats"}
          />
          <NavigationButton icon={Bell} label="Inbox" />
          <NavigationButton
            icon={Settings}
            label="Settings"
            current={tab === "Settings"}
            onClick={onSettings}
          />
        </nav>
      ) : null}
    </div>
  );
}

/** What is open over the page. */
type Open =
  | { readonly view: "detail" | "edit"; readonly id: number }
  | { readonly view: "new" }
  | null;

const OPEN_FIRST: Partial<Record<State, Open>> = {
  detail: { view: "detail", id: CHAT_SCHEDULE_ID },
  paused: { view: "detail", id: PAUSED_ID },
  "run-failed": { view: "detail", id: FAILED_ID },
  new: { view: "new" },
};

/** The framed page, in memory only: nothing is read, sent or saved. */
export function SchedulesDraftApp() {
  const [state] = useState<State>(() => {
    const named = new URLSearchParams(window.location.search).get("state");
    return STATES.find(({ value }) => value === named)?.value ?? "many";
  });
  const engine = useFixtureEngine();
  const places: Places = {
    bots: engine.bots,
    chats: engine.tree?.chats ?? [],
  };
  const phone = usePhoneLayout();
  const [load, setLoad] = useState<Load>(
    state === "loading"
      ? "loading"
      : state === "load-failed"
        ? "failed"
        : "ready",
  );
  const [schedules, setSchedules] = useState(
    state === "empty" ? [] : SCHEDULES,
  );
  const [open, setOpen] = useState<Open>(null);
  const [settings, setSettings] = useState(state !== "chat");
  const [details, setDetails] = useState(state === "chat");
  const [place, setPlace] = useState<SettingsShellPlace | null>({
    section: SCHEDULES_PAGE,
    subpage: null,
    item: null,
  });
  const returnFocus = useRef<HTMLElement>(null);
  const detailsButton = useRef<HTMLButtonElement>(null);
  // Over the page once that is there, as when it is opened by hand.
  useEffect(() => {
    const timer = window.setTimeout(() => {
      setOpen(OPEN_FIRST[state] ?? null);
    });
    return () => {
      window.clearTimeout(timer);
    };
  }, [state]);

  const show = (next: Open) => {
    if (open === null && document.activeElement instanceof HTMLElement) {
      returnFocus.current = document.activeElement;
    }
    setOpen(next);
  };
  const change = (id: number, edit: (schedule: Schedule) => Schedule) => {
    setSchedules((all) =>
      all.map((schedule) => (schedule.id === id ? edit(schedule) : schedule)),
    );
  };
  const setRun = (id: number, run: Run) => {
    change(id, (schedule) => ({
      ...schedule,
      runs: [run, ...schedule.runs.filter((other) => other.id !== run.id)],
    }));
  };
  const runNow = ({ id, new_chat, runs }: Schedule) => {
    const run = {
      id: Math.max(-1, ...runs.map((other) => other.id)) + 1,
      time: NOW,
      new_chat,
    };
    setRun(id, { ...run, outcome: "running" });
    window.setTimeout(() => {
      setRun(id, { ...run, outcome: "done" });
    }, 1500);
  };
  const save = (draft: ScheduleDraft) => {
    if (open?.view === "edit") {
      change(open.id, (schedule) => ({ ...schedule, ...draft }));
      setOpen({ view: "detail", id: open.id });
      return;
    }
    const id = Math.max(0, ...schedules.map((schedule) => schedule.id)) + 1;
    setSchedules([
      ...schedules,
      { ...draft, id, kind: "prompt", paused: false, runs: [] },
    ]);
    setOpen(null);
  };
  const remove = (id: number) => {
    flushSync(() => {
      setSchedules(schedules.filter((schedule) => schedule.id !== id));
      setOpen(null);
    });
    // Its row went with it, so the focus goes to the start of the page.
    document
      .querySelector<HTMLElement>('[data-slot="settings-page-title"]')
      ?.focus();
  };
  const openChat = (title: string) => {
    window.parent.postMessage({ [OPENS]: title }, window.location.origin);
  };
  const openSettings = () => {
    setSettings(true);
  };

  const picked =
    open === null || open.view === "new"
      ? undefined
      : schedules.find(({ id }) => id === open.id);
  const overlay = (
    <DialogExit>
      {open === null ? null : open.view === "detail" ? (
        picked === undefined ? null : (
          <ScheduleDetail
            key={picked.id}
            schedule={picked}
            places={places}
            returnFocus={returnFocus}
            onChange={(edit) => {
              change(picked.id, (schedule) => ({ ...schedule, ...edit }));
            }}
            onRun={() => {
              runNow(picked);
            }}
            onEdit={() => {
              setOpen({ view: "edit", id: picked.id });
            }}
            onDelete={() => {
              remove(picked.id);
            }}
            onOpenChat={openChat}
            onClose={() => {
              setOpen(null);
            }}
          />
        )
      ) : (
        <ScheduleForm
          key="form"
          schedule={picked ?? null}
          places={places}
          returnFocus={returnFocus}
          onSave={save}
          onClose={() => {
            setOpen(
              open.view === "edit" ? { view: "detail", id: open.id } : null,
            );
          }}
        />
      )}
    </DialogExit>
  );

  if (!settings) {
    const chat = places.chats.find(({ id }) => id === CHAT_ID);
    const members = chat?.members ?? [];
    const title = chatName(places, CHAT_ID);
    return (
      <>
        <Backdrop tab="Chats" bar={false} onSettings={openSettings}>
          <div className="flex flex-1 items-center justify-center">
            <Button
              ref={detailsButton}
              variant="ghost"
              onClick={() => {
                setDetails(true);
              }}
            >
              Chat details
            </Button>
          </div>
          <ChatDetails
            open={details}
            title={title}
            avatar={
              <ChatAvatar
                large
                names={members.map((id) => botName(places, id))}
                botIds={members}
              />
            }
            summary={`${String(members.length)} bots`}
            onBack={() => {
              setDetails(false);
            }}
            returnFocus={detailsButton}
          >
            <DetailList title="Participants" label="Participants">
              {members.map((id, index) => (
                <DetailMember
                  key={id}
                  avatar={
                    <BotAvatar
                      name={botName(places, id)}
                      botId={id}
                      size="lg"
                    />
                  }
                  name={botName(places, id)}
                  badge={index === 0 ? "Lead" : null}
                />
              ))}
            </DetailList>
            <DetailList
              title="Schedules"
              label="Schedules"
              footer={
                <Button variant="secondary" size="sm" onClick={openSettings}>
                  All schedules
                  <ChevronRight aria-hidden="true" className="size-4" />
                </Button>
              }
            >
              {schedules
                .filter((schedule) => schedule.chat === CHAT_ID)
                .map((schedule) => (
                  <li key={schedule.id} className="-mx-3 py-1">
                    <ScheduleRow
                      schedule={schedule}
                      places={places}
                      onOpen={() => {
                        show({ view: "detail", id: schedule.id });
                      }}
                    />
                  </li>
                ))}
            </DetailList>
          </ChatDetails>
        </Backdrop>
        {overlay}
      </>
    );
  }

  const shell = (
    <SettingsShell
      inline={phone}
      sections={SECTIONS}
      place={place}
      onPlaceChange={setPlace}
    >
      {(id) =>
        id === SCHEDULES_PAGE ? (
          <SchedulesPage
            load={load}
            schedules={schedules}
            places={places}
            onRetry={() => {
              setLoad("loading");
              window.setTimeout(() => {
                setLoad("ready");
              }, 1000);
            }}
            onOpen={(opened) => {
              show({ view: "detail", id: opened });
            }}
            onNew={() => {
              show({ view: "new" });
            }}
          />
        ) : (
          <OtherPage
            title={SECTIONS.find((entry) => entry.id === id)?.title ?? ""}
          />
        )
      }
    </SettingsShell>
  );
  return (
    <Backdrop tab="Settings" bar={place === null} onSettings={openSettings}>
      <Dialog
        open={!phone}
        onOpenChange={(next) => {
          setSettings(next);
        }}
      >
        {shell}
        {overlay}
      </Dialog>
    </Backdrop>
  );
}

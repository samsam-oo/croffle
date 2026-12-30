import { Pencil, Settings, X } from "lucide-react";
import { useId, useLayoutEffect, useMemo, useRef, useState } from "react";
import { flushSync } from "react-dom";

import { t, tx, type PlainKey } from "../../i18n";
import {
  Button,
  Dialog,
  DialogDescription,
  DialogTitle,
  SideSheetContent,
  Tooltip,
  cn,
  detailContentProps,
  useEdgeBack,
  useHeld,
  usePaneSlide,
  usePaneStep,
  useParked,
  usePhoneLayout,
  type PaneSlide,
} from "../../ui";
import { BotAvatar } from "../bots/BotAvatar";
import { useBotPictureSaved } from "../bots/BotPictures";
import { PlainText } from "../chat/PlainText";
import { ChannelPanel, ChannelTabs } from "../settings/ChannelTabs";
import { Problem } from "../settings/Problem";
import { loadProfile, type BrowseProps, type PanelProps } from "./api";
import { MemoryBrowser } from "./MemoryBrowser";
import { MemoryDetail } from "./MemoryDetail";
import { Overview, ProfileHero, recentMemories } from "./Overview";
import { ProfileEditor } from "./ProfileEditor";
import { ActivityList, Skills, useSkills } from "./ProfileLists";
import { useProfileRead } from "./useProfileRead";
import { travelShown, usePageShown } from "../shell/navigation";

const TABS = [
  { id: "about", label: "profile.tab.about" },
  { id: "memories", label: "profile.tab.memories" },
  { id: "skills", label: "profile.tab.skills" },
  { id: "activity", label: "profile.tab.activity" },
] as const satisfies readonly {
  readonly id: string;
  readonly label: PlainKey;
}[];
type Tab = (typeof TABS)[number]["id"];
type Props = PanelProps & {
  readonly canStart?: boolean;
  /** The page under the sheet, which moves with it on a phone. */
  readonly under?: React.RefObject<HTMLElement | null>;
  /** Called before `onClose` once a finger has moved the sheet off. */
  readonly onSwiped?: () => void;
};

/** Workspace is keyed by pairing. Switching bots also drops every loaded
 * document, navigation entry and draft before the next profile can appear. */
export function BotProfile(props: Props) {
  return <ProfileSheet key={props.bot.id} {...props} />;
}

function ProfileSheet(props: Props) {
  const { bot, engine, onClose, onSettings, canStart = true } = props;
  const { under, onSwiped } = props;
  const phone = usePhoneLayout();
  // The browser has moved the sheet in already, on its way forward.
  const [still] = useState(usePageShown());
  const pictureSaved = useBotPictureSaved();
  const [tab, setTab] = useState<Tab>("about");
  const {
    panel,
    trigger,
    rememberTrigger,
    cancelEdit,
    editing,
    setEditing,
    browsing,
    id,
    rememberOrigin,
    openMemory,
    back,
    dismiss,
  } = useProfileNavigation(onClose);
  const home = useRef<HTMLDivElement>(null);
  const page = useRef<HTMLDivElement>(null);
  /** The document a finger has just moved off, which then does not slide. */
  const [swiped, setSwiped] = useState<number | null>(null);
  if (swiped !== null && swiped !== id) setSwiped(null);
  const { slide, leaving, end } = usePaneStep(
    id !== undefined,
    phone && swiped === null,
  );
  const shownId = useHeld(id, leaving);
  const revision = useMemo(() => {
    const target = BigInt(bot.id);
    const learning = `bot.${String(bot.id)}.learning`;
    return engine.events.findLast(
      (event) =>
        (event.kind === "document_changed" &&
          // A skill of every bot names none.
          (event.botId === target || event.botId === 0n)) ||
        (event.kind === "bot_profile_changed" && event.botId === target) ||
        (event.kind === "settings_changed" && event.text === learning),
    )?.cursor;
  }, [engine.events, bot.id]);
  const online = engine.status === "online";
  const change = useMemo(() => ({ online, revision }), [online, revision]);
  const {
    data: profile,
    error,
    refresh,
    accept,
  } = useProfileRead(engine.key, bot.id, loadProfile, change);

  const escape = id === undefined ? dismiss : back;
  const content = detailContentProps(trigger, escape);
  const browse =
    profile === undefined
      ? null
      : {
          ...props,
          profile,
          onChanged: refresh,
          onOpen: openMemory,
        };

  return (
    <Dialog
      open
      onOpenChange={(open) => {
        if (!open) dismiss();
      }}
    >
      <SideSheetContent
        ref={panel}
        {...content}
        data-still={still ? "" : undefined}
        onOpenAutoFocus={(event) => {
          rememberTrigger();
          content.onOpenAutoFocus(event);
        }}
      >
        <div className="flex shrink-0 items-center gap-1 py-2 pr-3 pl-5">
          <DialogTitle className="mr-auto min-w-0 truncate">
            {t(editing ? "profile.edit" : "profile.title")}
          </DialogTitle>
          {browsing && profile !== undefined && (
            <>
              <Button
                variant="ghost"
                size="sm"
                className="px-2 text-sm"
                onClick={(event) => {
                  rememberOrigin(event.currentTarget);
                  setEditing(true);
                }}
              >
                <Pencil aria-hidden="true" className="size-4" />{" "}
                {t("profile.edit")}
              </Button>
              <Tooltip
                label={t("profile.settings")}
                placement="below"
                align="end"
              >
                {(label) => (
                  <Button
                    {...label}
                    variant="ghost"
                    size="icon"
                    onClick={onSettings}
                  >
                    <Settings aria-hidden="true" className="size-4" />
                  </Button>
                )}
              </Tooltip>
            </>
          )}
          <Button
            variant="ghost"
            size="icon"
            aria-label={t(editing ? "profile.stopEditing" : "profile.close")}
            onClick={dismiss}
          >
            <X aria-hidden="true" className="size-5" />
          </Button>
        </div>
        <DialogDescription className="sr-only">
          {tx("profile.description", {
            name: <PlainText text={profile?.name ?? bot.name} strict />,
          })}
        </DialogDescription>
        {error !== null && browsing && (
          <div className="px-5 py-2">
            <Problem onRetry={refresh}>{error}</Problem>
          </div>
        )}
        {browse === null ? (
          error === null && (
            <p
              role="status"
              className="px-5 py-4 text-sm text-muted-foreground"
            >
              {t("profile.loading")}
            </p>
          )
        ) : (
          <>
            <div
              hidden={editing}
              className="relative flex min-h-0 flex-1 flex-col"
            >
              <ProfileHome
                ref={home}
                browse={browse}
                covered={id !== undefined}
                canStart={canStart}
                tab={tab}
                setTab={setTab}
              />
              {shownId !== undefined && (
                <DocumentPage
                  key={shownId}
                  ref={page}
                  under={home}
                  slide={slide}
                  leaving={leaving}
                  onSlideEnd={end}
                >
                  <MemoryDetail {...browse} id={shownId} onBack={back} />
                </DocumentPage>
              )}
            </div>
            {editing && (
              <ProfileEditor
                ref={cancelEdit}
                engineKey={engine.key}
                botId={bot.id}
                profile={browse.profile}
                onCancel={() => {
                  setEditing(false);
                }}
                onReload={accept}
                onSaved={(saved) => {
                  pictureSaved?.(bot.id, saved);
                  accept(saved);
                  setEditing(false);
                }}
              />
            )}
          </>
        )}
        {id === undefined ? (
          <SheetSwipe
            key="sheet"
            surface={panel}
            under={under}
            enabled={phone && !editing}
            onBack={() => {
              if (panel.current !== null) putAway(panel.current);
              onSwiped?.();
              dismiss();
            }}
          />
        ) : (
          <SheetSwipe
            key={id}
            surface={page}
            under={home}
            enabled={phone && !editing}
            onBack={() => {
              setSwiped(id);
              back();
            }}
          />
        )}
        <SheetTravel panel={panel} />
      </SideSheetContent>
    </Dialog>
  );
}

function useProfileNavigation(onClose: () => void) {
  const trigger = useRef<HTMLElement>(null);
  const panel = useRef<HTMLDivElement>(null);
  const origin = useRef<HTMLElement>(null);
  const cancelEdit = useRef<() => void>(null);
  const [editing, setEditing] = useState(false);
  const [stack, setStack] = useState<readonly number[]>([]);
  const id = stack.at(-1);
  const browsing = id === undefined && !editing;
  useLayoutEffect(() => {
    if (!browsing) {
      panel.current?.focus({ preventScroll: true });
    } else if (origin.current !== null) {
      const target = origin.current.isConnected
        ? origin.current
        : panel.current;
      origin.current = null;
      target?.focus({ preventScroll: true });
    }
  }, [browsing, id]);

  function rememberOrigin(target = document.activeElement) {
    if (browsing && target instanceof HTMLElement) origin.current = target;
  }

  return {
    panel,
    trigger,
    rememberTrigger: () => {
      if (document.activeElement instanceof HTMLElement) {
        trigger.current = document.activeElement;
      }
    },
    cancelEdit,
    editing,
    setEditing,
    browsing,
    id,
    rememberOrigin,
    openMemory: (next: number) => {
      rememberOrigin();
      setStack((current) => [...current, next]);
    },
    back: () => {
      setStack((current) => current.slice(0, -1));
    },
    dismiss: () => {
      if (editing) cancelEdit.current?.();
      else onClose();
    },
  };
}

/**
 * After a finger moved the sheet off the browser goes back a little later.
 * Until then the sheet stays away, and then it has no exit.
 */
function putAway(panel: HTMLElement) {
  panel.hidden = true;
  panel.dataset["swiped"] = "";
}

/** Mounted with the portaled content so the sheet ref is ready. */
function SheetSwipe({
  surface,
  under,
  onBack,
  enabled,
}: {
  readonly surface: React.RefObject<HTMLElement | null>;
  readonly under: React.RefObject<HTMLElement | null> | undefined;
  readonly onBack: () => void;
  readonly enabled: boolean;
}) {
  useEdgeBack(
    surface,
    enabled,
    () => {
      flushSync(onBack);
    },
    () => (under?.current ? [under.current] : []),
  );
  return null;
}

/** A sheet that a gesture of the browser has already moved off has no exit. */
function SheetTravel({
  panel,
}: {
  readonly panel: React.RefObject<HTMLDivElement | null>;
}) {
  useLayoutEffect(() => {
    const onTravel = (event: PopStateEvent) => {
      if (travelShown(event) && panel.current !== null) {
        panel.current.dataset["swiped"] = "";
      }
    };
    // Capturing runs before the page changes.
    window.addEventListener("popstate", onTravel, true);
    return () => {
      window.removeEventListener("popstate", onTravel, true);
    };
  }, [panel]);
  return null;
}

/** A document over the profile. It slides on a phone and fades in elsewhere. */
function DocumentPage({
  ref,
  under,
  slide,
  leaving,
  onSlideEnd,
  children,
}: {
  readonly ref: React.RefObject<HTMLDivElement | null>;
  readonly under: React.RefObject<HTMLDivElement | null>;
  readonly slide: PaneSlide | null;
  readonly leaving: boolean;
  readonly onSlideEnd: () => void;
  readonly children: React.ReactNode;
}) {
  const [fades] = useState(!usePhoneLayout());
  usePaneSlide(
    ref,
    () => (under.current ? [under.current] : []),
    slide,
    onSlideEnd,
  );
  return (
    <div
      ref={ref}
      inert={leaving}
      aria-hidden={leaving || undefined}
      className={cn(
        `
          absolute inset-0 scroll-bottom overflow-y-auto overscroll-contain
          bg-background px-5 pt-4
          data-edge-back:shadow-md
        `,
        fades && "motion-safe:animate-fade-in",
      )}
    >
      {children}
    </div>
  );
}

/** Keep the page itself mounted under a document: going back restores both
 * the search/map state and the scroll position where the user left it. */
function ProfileHome({
  ref: scroll,
  browse,
  covered,
  canStart,
  tab,
  setTab,
}: {
  readonly ref: React.RefObject<HTMLDivElement | null>;
  readonly browse: BrowseProps;
  /** A document is open over it. */
  readonly covered: boolean;
  readonly canStart: boolean;
  readonly tab: Tab;
  readonly setTab: (tab: Tab) => void;
}) {
  const { engine, bot, profile, onNewChat } = browse;
  const base = useId();
  const [opened, setOpened] = useState<ReadonlySet<Tab>>(
    () => new Set<Tab>(["about"]),
  );
  const recent = useProfileRead(engine.key, bot.id, recentMemories, profile);
  const skills = useSkills(browse);
  useParked(scroll, covered);
  return (
    <div
      ref={scroll}
      aria-hidden={covered || undefined}
      className="
        isolate min-h-0 flex-1 scroll-pt-16 scroll-bottom overflow-y-auto
        overscroll-contain bg-background
      "
    >
      {tab === "about" ? (
        <ProfileHero
          profile={profile}
          memories={recent.data?.total}
          skills={skills.data?.total}
          onNewChat={onNewChat}
          canStart={canStart}
        />
      ) : (
        <div className="flex items-center gap-2 px-5 pb-2">
          <BotAvatar
            name={profile.name}
            photo={profile.photo}
            look={profile.look}
          />
          <bdi className="truncate text-base font-semibold">
            <PlainText text={profile.name} strict />
          </bdi>
        </div>
      )}
      <div className="sticky top-0 z-sticky bg-background px-5 py-1">
        <ChannelTabs<Tab>
          base={base}
          label={t("profile.sections")}
          tabs={TABS.map(({ id, label }) => ({ id, label: t(label) }))}
          active={tab}
          onChange={(next) => {
            if (scroll.current !== null) scroll.current.scrollTop = 0;
            if (!opened.has(next)) setOpened(new Set(opened).add(next));
            setTab(next);
          }}
        />
      </div>
      <div className="px-5 pt-4">
        <ChannelPanel base={base} id="about" active={tab === "about"}>
          <Overview browse={browse} recent={recent} />
        </ChannelPanel>
        <ChannelPanel base={base} id="memories" active={tab === "memories"}>
          {opened.has("memories") && <MemoryBrowser {...browse} />}
        </ChannelPanel>
        <ChannelPanel base={base} id="skills" active={tab === "skills"}>
          <Skills browse={browse} page={skills} />
        </ChannelPanel>
        <ChannelPanel base={base} id="activity" active={tab === "activity"}>
          {opened.has("activity") && <ActivityList {...browse} />}
        </ChannelPanel>
      </div>
    </div>
  );
}

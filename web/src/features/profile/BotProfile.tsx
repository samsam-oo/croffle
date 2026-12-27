import { Pencil, Settings, X } from "lucide-react";
import { useId, useLayoutEffect, useMemo, useRef, useState } from "react";
import { flushSync } from "react-dom";

import {
  Button,
  Dialog,
  DialogDescription,
  DialogTitle,
  SideSheetContent,
  Tooltip,
  detailContentProps,
  useEdgeBack,
  usePhoneLayout,
} from "../../ui";
import { BotAvatar } from "../bots/BotAvatar";
import { useBotPhotoSaved } from "../bots/BotPhotos";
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

const TABS = [
  { id: "about", label: "About" },
  { id: "memories", label: "Memories" },
  { id: "skills", label: "Skills" },
  { id: "activity", label: "Activity" },
] as const;
type Tab = (typeof TABS)[number]["id"];
type Props = PanelProps & { readonly canStart?: boolean };

/** Workspace is keyed by pairing. Switching bots also drops every loaded
 * document, navigation entry and draft before the next profile can appear. */
export function BotProfile(props: Props) {
  return <ProfileSheet key={props.bot.id} {...props} />;
}

function ProfileSheet(props: Props) {
  const { bot, engine, onClose, onSettings, canStart = true } = props;
  const photoSaved = useBotPhotoSaved();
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
  const revision = useMemo(() => {
    const target = BigInt(bot.id);
    const learning = `bot.${String(bot.id)}.learning`;
    return engine.events.findLast(
      (event) =>
        (event.botId === target &&
          (event.kind === "document_changed" ||
            event.kind === "bot_profile_changed")) ||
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
        onOpenAutoFocus={(event) => {
          rememberTrigger();
          content.onOpenAutoFocus(event);
        }}
      >
        <div className="flex shrink-0 items-center gap-1 py-2 pr-3 pl-5">
          <DialogTitle className="mr-auto min-w-0 truncate">
            {editing ? "Edit profile" : "Bot profile"}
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
                <Pencil aria-hidden="true" className="size-4" /> Edit profile
              </Button>
              <Tooltip label="Bot settings" placement="below" align="end">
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
            aria-label={editing ? "Cancel editing" : "Close profile"}
            onClick={dismiss}
          >
            <X aria-hidden="true" className="size-5" />
          </Button>
        </div>
        <DialogDescription className="sr-only">
          Profile, memories, skills and activity for{" "}
          <PlainText text={profile?.name ?? bot.name} strict />.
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
              Loading profile…
            </p>
          )
        ) : (
          <>
            <ProfileHome
              browse={browse}
              visible={browsing}
              canStart={canStart}
              tab={tab}
              setTab={setTab}
            />
            {id !== undefined && (
              <div
                key={id}
                className="
                  min-h-0 flex-1 scroll-bottom overflow-y-auto
                  overscroll-contain px-5 pt-4
                  motion-safe:animate-pane-in
                "
              >
                <MemoryDetail {...browse} id={id} onBack={back} />
              </div>
            )}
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
                  photoSaved?.(bot.id, saved.photo);
                  accept(saved);
                  setEditing(false);
                }}
              />
            )}
          </>
        )}
        <SheetSwipe panel={panel} onBack={escape} enabled={!editing} />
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

/** Mounted with the portaled content so the sheet ref is ready. */
function SheetSwipe({
  panel,
  onBack,
  enabled,
}: {
  readonly panel: React.RefObject<HTMLDivElement | null>;
  readonly onBack: () => void;
  readonly enabled: boolean;
}) {
  const phone = usePhoneLayout();
  useEdgeBack(panel, phone && enabled, () => {
    flushSync(onBack);
  });
  return null;
}

/** Keep the page itself mounted under a document: going back restores both
 * the search/map state and the scroll position where the user left it. */
function ProfileHome({
  browse,
  visible,
  canStart,
  tab,
  setTab,
}: {
  readonly browse: BrowseProps;
  readonly visible: boolean;
  readonly canStart: boolean;
  readonly tab: Tab;
  readonly setTab: (tab: Tab) => void;
}) {
  const { engine, bot, profile, onOpen, onNewChat } = browse;
  const base = useId();
  const scroll = useRef<HTMLDivElement>(null);
  const [opened, setOpened] = useState<ReadonlySet<Tab>>(
    () => new Set<Tab>(["about"]),
  );
  const recent = useProfileRead(engine.key, bot.id, recentMemories, profile);
  const skills = useSkills(browse);
  return (
    <div
      ref={scroll}
      hidden={!visible}
      className="
        min-h-0 flex-1 scroll-pt-16 scroll-bottom overflow-y-auto
        overscroll-contain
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
          <BotAvatar name={profile.name} photo={profile.photo} />
          <bdi className="truncate text-base font-semibold">
            <PlainText text={profile.name} strict />
          </bdi>
        </div>
      )}
      <div className="sticky top-0 z-sticky bg-background px-5 py-1">
        <ChannelTabs<Tab>
          base={base}
          label="Profile sections"
          tabs={TABS}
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
          <Skills page={skills} onOpen={onOpen} />
        </ChannelPanel>
        <ChannelPanel base={base} id="activity" active={tab === "activity"}>
          {opened.has("activity") && <ActivityList {...browse} />}
        </ChannelPanel>
      </div>
    </div>
  );
}

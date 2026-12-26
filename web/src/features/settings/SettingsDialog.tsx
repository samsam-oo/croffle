import {
  Archive,
  Bot as BotIcon,
  BellRing,
  Blocks,
  Cable,
  KeyRound,
  MessagesSquare,
  Monitor,
  MonitorSmartphone,
  Palette,
  Server,
  Settings,
  ShieldCheck,
  Sparkles,
  type LucideIcon,
} from "lucide-react";
import {
  useContext,
  useEffect,
  useMemo,
  useState,
  useSyncExternalStore,
  type ComponentProps,
  type ReactNode,
} from "react";

import { inDesktopApp, subscribeShowNode, useNodeState } from "../../desktop";
import { canChangeServer } from "../../server";
import {
  Badge,
  Button,
  cn,
  Dialog,
  DialogTrigger,
  SettingsPage,
  SettingsShell,
  shortcutAria,
  shortcutLabel,
  Tooltip,
  useWorkspaceShortcut,
  type SettingsShellItem,
  type SettingsShellPlace,
  type SettingsShellSection,
} from "../../ui";
import { AiSection } from "../ai/AiSection";
import { AiSettings } from "../ai/aiSettings";
import { HELPER_ID } from "../ai/HelperPage";
import { BotAvatar } from "../bots/BotAvatar";
import { useLocalAction } from "../chat/manageLocal";
import type { Bot, ChatTree, TreeChange } from "../connection";
import { botLabels } from "../labels";
import { DEVICES_DESCRIPTION, DevicesList } from "../shell/DevicesList";
import {
  navigate,
  parseRouteId,
  ProfileContext,
  useRouteParam,
} from "../shell/navigation";
import { NODE_STATES } from "../shell/nodeStates";
import type { Theme } from "../theme/theme";
import { AppearancePage } from "./AppearancePage";
import { ARCHIVE_ID, ArchivePage } from "./ArchivePage";
import { BotChannelPermissions } from "./BotChannelPermissions";
import { BotIntegrations } from "./BotIntegrations";
import {
  APPROVALS_ID,
  ASKING_ID,
  BOT_PANELS,
  botPanelRoute,
  CHANNEL_PERMISSIONS_ID,
  CONNECTED_APPS_ID,
  LEARNING_ID,
  MODEL_ORDER_ID,
  PERMISSIONS_ID,
} from "./botPanels";
import { CHANNELS_ID } from "./ChannelDetail";
import { isChat } from "./channels";
import { ChannelsPage } from "./ChannelsPage";
import { ChannelStore } from "./channelStore";
import { ConnectedApps } from "./ConnectedApps";
import { parseSettingsDetail } from "./detailRoute";
import { INTEGRATIONS_TARGET, IntegrationsPage } from "./IntegrationsPage";
import { MCP_TARGET, McpPage } from "./McpPage";
import {
  NODES_ID,
  NodesPage,
  pendingNodes,
  type NodesEngine,
} from "./NodesPage";
import { NotificationsPage } from "./NotificationsPage";
import { PrivacyPage } from "./PrivacyPage";
import { SERVER_ID, ServerPage } from "./ServerPage";
import type { Notifications } from "./useNotifications";
import type { Telemetry } from "./useTelemetry";

/**
 * Every Settings page, in rail order. The rail, the search, and the mobile
 * list all read this one list; each item ID is the element a search result
 * scrolls to and highlights, and its address names it, as in
 * `/settings/appearance/items/theme`; the engine serves the same addresses
 * (see `web.rs`). Bot settings has a page per bot, listed under it in the
 * menu; its items are those of a bot's page (see BOT_ITEMS). Read it through
 * `settingsPages`, which leaves out what this page cannot do.
 */
const PAGES: readonly {
  id: string;
  title: string;
  group: string;
  icon: LucideIcon;
  status?: ReactNode;
  items: readonly { id: string; title: string; keywords?: string }[];
}[] = [
  {
    id: "appearance",
    title: "Appearance",
    group: "General",
    icon: Palette,
    items: [
      {
        id: "theme",
        title: "Theme",
        keywords: "light dark mode color colour night appearance look",
      },
    ],
  },
  {
    id: "notifications",
    title: "Notifications",
    group: "General",
    icon: BellRing,
    items: [
      {
        id: "reply-finished",
        title: "Replies and questions",
        keywords:
          "push notification notify alert phone iphone ios mac macos browser tab permission reply finished done question ask answer needed approval approve request review gateway",
      },
    ],
  },
  {
    id: "privacy",
    title: "Privacy",
    group: "General",
    icon: ShieldCheck,
    items: [
      {
        id: "reports",
        title: "Usage and crash reports",
        keywords: "telemetry analytics diagnostics statistics crash usage",
      },
    ],
  },
  {
    id: "bot-settings",
    title: "Bot settings",
    group: "Intelligence",
    icon: BotIcon,
    items: [],
  },
  {
    id: "ai-accounts",
    title: "AI Accounts",
    group: "Intelligence",
    icon: KeyRound,
    items: [
      {
        id: "accounts",
        title: "AI accounts",
        keywords:
          "sign in login add rename remove check claude codex chatgpt cli",
      },
    ],
  },
  {
    id: SERVER_ID,
    title: "Server",
    group: "Connections",
    icon: Cable,
    items: [
      {
        id: SERVER_ID,
        title: "Current server",
        keywords: "change switch engine address url origin host connect",
      },
    ],
  },
  {
    id: NODES_ID,
    title: "Nodes",
    group: "Connections",
    icon: Monitor,
    get status(): ReactNode {
      return inDesktopApp() ? <LocalNodeStatus /> : null;
    },
    items: [
      {
        id: NODES_ID,
        title: "Nodes",
        keywords:
          "add pair computer approve approval pending grant scopes shell files screen browser bots access withdraw revoke offline status name rename this set up start stop share folder device linked",
      },
    ],
  },
  {
    id: "devices",
    title: "Devices",
    group: "Connections",
    icon: MonitorSmartphone,
    items: [
      {
        id: "devices",
        title: "Paired devices",
        keywords: "revoke pairing phone browser node computer name rename",
      },
    ],
  },
  {
    id: "mcp",
    title: "MCP servers",
    group: "Connections",
    icon: Server,
    items: [
      {
        id: MCP_TARGET,
        title: "MCP servers",
        keywords:
          "mcp model context protocol remote local node computer figma stdio command arguments npx uvx tools server endpoint url streamable http add assign bots access remove oauth sign in login token client id scope connect reconnect disconnect",
      },
    ],
  },
  {
    id: "integrations",
    title: "Integrations",
    group: "Connections",
    icon: Blocks,
    items: [
      {
        id: INTEGRATIONS_TARGET,
        title: "Integrations",
        keywords:
          "composio api key project provider profile apps gmail google calendar github slack notion connected accounts label bots access connect reconnect disconnect revoke",
      },
    ],
  },
  {
    id: CHANNELS_ID,
    title: "Channels",
    group: "Connections",
    icon: MessagesSquare,
    items: [
      {
        id: CHANNELS_ID,
        title: "Channels",
        keywords:
          "discord slack bot token server room webhook hook incoming outgoing github signing secret mention keyword trigger thread reply direct message dm allow users roles typing reaction messenger answering bot memory profile context read platform history older messages",
      },
    ],
  },
  {
    id: HELPER_ID,
    title: "Helper model",
    group: "Other",
    icon: Sparkles,
    items: [
      {
        id: HELPER_ID,
        title: "Helper model",
        keywords:
          "ai account automatic luna name chats titles naming organize folders background",
      },
    ],
  },
  {
    id: ARCHIVE_ID,
    title: "Archived chats",
    group: "Other",
    icon: Archive,
    items: [
      {
        id: ARCHIVE_ID,
        title: "Archived chats",
        keywords:
          "archive restore unarchive hidden closed close group chats folders",
      },
    ],
  },
];

const FIXED_SERVER_PAGES = PAGES.filter(({ id }) => id !== SERVER_ID);

/** The pages there are here: Server only in an app that can change it. */
function settingsPages() {
  return canChangeServer() ? PAGES : FIXED_SERVER_PAGES;
}

/**
 * The settings of a bot's page, which a search opens on the chat's bot, else
 * the first, on the tab that shows it; listed only while there is a bot.
 * Their addresses are those of BOT_PANELS, which also has the app inbox: that
 * is not always on the page, so a search does not offer it.
 */
const BOT_ITEMS: readonly SettingsShellItem[] = [
  {
    id: MODEL_ORDER_ID,
    title: "Model order",
    keywords:
      "ai provider engine default model version auto custom account fallback priority order claude codex chatgpt connect effort reasoning thinking fast mode speed",
  },
  {
    id: APPROVALS_ID,
    title: "Approvals",
    keywords:
      "approval mode auto manual ask confirm risky commands files mcp tools setup servers add connect computer use channel messages soul skills schedules bot handoffs delegate",
  },
  {
    id: PERMISSIONS_ID,
    title: "Permissions",
    keywords:
      "permission manage croffle allow access app settings chats bots admin control",
  },
  {
    id: CHANNEL_PERMISSIONS_ID,
    title: "Channel permissions",
    keywords:
      "discord slack connection server workspace allow deny access send react read history messages upload files attachments edit delete pin threads api scopes",
  },
  {
    id: ASKING_ID,
    title: "Asking",
    keywords:
      "asking mode questions how often frequency autonomous balanced collaborative clarify forget remembered answers",
  },
  {
    id: LEARNING_ID,
    title: "Automatic learning",
    keywords:
      "learn memory memories remember facts dream hour time zone timezone local utc nightly ideas automation schedule cron skill skills draft review tool steps turn on new background",
  },
  {
    id: CONNECTED_APPS_ID,
    title: "Connected apps",
    keywords:
      "mcp url oauth external agents claude chatgpt permissions chat ask full access memory knowledge documents search inbox tasks disconnect",
  },
];

/** The `settings` route of the list, `/settings`; a page's is its ID. */
const LIST = "list";
const BOT_SETTINGS = "bot-settings";
/** Comes before the ID of a setting in the address of a page's setting. */
const ITEMS = "items";

/**
 * The place a `settings` route names: a page's ID, also with what the page
 * has open (which it reads itself; see `useSettingsDetail`) or with one of
 * its settings as `<page>/items/<item ID>`, `bot-settings/<bot ID>`, also
 * with a part of that bot's page (see BOT_PANELS), or null for the list.
 * Undefined for anything else, which opens nothing.
 */
function parsePlace(value: string): SettingsShellPlace | null | undefined {
  if (value === LIST) {
    return null;
  }
  const detail = parseSettingsDetail(value);
  if (detail !== null) {
    return { section: detail.section, subpage: null, item: null };
  }
  const [section = "", second, third, ...rest] = value.split("/");
  const page = settingsPages().find(({ id }) => id === section);
  if (page === undefined || rest.length > 0) {
    return undefined;
  }
  if (second === undefined) {
    return { section, subpage: null, item: null };
  }
  if (section === BOT_SETTINGS) {
    const subpage = parseRouteId(second);
    const item = third === undefined ? null : BOT_PANELS.get(third);
    return subpage === null || item === undefined
      ? undefined
      : { section, subpage, item };
  }
  const item =
    second === ITEMS ? page.items.find(({ id }) => id === third) : undefined;
  return item === undefined
    ? undefined
    : { section, subpage: null, item: item.id };
}

/** The `settings` route of `place`, which `parsePlace` reads back. */
function placeRoute({ section, subpage, item }: SettingsShellPlace): string {
  if (subpage !== null) {
    const panel = item === null ? null : botPanelRoute(subpage, item);
    return panel ?? `${section}/${String(subpage)}`;
  }
  return item === null ? section : `${section}/${ITEMS}/${item}`;
}

function showPlace(
  place: SettingsShellPlace | null,
  mode: "push" | "replace",
): void {
  navigate("settings", place === null ? LIST : placeRoute(place), mode);
}

function LocalNodeStatus() {
  const state = NODE_STATES[useNodeState() ?? ""];
  if (state === undefined) return null;
  const label = `This computer: ${state.text}`;
  return (
    <span
      title={label}
      className={cn("h-2 w-2 shrink-0 rounded-full", state.dot)}
    >
      <span className="sr-only">{label}</span>
    </span>
  );
}

function DevicesPage(props: ComponentProps<typeof DevicesList>) {
  return (
    <SettingsPage title="Devices" description={DEVICES_DESCRIPTION}>
      <DevicesList {...props} id="devices" />
    </SettingsPage>
  );
}

/**
 * The engine's settings and this browser's appearance, one page at a time
 * beside a searchable rail. Every change applies on its own; only removing
 * or revoking something asks first. The Settings button, whose tooltip shows
 * its shortcut, and the shortcut open the list; the shortcut does nothing
 * while Settings is open. While nodes wait for approval, their count beside
 * the button opens Settings on the Nodes page.
 * The address says whether it is open and on which page, such as
 * `/settings/appearance`, and what is open on that page (see
 * `useSettingsDetail`) or which of its settings was opened from a search or
 * a link, so a link or a reload opens it there, once this device's key is
 * known; a bot's page waits for the bots. What was typed in the search is
 * never in it. Closing it returns to the chat it was opened over, or to `/`
 * after a link.
 */
export function SettingsDialog({
  telemetry,
  notifications,
  engineKey,
  bots,
  aiRevision,
  approvalsRevision,
  permissionsRevision,
  askingRevision,
  learningRevision,
  mcpRevision,
  integrationsRevision,
  channelsRevision,
  botId,
  onAccountsChanged,
  theme,
  onToggleTheme,
  nodesEngine,
  deviceProps,
  tree,
  changeTree,
  online,
}: {
  readonly telemetry: Telemetry;
  readonly notifications: Notifications;
  readonly engineKey: string;
  readonly bots: readonly Bot[];
  /** Cursor of the newest AI setting change seen; a change reloads them. */
  readonly aiRevision: bigint;
  /** Cursor of the newest approval policy change seen; a change reloads. */
  readonly approvalsRevision: bigint;
  /** Cursor of the newest permission change seen; a change reloads. */
  readonly permissionsRevision: bigint;
  /** Cursor of the newest asking mode change seen; a change reloads. */
  readonly askingRevision: bigint;
  /** Cursor of the newest learning change seen; a change reloads. */
  readonly learningRevision: bigint;
  /** Cursor of the newest MCP server change seen; a change reloads them. */
  readonly mcpRevision: bigint;
  /** Cursor of the newest integrations change seen; a change reloads them. */
  readonly integrationsRevision: bigint;
  /** Cursor of the newest channel change seen; a change reloads them. */
  readonly channelsRevision: bigint;
  /**
   * The bot the chat shows: the one a search for a bot's setting opens, and
   * the bot a sign-in is for.
   */
  readonly botId?: number | undefined;
  /** Called after the accounts changed here, so other views reload. */
  readonly onAccountsChanged?: (() => void) | undefined;
  readonly theme: Theme;
  readonly onToggleTheme: () => void;
  readonly nodesEngine: NodesEngine;
  readonly deviceProps: ComponentProps<typeof DevicesList>;
  /** The engine's chat tree, for Archived chats; undefined until loaded. */
  readonly tree: ChatTree | undefined;
  readonly changeTree: ((change: TreeChange) => Promise<number>) | undefined;
  /** Whether the engine is reachable, so an archived chat can be restored. */
  readonly online: boolean;
}) {
  const route = useRouteParam("settings");
  useEffect(() => {
    if (!inDesktopApp()) return;
    let frame: number | undefined;
    const unsubscribe = subscribeShowNode(() => {
      const previous = currentRoute().settings;
      navigate("settings", NODES_ID);
      if (previous?.split("/", 1)[0] !== NODES_ID || frame !== undefined) {
        return;
      }
      // Returning from a node's sheet keeps the same scrolled page. Reveal
      // this computer after the sheet has returned focus to its opener.
      frame = window.requestAnimationFrame(() => {
        frame = undefined;
        if (currentRoute().settings !== NODES_ID) return;
        const title = document.querySelector<HTMLElement>(
          '[data-slot="settings-page-title"]',
        );
        title?.focus({ preventScroll: true });
        if (typeof title?.scrollIntoView === "function") {
          title.scrollIntoView({ block: "start" });
        }
      });
    });
    return () => {
      unsubscribe();
      if (frame !== undefined) window.cancelAnimationFrame(frame);
    };
  }, []);
  // A new object per address, also when only what its page has open changed.
  const place = useMemo(
    () => (route === null ? undefined : parsePlace(route)),
    [route],
  );
  const open = place !== undefined && engineKey !== "";
  // Keep this opening's stores and route but never stack two modal focus traps.
  const profiles = useContext(ProfileContext);
  const visible = open && (profiles === null || profiles.active === null);
  const [wasOpen, setWasOpen] = useState(open);
  /**
   * What the AI pages of this opening loaded, so moving between pages does
   * not load them from nothing again; every opening starts over.
   */
  const [aiSettings, setAiSettings] = useState(() => new AiSettings(engineKey));
  if (open !== wasOpen) {
    setWasOpen(open);
  }
  if (aiSettings.engineKey !== engineKey || (open && !wasOpen)) {
    setAiSettings(new AiSettings(engineKey));
  }
  /**
   * The channels, for the Channels page and each bot's permissions on them:
   * one queue of changes, so neither overwrites or loses what the other saves.
   */
  const channelStore = useMemo(() => new ChannelStore(engineKey), [engineKey]);
  /** Whether a change to a Discord or Slack connection was not saved. */
  const channelsUnsaved = useSyncExternalStore(channelStore.subscribe, () =>
    [...channelStore.getSnapshot().drafts.values()].some(
      ({ config, failure }) => failure !== null && isChat(config.provider),
    ),
  );
  const count = deviceProps.devices.length;
  const nodeCount = nodesEngine.nodes.length;
  const pending = pendingNodes(nodesEngine.nodes);
  // Until the engine's bots and chats loaded, a bot may still turn up, and
  // the chat's bot is unknown. Without `changeTree` there is no tree to wait
  // for.
  const loading = changeTree !== undefined && tree === undefined;

  // Show the engine's current choice, which any device may change.
  const { refresh } = telemetry;
  useEffect(() => {
    if (open) {
      refresh();
    }
  }, [open, refresh]);

  // A route that names no page leaves the address too.
  const unknown = route !== null && place === undefined;
  useEffect(() => {
    if (unknown) {
      navigate("settings", null, "replace");
    }
  }, [unknown]);

  useWorkspaceShortcut(
    "settings",
    route === null
      ? () => {
          navigate("settings", LIST);
        }
      : null,
  );
  useLocalAction("open_settings", ({ page, id, view }) => {
    const target = [page ?? LIST, id, view]
      .filter((step) => step !== undefined)
      .join("/");
    const found = parsePlace(target);
    if (found === undefined) {
      throw new Error("Settings has no such page.");
    }
    const about = found?.subpage ?? null;
    if (about !== null && !bots.some((bot) => bot.id === about)) {
      throw new Error("That bot is gone.");
    }
    navigate("settings", target);
  });
  useLocalAction("close_settings", () => {
    navigate("settings", null);
  });

  // The dialog renders while closed too; the menu is rebuilt only when
  // the bots, the chat's bot, or the node or device count change.
  const botEntries = useMemo(() => {
    const labels = botLabels(bots);
    return bots.map((bot) => ({
      id: bot.id,
      title: labels.get(bot.id) ?? bot.name,
      icon: <BotAvatar name={bot.name} size="sm" />,
    }));
  }, [bots]);
  const sections = useMemo<readonly SettingsShellSection[]>(
    () =>
      settingsPages().map((page) =>
        page.id === "devices" && count > 0
          ? { ...page, count }
          : page.id === NODES_ID && nodeCount > 0
            ? { ...page, count: nodeCount }
            : page.id === BOT_SETTINGS
              ? {
                  ...page,
                  items: botEntries.length === 0 ? [] : BOT_ITEMS,
                  subpages: {
                    label: "Bots",
                    empty: "No bots yet.",
                    preferredId: botId,
                    loading,
                    entries: botEntries,
                  },
                }
              : page,
      ),
    [botEntries, botId, count, loading, nodeCount],
  );

  const pageFor = (id: string, subpageId?: number) => {
    switch (id) {
      case "appearance":
        return <AppearancePage theme={theme} onToggleTheme={onToggleTheme} />;
      case "notifications":
        return <NotificationsPage notifications={notifications} />;
      case "privacy":
        return <PrivacyPage telemetry={telemetry} />;
      case "bot-settings": {
        const bot = bots.find((entry) => entry.id === subpageId);
        return (
          <AiSection
            page={id}
            settings={aiSettings}
            bots={bots}
            revision={aiRevision}
            approvalsRevision={approvalsRevision}
            permissionsRevision={permissionsRevision}
            askingRevision={askingRevision}
            learningRevision={learningRevision}
            botId={subpageId}
            onAccountsChanged={onAccountsChanged}
            channelPermissions={
              bot === undefined ? undefined : (
                <BotChannelPermissions
                  key={bot.id}
                  store={channelStore}
                  revision={channelsRevision}
                  bot={bot}
                />
              )
            }
            channelsUnsaved={channelsUnsaved}
          >
            {subpageId === undefined ? null : (
              <>
                <BotIntegrations
                  engineKey={engineKey}
                  revision={integrationsRevision}
                  botId={subpageId}
                />
                <ConnectedApps
                  key={subpageId}
                  engineKey={engineKey}
                  botId={subpageId}
                />
              </>
            )}
          </AiSection>
        );
      }
      case "ai-accounts":
      case HELPER_ID:
        return (
          <AiSection
            page={id}
            settings={aiSettings}
            bots={bots}
            revision={aiRevision}
            approvalsRevision={approvalsRevision}
            permissionsRevision={permissionsRevision}
            askingRevision={askingRevision}
            learningRevision={learningRevision}
            botId={botId}
            onAccountsChanged={onAccountsChanged}
          />
        );
      case SERVER_ID:
        return <ServerPage />;
      case NODES_ID:
        return (
          <NodesPage
            engine={nodesEngine}
            bots={bots}
            currentId={deviceProps.currentId}
          />
        );
      case "devices":
        return <DevicesPage {...deviceProps} />;
      case "mcp":
        return (
          <McpPage
            engineKey={engineKey}
            nodes={nodesEngine.nodes}
            online={nodesEngine.status === "online"}
            bots={bots}
            revision={mcpRevision}
            botId={botId}
          />
        );
      case "integrations":
        return (
          <IntegrationsPage
            engineKey={engineKey}
            bots={bots}
            revision={integrationsRevision}
            botId={botId}
          />
        );
      case CHANNELS_ID:
        return (
          <ChannelsPage
            engineKey={engineKey}
            store={channelStore}
            bots={bots}
            revision={channelsRevision}
            botId={botId}
          />
        );
      case ARCHIVE_ID:
        return (
          <ArchivePage
            bots={bots}
            tree={tree}
            changeTree={changeTree}
            online={online}
          />
        );
      default:
        return null;
    }
  };

  return (
    <Dialog
      open={visible}
      onOpenChange={(next) => {
        navigate("settings", next ? LIST : null);
      }}
    >
      <Tooltip
        label="Settings"
        shortcut={shortcutLabel("settings")}
        align="start"
      >
        {(trigger) => (
          <DialogTrigger asChild>
            <Button
              {...trigger}
              variant="ghost"
              size="icon"
              aria-keyshortcuts={shortcutAria("settings")}
            >
              <Settings aria-hidden="true" className="size-4" />
            </Button>
          </DialogTrigger>
        )}
      </Tooltip>
      {pending === 0 ? null : (
        <Tooltip
          label={`${String(pending)} pending ${pending === 1 ? "node" : "nodes"}`}
          align="start"
        >
          {(trigger) => (
            <Button
              {...trigger}
              variant="ghost"
              size="icon"
              onClick={() => {
                navigate("settings", NODES_ID);
              }}
            >
              <Badge
                variant="warning"
                className="
                  min-w-5 justify-center rounded-full px-1 tabular-nums
                "
              >
                {pending > 99 ? "99+" : pending}
              </Badge>
            </Button>
          )}
        </Tooltip>
      )}
      {/* Gone at once when closed, so it never names a page after that. */}
      {visible ? (
        <SettingsShell
          sections={sections}
          place={place}
          onPlaceChange={showPlace}
        >
          {pageFor}
        </SettingsShell>
      ) : null}
    </Dialog>
  );
}

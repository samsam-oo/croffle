import {
  Archive,
  Bot as BotIcon,
  BellRing,
  Blocks,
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
import { useEffect, useMemo, useState, type ComponentProps } from "react";

import {
  Badge,
  Button,
  Dialog,
  DialogTrigger,
  SettingsPage,
  SettingsShell,
  type SettingsShellItem,
  type SettingsShellPlace,
  type SettingsShellSection,
} from "../../ui";
import { AiSection } from "../ai/AiSection";
import { AiSettings } from "../ai/aiSettings";
import { HELPER_ID } from "../ai/HelperPage";
import { BotAvatar } from "../bots/BotAvatar";
import type { Bot, ChatTree, TreeChange } from "../connection";
import { botLabels } from "../labels";
import { DEVICES_DESCRIPTION, DevicesList } from "../shell/DevicesList";
import { navigate, parseRouteId, useRouteParam } from "../shell/navigation";
import type { Theme } from "../theme/useTheme";
import { AppearancePage } from "./AppearancePage";
import { ARCHIVE_ID, ArchivePage } from "./ArchivePage";
import { BotIntegrations } from "./BotIntegrations";
import { CHANNELS_ID } from "./ChannelDetail";
import { ChannelsPage } from "./ChannelsPage";
import {
  APP_SHARING_ID,
  CONNECTED_APPS_ID,
  ConnectedApps,
} from "./ConnectedApps";
import { INTEGRATIONS_TARGET, IntegrationsPage } from "./IntegrationsPage";
import { MCP_TARGET, McpPage } from "./McpPage";
import {
  NODES_ID,
  NodesPage,
  pendingNodes,
  type NodesEngine,
} from "./NodesPage";
import { OlloPage } from "./OlloPage";
import { PrivacyPage } from "./PrivacyPage";
import type { Telemetry } from "./useTelemetry";

/**
 * Every Settings page, in rail order. The rail, the search, and the mobile
 * list all read this one list; each item ID is the element a search result
 * scrolls to and highlights. Bot settings has a page per bot, listed under
 * it in the menu; its items are those of a bot's page (see BOT_ITEMS).
 */
const PAGES: readonly {
  id: string;
  title: string;
  group: string;
  icon: LucideIcon;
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
    id: NODES_ID,
    title: "Nodes",
    group: "Connections",
    icon: Monitor,
    items: [
      {
        id: NODES_ID,
        title: "Nodes",
        keywords:
          "add pair computer approve approval pending grant scopes shell files screen browser withdraw revoke offline status name rename",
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
          "mcp model context protocol remote tools server endpoint url streamable http add assign bots access remove oauth sign in login token client id scope connect reconnect disconnect",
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
          "composio api key project profile apps gmail google calendar github slack notion connected accounts label bots access connect reconnect disconnect revoke",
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
          "discord slack bot token server room webhook hook incoming outgoing github signing secret mention keyword trigger thread reply direct message dm allow users roles typing reaction messenger answering bot memory profile",
      },
    ],
  },
  {
    id: "ollo",
    title: "OLLO",
    group: "Connections",
    icon: BellRing,
    items: [
      {
        id: "ollo",
        title: "OLLO login",
        keywords: "push notifications one-time code hosted account log out",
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

/**
 * The settings of a bot's page, which a search opens on the chat's bot, else
 * the first; listed only while there is a bot.
 */
const BOT_ITEMS: readonly SettingsShellItem[] = [
  {
    id: "order",
    title: "Model order",
    keywords:
      "ai provider engine default model version auto custom account fallback priority order claude codex chatgpt connect effort reasoning thinking fast mode speed",
  },
  {
    id: "approvals",
    title: "Approvals",
    keywords:
      "approval mode auto manual allow ask permission permissions confirm risky commands files computer use channel messages soul skills schedules bot handoffs delegate",
  },
  {
    id: CONNECTED_APPS_ID,
    title: "Connected apps",
    keywords:
      "mcp url oauth external agents claude chatgpt permissions inbox tasks disconnect",
  },
  {
    id: APP_SHARING_ID,
    title: "Shared with apps",
    keywords: "external profile description capabilities notes knowledge mcp",
  },
];

/** The `settings` route of the list, `/settings`; a page's is its ID. */
const LIST = "list";
const BOT_SETTINGS = "bot-settings";

/**
 * The place a `settings` route names: a page's ID, `bot-settings/<bot ID>`,
 * or null for the list. Undefined for anything else, which opens nothing.
 */
function parsePlace(value: string): SettingsShellPlace | null | undefined {
  if (value === LIST) {
    return null;
  }
  if (PAGES.some(({ id }) => id === value)) {
    return { section: value, subpage: null };
  }
  const prefix = `${BOT_SETTINGS}/`;
  const subpage = value.startsWith(prefix)
    ? parseRouteId(value.slice(prefix.length))
    : null;
  return subpage === null ? undefined : { section: BOT_SETTINGS, subpage };
}

function showPlace(
  place: SettingsShellPlace | null,
  mode: "push" | "replace",
): void {
  let value = place?.section ?? LIST;
  if (place !== null && place.subpage !== null) {
    value += `/${String(place.subpage)}`;
  }
  navigate("settings", value, mode);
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
 * or revoking something asks first. While nodes wait for approval, their
 * count beside the Settings button opens Settings on the Nodes page.
 * The address says whether it is open and on which page, such as
 * `/settings/appearance`, so a link or a reload opens it there, once this
 * device's key is known; a bot's page waits for the bots. Closing it returns
 * to the chat it was opened over, or to `/` after a link.
 */
export function SettingsDialog({
  telemetry,
  engineKey,
  bots,
  aiRevision,
  approvalsRevision,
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
  readonly engineKey: string;
  readonly bots: readonly Bot[];
  /** Cursor of the newest AI setting change seen; a change reloads them. */
  readonly aiRevision: bigint;
  /** Cursor of the newest approval policy change seen; a change reloads. */
  readonly approvalsRevision: bigint;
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
  const place = useMemo(
    () => (route === null ? undefined : parsePlace(route)),
    [route],
  );
  const open = place !== undefined && engineKey !== "";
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
      PAGES.map((page) =>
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
      case "privacy":
        return <PrivacyPage telemetry={telemetry} />;
      case "bot-settings":
        return (
          <AiSection
            page={id}
            settings={aiSettings}
            bots={bots}
            revision={aiRevision}
            approvalsRevision={approvalsRevision}
            botId={subpageId}
            onAccountsChanged={onAccountsChanged}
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
      case "ai-accounts":
      case HELPER_ID:
        return (
          <AiSection
            page={id}
            settings={aiSettings}
            bots={bots}
            revision={aiRevision}
            approvalsRevision={approvalsRevision}
            botId={botId}
            onAccountsChanged={onAccountsChanged}
          />
        );
      case NODES_ID:
        return <NodesPage engine={nodesEngine} />;
      case "devices":
        return <DevicesPage {...deviceProps} />;
      case "mcp":
        return (
          <McpPage
            engineKey={engineKey}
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
            bots={bots}
            revision={channelsRevision}
            botId={botId}
          />
        );
      case "ollo":
        return <OlloPage engineKey={engineKey} />;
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
      open={open}
      onOpenChange={(next) => {
        navigate("settings", next ? LIST : null);
      }}
    >
      <DialogTrigger asChild>
        <Button variant="ghost" size="icon" aria-label="Settings">
          <Settings aria-hidden="true" className="size-4" />
        </Button>
      </DialogTrigger>
      {pending === 0 ? null : (
        <Button
          variant="ghost"
          size="sm"
          aria-label={`${String(pending)} pending ${pending === 1 ? "node" : "nodes"}`}
          className="px-1"
          onClick={() => {
            navigate("settings", NODES_ID);
          }}
        >
          <Badge variant="warning">
            <Monitor aria-hidden="true" className="size-4" />
            {pending}
          </Badge>
        </Button>
      )}
      {/* Gone at once when closed, so it never names a page after that. */}
      {open ? (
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

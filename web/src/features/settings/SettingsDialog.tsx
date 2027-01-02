import {
  Archive,
  Bell,
  Bot as BotIcon,
  Blocks,
  Cable,
  CalendarClock,
  ChartColumn,
  EyeOff,
  Globe,
  Keyboard,
  KeyRound,
  Link2,
  MessagesSquare,
  Monitor,
  MonitorSmartphone,
  Puzzle,
  Settings,
  Users,
  Vault,
  X,
  type LucideIcon,
} from "lucide-react";
import {
  useContext,
  useEffect,
  useMemo,
  useRef,
  useState,
  useSyncExternalStore,
  type ComponentProps,
  type ReactNode,
} from "react";

import { inDesktopApp, subscribeShowNode, useNodeState } from "../../desktop";
import { useT, type PlainKey, type t as Translate } from "../../i18n";
import { canChangeServer } from "../../server";
import {
  Badge,
  Button,
  cn,
  SettingsPage,
  SettingsShell,
  Tooltip,
  usePhoneLayout,
  useShortcuts,
  useWorkspaceShortcut,
  type SettingsShellPlace,
  type SettingsShellSection,
} from "../../ui";
import { AiSection } from "../ai/AiSection";
import { AiSettings } from "../ai/aiSettings";
import { HELPER_ID } from "../ai/HelperPage";
import { BotAvatar } from "../bots/BotAvatar";
import { useBotMenu } from "../bots/useBotMenu";
import { useLocalAction } from "../chat/manageLocal";
import type {
  Bot,
  ChatEvent,
  ChatTree,
  Engine,
  TreeChange,
} from "../connection";
import { botLabels } from "../labels";
import type { PeopleApi } from "../people/types";
import type { DevicesList } from "../shell/DevicesList";
import {
  MobileNavigation,
  NavigationButton,
  SettingsPane,
} from "../shell/MobileNavigation";
import {
  currentRoute,
  navigate,
  parseRouteId,
  ProfileContext,
  useRouteParam,
} from "../shell/navigation";
import { NODE_STATES } from "../shell/nodeStates";
import { SCHEDULES_ID } from "../schedules/ScheduleParts";
import { SchedulesPage } from "../schedules/SchedulesPage";
import { SKILLS_ID, SkillsPage } from "../skills/SkillsPage";
import type { ThemeChoice } from "../theme/theme";
import { USAGE_ID, UsagePage } from "../usage/UsagePage";
import { VaultPage } from "../vault/VaultPage";
import { ArchivePage } from "./ArchivePage";
import { ARCHIVE_ID } from "./archivePlace";
import { BotBrowserProxy } from "./BotBrowserProxy";
import { BotChannelPermissions } from "./BotChannelPermissions";
import { BotIntegrations } from "./BotIntegrations";
import { BotListPage } from "./BotListPage";
import {
  APPROVALS_ID,
  ASKING_ID,
  BOT_PANELS,
  botPanelRoute,
  BROWSER_PROXY_ID,
  CHANNEL_PERMISSIONS_ID,
  CONNECTED_APPS_ID,
  DELETE_BOT_ID,
  IMAGES_ID,
  LEARNING_ID,
  MODEL_ORDER_ID,
  PERMISSIONS_ID,
} from "./botPanels";
import { CHANNELS_ID } from "./ChannelDetail";
import { isChat } from "./channels";
import { ChannelsPage } from "./ChannelsPage";
import { ChannelStore } from "./channelStore";
import { ConnectedApps } from "./ConnectedApps";
import { DeleteBot } from "./DeleteBot";
import {
  parseSchedulesBot,
  parseSettingsDetail,
  settingsDetailPage,
} from "./detailRoute";
import { DevicesPage } from "./DevicesPage";
import { FEDERATION_ID, FederationPage } from "./FederationPage";
import { GeneralPage } from "./GeneralPage";
import { HIDDEN_BY_DEFAULT_ID, HIDDEN_ID, HiddenPage } from "./HiddenPage";
import { INTEGRATIONS_TARGET, IntegrationsPage } from "./IntegrationsPage";
import { LINKS_ID, LinksPage } from "./Links";
import { MCP_TARGET, McpPage } from "./McpPage";
import { MEMBERS_ID, MembersPage } from "./MembersPage";
import type { NodesEngine } from "./nodeEntries";
import { NODES_ID, NodesPage, pendingNodes } from "./NodesPage";
import { NotificationsPage } from "./NotificationsPage";
import { SERVER_ID, ServerPage } from "./ServerPage";
import {
  hasKeyboard,
  SHORTCUTS_ID,
  ShortcutsPage,
  useHasKeyboard,
} from "./ShortcutsPage";
import type { Notifications } from "./useNotifications";
import type { Telemetry } from "./useTelemetry";

const GENERAL = "general";
const NOTIFICATIONS = "notifications";
const BOT_SETTINGS = "bot-settings";
const ADMINISTRATION = "settings.group.administration";

/** A setting that the search finds; its title is the key of the text. */
interface PageItem {
  readonly id: string;
  readonly title: PlainKey;
  /** In any language: all of them are searched. */
  readonly keywords?: string;
}

function namedItems(items: readonly PageItem[], t: typeof Translate) {
  return items.map((item) => ({ ...item, title: t(item.title) }));
}

/**
 * Every Settings page. PAGES puts these in rail order for the rail, search,
 * and mobile list; each item ID is the element a search result
 * scrolls to and highlights, and its address names it, as in
 * `/settings/general/items/theme`; the engine serves the same addresses
 * (see `web.rs`). Bot settings lists the bots, each with a page; its items
 * are those of a bot's page (see BOT_ITEMS). Read it through
 * `settingsPages`, which leaves out what this page cannot do.
 */
const PAGE_DEFINITIONS: readonly {
  id: string;
  title: PlainKey;
  group: PlainKey | null;
  icon: LucideIcon;
  status?: ReactNode;
  items: readonly PageItem[];
}[] = [
  {
    id: GENERAL,
    title: "settings.page.general",
    group: "settings.group.preferences",
    icon: Settings,
    items: [
      {
        id: "theme",
        title: "settings.theme",
        keywords:
          "light dark system automatic mode color colour night appearance look",
      },
      {
        id: "language",
        title: "settings.language",
        keywords: "language locale translation english korean 언어 한국어 영어",
      },
      {
        id: "reports",
        title: "settings.item.reports",
        keywords:
          "privacy telemetry analytics diagnostics statistics crash usage",
      },
      {
        id: "auto-topic",
        title: "settings.item.autoTopic",
        keywords:
          "automatic topic folders organize organization chat conversation new default 자동 주제 폴더 대화 정리",
      },
      {
        id: HELPER_ID,
        title: "settings.item.helperModel",
        keywords:
          "ai account automatic luna name chats titles naming organize folders background",
      },
    ],
  },
  {
    id: NOTIFICATIONS,
    title: "settings.page.notifications",
    group: "settings.group.preferences",
    icon: Bell,
    items: [
      {
        id: "reply-finished",
        title: "settings.item.notify",
        keywords:
          "push notifications notify alert phone iphone ios mac macos windows taskbar badge browser tab permission reply replies finished done question ask answer needed approval approve request review gateway inbox important activity scheduled mentions 알림 답장 완료 승인 질문",
      },
      {
        id: "security-key-read",
        title: "settings.item.securityKeyRead",
        keywords:
          "security vault secret key value read access alert notification password token 보안 금고 키값 비밀 읽기 알림",
      },
    ],
  },
  {
    id: SHORTCUTS_ID,
    title: "settings.page.shortcuts",
    group: "settings.group.preferences",
    icon: Keyboard,
    items: [
      {
        id: SHORTCUTS_ID,
        title: "shortcuts.title",
        keywords:
          "hotkeys hotkey key keybinding binding combination ctrl cmd change customize reset enter shift send new line message 단축키 키보드 바로가기 조합 변경 초기화 보내기 줄바꿈 메시지 입력",
      },
    ],
  },
  {
    id: "ai-accounts",
    title: "settings.page.aiAccounts",
    group: "settings.group.aiBots",
    icon: KeyRound,
    items: [
      {
        id: "accounts",
        title: "settings.item.aiAccounts",
        keywords:
          "sign in login add rename remove check claude codex chatgpt cli",
      },
    ],
  },
  {
    id: USAGE_ID,
    title: "settings.page.usage",
    group: "settings.group.aiBots",
    icon: ChartColumn,
    items: [
      {
        id: USAGE_ID,
        title: "settings.item.usage",
        keywords:
          "usage tokens cost cache spend price model statistics 토큰 비용 사용량",
      },
    ],
  },
  {
    id: "integrations",
    title: "settings.page.integrations",
    group: "settings.group.connections",
    icon: Blocks,
    items: [
      {
        id: MCP_TARGET,
        title: "settings.item.mcp",
        keywords:
          "mcp model context protocol remote local node computer figma stdio command arguments npx uvx tools server endpoint url streamable http add edit rename assign bots access remove oauth sign in login token client id scope connect reconnect disconnect",
      },
      {
        id: INTEGRATIONS_TARGET,
        title: "settings.item.apps",
        keywords:
          "composio gmail google calendar github slack notion connected accounts label bots access connect reconnect disconnect revoke",
      },
      {
        id: "app-provider",
        title: "settings.item.appProvider",
        keywords: "composio api key project provider profile setup",
      },
    ],
  },
  {
    id: "vault",
    title: "settings.page.vault",
    group: "settings.group.connections",
    icon: Vault,
    items: [
      {
        id: "vault-items",
        title: "settings.item.vaultItems",
        keywords:
          "vault secret password login file otp ssh api key autofill temporary access item type custom fields",
      },
      {
        id: "vault-security",
        title: "settings.item.vaultSecurity",
        keywords:
          "vault emergency lock unlock rotate key protected browser sessions",
      },
      {
        id: "vault-providers",
        title: "settings.item.vaultProviders",
        keywords:
          "vault 1password dashlane dcli bitwarden keychain hashicorp references",
      },
      {
        id: "vault-trusted-sites",
        title: "settings.item.vaultTrustedSites",
        keywords: "vault trust other site login consent without asking",
      },
      {
        id: "vault-activity",
        title: "settings.item.vaultActivity",
        keywords: "vault usage log history",
      },
    ],
  },
  {
    id: SCHEDULES_ID,
    title: "settings.page.schedules",
    group: "settings.group.aiBots",
    icon: CalendarClock,
    items: [
      {
        id: SCHEDULES_ID,
        title: "settings.page.schedules",
        keywords:
          "automation routine reminder prompt cron repeat time daily weekly pause resume run now new chat",
      },
    ],
  },
  {
    id: SKILLS_ID,
    title: "settings.page.skills",
    group: "settings.group.aiBots",
    icon: Puzzle,
    items: [
      {
        id: SKILLS_ID,
        title: "settings.item.skills",
        keywords:
          "shared skills skill management common every all bots chosen share sharing unshare procedure instructions steps how to 스킬 관리 공유 해제 공용 모든 봇 선택한 봇 쓰는 봇 절차 방법",
      },
    ],
  },
  {
    id: BOT_SETTINGS,
    title: "settings.page.botSettings",
    group: "settings.group.aiBots",
    icon: BotIcon,
    items: [],
  },
  {
    id: SERVER_ID,
    title: "settings.page.server",
    group: "settings.group.connections",
    icon: Cable,
    items: [
      {
        id: SERVER_ID,
        title: "settings.item.server",
        keywords: "change switch engine address url origin host connect",
      },
    ],
  },
  {
    id: NODES_ID,
    title: "settings.page.nodes",
    group: "settings.group.connections",
    icon: Monitor,
    get status(): ReactNode {
      return inDesktopApp() ? <LocalNodeStatus /> : null;
    },
    items: [
      {
        id: NODES_ID,
        title: "settings.page.nodes",
        keywords:
          "add pair computer approve approval pending grant scopes shell files screen browser bots access withdraw revoke offline status name rename this set up start stop share folder device linked",
      },
    ],
  },
  {
    id: "devices",
    title: "settings.page.devices",
    group: "settings.group.connections",
    icon: MonitorSmartphone,
    items: [
      {
        id: "devices",
        title: "settings.item.devices",
        keywords:
          "pair another device qr code link add pairing phone browser node computer name rename revoke",
      },
    ],
  },
  {
    id: LINKS_ID,
    title: "settings.page.links",
    group: "settings.group.connections",
    icon: Link2,
    items: [
      {
        id: LINKS_ID,
        title: "settings.page.links",
        keywords:
          "pairing sign in login device link usable active reusable expiry cancel 링크 로그인 기기 연결 만료 재사용 취소",
      },
    ],
  },
  {
    id: CHANNELS_ID,
    title: "settings.page.channels",
    group: "settings.group.connections",
    icon: MessagesSquare,
    items: [
      {
        id: CHANNELS_ID,
        title: "settings.page.channels",
        keywords:
          "discord slack bot token server room webhook hook incoming outgoing github signing secret mention keyword trigger thread reply direct message dm allow users roles typing reaction messenger answering bot memory profile context read platform history older messages",
      },
    ],
  },
  {
    id: MEMBERS_ID,
    title: "settings.page.members",
    group: ADMINISTRATION,
    icon: Users,
    items: [
      {
        id: MEMBERS_ID,
        title: "settings.page.members",
        keywords:
          "local accounts users invite invitation link access roles admin suspend restore transfer ownership 초대 링크",
      },
    ],
  },
  {
    id: FEDERATION_ID,
    title: "settings.page.federation",
    group: ADMINISTRATION,
    icon: Globe,
    items: [
      {
        id: FEDERATION_ID,
        title: "settings.page.federation",
        keywords:
          "public domain address server enable disable allow allowed block blocked domains policy remote friends",
      },
    ],
  },
  {
    id: ARCHIVE_ID,
    title: "settings.page.archived",
    group: "settings.group.chats",
    icon: Archive,
    items: [
      {
        id: ARCHIVE_ID,
        title: "settings.page.archived",
        keywords:
          "archive restore unarchive hidden closed close group chats folders shared rooms view history",
      },
    ],
  },
  {
    id: HIDDEN_ID,
    title: "settings.page.hidden",
    group: "settings.group.chats",
    icon: EyeOff,
    items: [
      {
        id: HIDDEN_ID,
        title: "settings.page.hidden",
        keywords: "hide hidden show again unhide chat list",
      },
      {
        id: HIDDEN_BY_DEFAULT_ID,
        title: "settings.item.hiddenByDefault",
        keywords:
          "hide hidden automatically connected apps agents mcp bots work handoffs new chats list",
      },
    ],
  },
];

/** Navigation hierarchy shared by desktop, mobile, and search. */
const PAGE_ORDER: readonly string[] = [
  GENERAL,
  NOTIFICATIONS,
  SHORTCUTS_ID,
  ARCHIVE_ID,
  HIDDEN_ID,
  BOT_SETTINGS,
  SKILLS_ID,
  "ai-accounts",
  USAGE_ID,
  SCHEDULES_ID,
  "integrations",
  NODES_ID,
  "devices",
  LINKS_ID,
  CHANNELS_ID,
  "vault",
  SERVER_ID,
  MEMBERS_ID,
  FEDERATION_ID,
];
const PAGES = PAGE_DEFINITIONS.toSorted(
  (a, b) => PAGE_ORDER.indexOf(a.id) - PAGE_ORDER.indexOf(b.id),
);

/**
 * The pages there are here: Server only in an app that can change it, and
 * Shortcuts only with a keyboard.
 */
function settingsPages(keyboard = hasKeyboard()) {
  const server = canChangeServer();
  return PAGES.filter(
    ({ id }) =>
      (server || id !== SERVER_ID) && (keyboard || id !== SHORTCUTS_ID),
  );
}

/**
 * The settings of a bot's page, which a search opens on the chat's bot, else
 * the first, on the tab that shows it; listed only while there is a bot.
 * Their addresses are those of BOT_PANELS, which also has the app inbox: that
 * is not always on the page, so a search does not offer it.
 */
const BOT_ITEMS: readonly PageItem[] = [
  {
    id: MODEL_ORDER_ID,
    title: "settings.item.modelOrder",
    keywords:
      "ai provider engine default model version auto custom account fallback priority order claude codex chatgpt connect effort reasoning thinking fast mode speed",
  },
  {
    id: IMAGES_ID,
    title: "settings.item.images",
    keywords:
      "picture pictures image images generation generate draw drawing art openai codex account",
  },
  {
    id: APPROVALS_ID,
    title: "settings.item.approvals",
    keywords:
      "approval mode auto manual ask confirm risky commands files mcp tools setup servers add connect computer use browser web search read pages channel messages soul skills schedules bot handoffs delegate",
  },
  {
    id: PERMISSIONS_ID,
    title: "settings.item.permissions",
    keywords:
      "permission manage croffle allow access app settings chats bots admin control",
  },
  {
    id: BROWSER_PROXY_ID,
    title: "settings.item.browserProxy",
    keywords: "proxy http https socks5 network connection ip address",
  },
  {
    id: DELETE_BOT_ID,
    title: "settings.item.deleteBot",
    keywords: "remove bot private chats",
  },
  {
    id: CHANNEL_PERMISSIONS_ID,
    title: "settings.item.channelPermissions",
    keywords:
      "discord slack connection server workspace allow deny access send react read history messages upload files attachments edit delete pin threads api scopes",
  },
  {
    id: ASKING_ID,
    title: "settings.item.asking",
    keywords:
      "asking back mode questions how often frequency rarely normally often autonomous balanced collaborative clarify forget remembered answers 질문 되묻기 빈도 기억한 답변",
  },
  {
    id: LEARNING_ID,
    title: "settings.item.learning",
    keywords:
      "learn memory memories remember facts dream hour time zone timezone local utc nightly ideas automation schedule cron skill skills draft review tool steps turn on new background",
  },
  {
    id: CONNECTED_APPS_ID,
    title: "settings.item.connectedApps",
    keywords:
      "mcp url oauth external agents claude chatgpt permissions chat ask full access memory knowledge documents search inbox tasks disconnect",
  },
];

/** The `settings` route of the list, `/settings`; a page's is its ID. */
const LIST = "list";
/** Comes before the ID of a setting in the address of a page's setting. */
const ITEMS = "items";
const NO_BOT_ENTRIES = [] as const;

/** Each former standalone page had exactly one searchable setting. */
const FORMER_PAGES: ReadonlyMap<string, string> = new Map([
  ["appearance", "theme"],
  ["privacy", "reports"],
  [HELPER_ID, HELPER_ID],
  [MCP_TARGET, MCP_TARGET],
]);

/**
 * The place a `settings` route names: a page's ID, also with what the page
 * has open (which it reads itself; see `useSettingsDetail`) or with one of
 * its settings as `<page>/items/<item ID>`, `schedules/bots/<bot ID>`,
 * `bot-settings/<bot ID>`, also
 * with a part of that bot's page (see BOT_PANELS), or null for the list.
 * Undefined for anything else, which opens nothing.
 */
function parsePlace(
  value: string,
  integrationsItem: string | null = null,
): SettingsShellPlace | null | undefined {
  if (value === LIST) {
    return null;
  }
  const detail = parseSettingsDetail(value);
  if (detail !== null) {
    const section = settingsDetailPage(detail.section);
    return {
      section,
      subpage: null,
      item: section === "integrations" ? integrationsItem : null,
    };
  }
  if (parseSchedulesBot(value) !== null) {
    return { section: SCHEDULES_ID, subpage: null, item: null };
  }
  const [section = "", second, third, ...rest] = value.split("/");
  // Keep the former General notification link, without offering it twice
  // in search or treating the Notifications page as a former General page.
  if (
    section === GENERAL &&
    second === ITEMS &&
    third === "reply-finished" &&
    rest.length === 0
  ) {
    return { section: NOTIFICATIONS, subpage: null, item: third };
  }
  const formerItem = FORMER_PAGES.get(section);
  if (formerItem !== undefined) {
    if (
      rest.length > 0 ||
      (second !== undefined && (second !== ITEMS || third !== formerItem))
    ) {
      return undefined;
    }
    // MCP is first. Its list address also closes direct links, so don't
    // focus Add server instead of the row the sheet returns focus to.
    return {
      section: section === MCP_TARGET ? "integrations" : GENERAL,
      subpage: null,
      item: section === MCP_TARGET && second === undefined ? null : formerItem,
    };
  }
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

export function canAdminister(people: PeopleApi | null) {
  return (
    people !== null &&
    people.accounts.can_invite &&
    people.accounts.me.role !== "member"
  );
}

/** Name the page, not a search target or detail link within it. */
export function settingsPageTitle(
  route: string,
  bots: readonly Bot[],
  admin: boolean,
  t: typeof Translate,
): string {
  const place = parsePlace(route);
  if (
    !place ||
    (!admin &&
      (place.section === MEMBERS_ID || place.section === FEDERATION_ID))
  )
    return t("settings.title");
  const page = settingsPages().find(({ id }) => id === place.section);
  const title =
    place.subpage === null
      ? page && t(page.title)
      : botLabels(bots).get(place.subpage);
  return title === undefined
    ? t("settings.title")
    : t("settings.titleOf", { page: title });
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

/** Never let a late reply replace a page the user opened in the meantime. */
function leaveBotPage(route: string | null) {
  if (currentRoute().settings === route) {
    navigate("settings", BOT_SETTINGS, "replace");
  }
}

function LocalNodeStatus() {
  const t = useT();
  const state = NODE_STATES[useNodeState() ?? ""];
  if (state === undefined) return null;
  const label = t("settings.thisComputer", { state: state.text });
  return (
    <span
      title={label}
      className={cn("h-2 w-2 shrink-0 rounded-full", state.dot)}
    >
      <span className="sr-only">{label}</span>
    </span>
  );
}

function CheckingAccessStatus({ notice }: { readonly notice: ReactNode }) {
  const t = useT();
  return (
    <>
      <p role="status" className="text-sm text-muted-foreground">
        {t("settings.checkingAccess")}
      </p>
      {notice}
    </>
  );
}

function CheckingAccessPage({ notice }: { readonly notice: ReactNode }) {
  const t = useT();
  return (
    <SettingsPage title={t("settings.title")}>
      <CheckingAccessStatus notice={notice} />
    </SettingsPage>
  );
}

/**
 * The engine's settings and this browser's appearance, one page at a time
 * beside a searchable rail. Every change applies on its own; only removing
 * or revoking something asks first. The Settings button, whose tooltip shows
 * its shortcut, and the shortcut open the list; the shortcut does nothing
 * while Settings is open. While nodes wait for approval, their count beside
 * the button opens Settings on the Nodes page. In the bottom bar the count
 * is a badge instead, with the shortcut at the top of the Settings list.
 * The address says whether it is open and on which page, such as
 * `/settings/general`, and what is open on that page (see
 * `useSettingsDetail`) or which of its settings was opened from a search or
 * a link, so a link or a reload opens it there, once this device's key is
 * known; a bot's page waits for the bots. What was typed in the search is
 * never in it. Closing it returns to the chat it was opened over, or to `/`
 * after a link.
 */
export function SettingsDialog({
  disconnect,
  telemetry,
  people = null,
  peopleNotice,
  notifications,
  engineKey,
  bots,
  events,
  aiRevision,
  approvalsRevision,
  permissionsRevision,
  askingRevision,
  learningRevision,
  imagesRevision,
  mcpRevision,
  integrationsRevision,
  channelsRevision,
  botId,
  onAccountsChanged,
  theme,
  onChooseTheme,
  nodesEngine,
  deviceProps,
  tree,
  changeTree,
  searchMessages,
  online,
}: {
  readonly disconnect?: ReactNode;
  readonly telemetry: Telemetry;
  readonly people?: PeopleApi | null;
  readonly peopleNotice?: ReactNode;
  readonly notifications: Notifications;
  readonly engineKey: string;
  readonly bots: readonly Bot[];
  readonly events?: readonly ChatEvent[] | undefined;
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
  /** Cursor of the newest image account change seen; a change reloads. */
  readonly imagesRevision: bigint;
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
  readonly theme: ThemeChoice;
  readonly onChooseTheme: (theme: ThemeChoice) => void;
  readonly nodesEngine: NodesEngine;
  readonly deviceProps: ComponentProps<typeof DevicesList>;
  /** The engine's chat tree, for the chats put away; undefined until loaded. */
  readonly tree: ChatTree | undefined;
  readonly changeTree: ((change: TreeChange) => Promise<number>) | undefined;
  readonly searchMessages?: Engine["searchMessages"];
  /** Whether the engine is reachable, so a chat can be brought back. */
  readonly online: boolean;
}) {
  const t = useT();
  const shortcuts = useShortcuts();
  const keyboard = useHasKeyboard();
  const mobile = useContext(MobileNavigation);
  const phone = usePhoneLayout();
  const renderPane = useContext(SettingsPane);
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
  // Keep the search target under an open server or app. Back to its list
  // should restore focus to the opener, not repeat the search jump.
  const [integrationsItem, setIntegrationsItem] = useState<string | null>(null);
  const place = useMemo(
    () => (route === null ? undefined : parsePlace(route, integrationsItem)),
    [route, integrationsItem],
  );
  const item = place?.section === "integrations" ? place.item : null;
  if (item !== integrationsItem) {
    setIntegrationsItem(item);
  }
  // Keep a direct link while the directory loads, but never offer management
  // to a member or keep it open after an admin loses access.
  const admin = canAdminister(people);
  const management =
    place?.section === MEMBERS_ID || place?.section === FEDERATION_ID;
  const waiting = management && people === null;
  const denied = management && !waiting && !admin;
  useEffect(() => {
    if (denied && currentRoute().settings === route) {
      navigate("settings", LIST, "replace");
    }
  }, [denied, route]);
  const open = place !== undefined && engineKey !== "";
  // Keep this opening's stores and route while another profile is open.
  const profiles = useContext(ProfileContext);
  const { open: openBotMenu, menu: botMenu } = useBotMenu();
  const visible =
    open && !denied && (profiles === null || profiles.active === null);
  const triggerRef = useRef<HTMLButtonElement>(null);
  const openerRef = useRef<HTMLElement | null>(null);
  const rememberOpener = () => {
    openerRef.current =
      document.activeElement instanceof HTMLElement
        ? document.activeElement
        : null;
  };
  useEffect(() => {
    if (!visible) return;
    const trigger = triggerRef.current;
    // The portal reports visibility before the host unparks this surface.
    const frame = window.requestAnimationFrame(() => {
      const body = document.querySelector<HTMLElement>(
        '[data-slot="settings-body"]',
      );
      if (body === null) return;
      // A jump may have tried to focus while the host was still parked.
      // Repeat its focus after unpark, rather than replacing it with the title.
      const highlighted = body.querySelector<HTMLElement>(
        "[data-settings-highlight]",
      );
      if (
        highlighted === null &&
        document.activeElement !== body &&
        body.contains(document.activeElement)
      ) {
        return;
      }
      const target =
        highlighted?.querySelector<HTMLElement>(
          'button:not(:disabled):not([data-settings-link]), input:not(:disabled), select:not(:disabled), textarea:not(:disabled), [href]:not([data-settings-link]), [tabindex]:not([tabindex="-1"])',
        ) ??
        highlighted ??
        (body.dataset["settingsStart"] === "page"
          ? // The last one: on phones a bot's page lies over the list of bots.
            [
              ...body.querySelectorAll<HTMLElement>(
                '[data-slot="settings-page-title"]',
              ),
            ].at(-1)
          : phone
            ? body
            : body.querySelector<HTMLElement>('input[type="search"]'));
      (target ?? body).focus({ preventScroll: true });
    });
    return () => {
      window.cancelAnimationFrame(frame);
      // Unpark the chat first, without stealing a shortcut's destination
      // or focus from a profile temporarily covering Settings.
      window.requestAnimationFrame(() => {
        if (currentRoute().settings !== null) return;
        const active = document.activeElement;
        if (
          active instanceof HTMLElement &&
          active !== document.body &&
          active.isConnected
        ) {
          return;
        }
        const opener = openerRef.current;
        const target = opener?.isConnected === true ? opener : trigger;
        target?.focus({ preventScroll: true });
      });
    };
  }, [visible, phone, waiting]);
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
  const pendingLabel =
    pending === 0 ? null : t("settings.pendingNodes", { count: pending });
  const showPending = () => {
    if (!open) rememberOpener();
    navigate("settings", NODES_ID);
  };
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
          rememberOpener();
          navigate("settings", LIST);
        }
      : null,
  );
  useWorkspaceShortcut(
    "shortcuts",
    route === null && keyboard
      ? () => {
          rememberOpener();
          navigate("settings", SHORTCUTS_ID);
        }
      : null,
  );
  useLocalAction("open_settings", ({ page, id, view }) => {
    const target = [page ?? LIST, id, view]
      .filter((step) => step !== undefined)
      .join("/");
    const found = parsePlace(target);
    if (found === undefined) {
      throw new Error(t("settings.noSuchPage"));
    }
    const about = found?.subpage ?? null;
    if (about !== null && !bots.some((bot) => bot.id === about)) {
      throw new Error(t("settings.noSuchBot"));
    }
    if (!open) rememberOpener();
    navigate("settings", target);
  });
  useLocalAction("close_settings", () => {
    navigate("settings", null);
  });

  const botEntries = useMemo(() => {
    if (!open) return NO_BOT_ENTRIES;
    const labels = botLabels(bots);
    return bots.map((bot) => ({
      id: bot.id,
      title: labels.get(bot.id) ?? bot.name,
      icon: <BotAvatar name={bot.name} botId={bot.id} size="sm" />,
    }));
  }, [bots, open]);

  // The roster can change before the delete reply, or on another device.
  // A stale link must never put a different bot under the same controls.
  const pageBot = place?.section === BOT_SETTINGS ? place.subpage : null;
  const activeBot =
    pageBot === null ? undefined : botEntries.find(({ id }) => id === pageBot);
  const botGone = open && !loading && pageBot !== null && !activeBot;
  useEffect(() => {
    if (botGone) leaveBotPage(route);
  }, [botGone, route]);

  const sections = useMemo<readonly SettingsShellSection[]>(
    () =>
      settingsPages(keyboard)
        .filter((page) => page.group !== ADMINISTRATION || admin)
        .map((page) => ({
          ...page,
          title: t(page.title),
          group: page.group === null ? "" : t(page.group),
          items: namedItems(page.items, t),
        }))
        .map((page) =>
          page.id === "devices" && count > 0
            ? { ...page, count }
            : page.id === NODES_ID && nodeCount > 0
              ? { ...page, count: nodeCount }
              : page.id === BOT_SETTINGS
                ? {
                    ...page,
                    items:
                      botEntries.length === 0 ? [] : namedItems(BOT_ITEMS, t),
                    subpages: {
                      all: t("ui.settings.allBots"),
                      preferredId: botId,
                      loading,
                      entries: botEntries,
                    },
                  }
                : page,
        ),
    [admin, botEntries, botId, count, keyboard, loading, nodeCount, t],
  );

  const pageFor = (id: string, subpageId?: number) => {
    switch (id) {
      case GENERAL:
      case "ai-accounts": {
        const ai = (
          <AiSection
            page={id === GENERAL ? HELPER_ID : id}
            settings={aiSettings}
            bots={bots}
            revision={aiRevision}
            approvalsRevision={approvalsRevision}
            permissionsRevision={permissionsRevision}
            askingRevision={askingRevision}
            learningRevision={learningRevision}
            imagesRevision={imagesRevision}
            botId={botId}
            onAccountsChanged={onAccountsChanged}
          />
        );
        if (id === "ai-accounts") return ai;
        return (
          <GeneralPage
            theme={theme}
            onChooseTheme={onChooseTheme}
            telemetry={telemetry}
            events={events}
            online={online}
            engineKey={engineKey}
          >
            {ai}
          </GeneralPage>
        );
      }
      case NOTIFICATIONS:
        return (
          <NotificationsPage
            notifications={notifications}
            engineKey={engineKey}
            online={online}
            events={events}
          />
        );
      case SHORTCUTS_ID:
        return <ShortcutsPage />;
      case BOT_SETTINGS: {
        if (subpageId === undefined) {
          return (
            <BotListPage
              key={engineKey}
              bots={bots}
              loading={loading}
              active={place?.section === id && place.subpage === null}
              settings={aiSettings}
              revision={aiRevision}
              channelStore={channelStore}
              channelsRevision={channelsRevision}
              onMenu={openBotMenu}
            />
          );
        }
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
            imagesRevision={imagesRevision}
            botId={subpageId}
            onAccountsChanged={onAccountsChanged}
            browserProxy={
              // A typed password goes when the page is left.
              activeBot?.id !== subpageId ? null : (
                <BotBrowserProxy
                  key={subpageId}
                  engineKey={engineKey}
                  botId={subpageId}
                />
              )
            }
            deletion={
              activeBot?.id !== subpageId ? null : (
                <DeleteBot
                  key={route}
                  engineKey={engineKey}
                  botId={activeBot.id}
                  label={activeBot.title}
                  online={online}
                  onDeleted={() => {
                    leaveBotPage(route);
                  }}
                />
              )
            }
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
          </AiSection>
        );
      }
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
      case LINKS_ID:
      case MEMBERS_ID:
      case FEDERATION_ID:
        // A phone may keep the last page mounted behind its list. Discard
        // any pairing link, invitation or policy draft when leaving.
        if (place?.section !== id) return null;
        if (id === "devices") {
          return (
            <DevicesPage
              key={
                people?.accounts.me.suspended ? null : people?.accounts.me.id
              }
              engineKey={engineKey}
              api={people}
              online={online}
              deviceProps={deviceProps}
              nodesEngine={nodesEngine}
              bots={bots}
            />
          );
        }
        if (id === LINKS_ID) {
          return (
            <LinksPage
              key={engineKey}
              engineKey={engineKey}
              online={online}
              accounts={people?.accounts}
            />
          );
        }
        if (people === null) {
          return (
            <SettingsPage
              title={t("settings.title")}
              description={t("settings.checkingAccess")}
            >
              {peopleNotice}
            </SettingsPage>
          );
        }
        if (!admin) return null;
        return id === MEMBERS_ID ? (
          <MembersPage
            engineKey={engineKey}
            api={people}
            online={online}
            notice={peopleNotice}
          />
        ) : (
          <FederationPage key={engineKey} engineKey={engineKey} />
        );
      case "vault":
        // The phone list can hide a mounted page. Never keep a Vault
        // catalog or replacement values open behind it.
        if (place?.section !== id) return null;
        return (
          <VaultPage
            key={engineKey}
            engineKey={engineKey}
            bots={bots}
            nodes={nodesEngine.nodes}
          />
        );
      case SCHEDULES_ID:
        // A page left on a phone would go on reading behind the list.
        if (place?.section !== id) return null;
        return (
          <SchedulesPage
            key={engineKey}
            engineKey={engineKey}
            online={online}
            events={events}
            bots={bots}
            tree={tree}
            botId={botId}
          />
        );
      case SKILLS_ID:
        // As with the schedules.
        if (place?.section !== id) return null;
        return (
          <SkillsPage
            key={engineKey}
            engineKey={engineKey}
            online={online}
            events={events}
            bots={bots}
            botId={botId}
          />
        );
      case USAGE_ID:
        // As with the schedules.
        if (place?.section !== id) return null;
        return (
          <UsagePage
            key={engineKey}
            engineKey={engineKey}
            online={online}
            events={events}
            bots={bots}
          />
        );
      case "integrations":
        return (
          <SettingsPage title={t("settings.page.integrations")} inOrder>
            <IntegrationsPage
              engineKey={engineKey}
              bots={bots}
              revision={integrationsRevision}
              botId={botId}
            >
              <McpPage
                engineKey={engineKey}
                nodes={nodesEngine.nodes}
                online={nodesEngine.status === "online"}
                bots={bots}
                revision={mcpRevision}
                botId={botId}
              />
            </IntegrationsPage>
          </SettingsPage>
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
            engineKey={engineKey}
            bots={bots}
            tree={tree}
            changeTree={changeTree}
            online={online}
          />
        );
      case HIDDEN_ID:
        return (
          <HiddenPage
            key={engineKey}
            engineKey={engineKey}
            bots={bots}
            events={events}
            tree={tree}
            changeTree={changeTree}
            searchMessages={searchMessages}
            online={online}
          />
        );
      default:
        return null;
    }
  };

  return (
    <>
      {mobile ? (
        <NavigationButton
          ref={triggerRef}
          icon={Settings}
          label={t("settings.title")}
          current={open}
          aria-keyshortcuts={shortcuts.aria("settings")}
          description={pendingLabel}
          indicator={pending}
          onClick={() => {
            if (!open) {
              rememberOpener();
              navigate("settings", LIST);
            }
          }}
        />
      ) : (
        <Tooltip
          label={t("settings.title")}
          shortcut={shortcuts.label("settings")}
          align="start"
        >
          {(trigger) => (
            <Button
              {...trigger}
              ref={triggerRef}
              variant="ghost"
              size="icon"
              aria-keyshortcuts={shortcuts.aria("settings")}
              onClick={() => {
                if (!open) {
                  rememberOpener();
                  navigate("settings", LIST);
                }
              }}
            >
              <Settings aria-hidden="true" className="size-4" />
            </Button>
          )}
        </Tooltip>
      )}
      {mobile || pendingLabel === null ? null : (
        <Tooltip label={pendingLabel} align="start">
          {(trigger) => (
            <Button
              {...trigger}
              variant="ghost"
              size="icon"
              onClick={showPending}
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
      {renderPane(
        visible && waiting ? (
          <div
            aria-busy="true"
            data-slot="settings-body"
            data-settings-start="page"
            tabIndex={-1}
            className="
              flex min-h-0 flex-1 flex-col overflow-y-auto overscroll-contain
              bg-background
            "
            onKeyDown={(event) => {
              if (
                event.key === "Escape" &&
                !event.defaultPrevented &&
                event.target instanceof Node &&
                event.currentTarget.contains(event.target)
              ) {
                event.preventDefault();
                navigate("settings", null);
              }
            }}
          >
            <div className="flex justify-end p-4">
              <Button
                variant="ghost"
                size="icon"
                aria-label={t("common.close")}
                onClick={() => {
                  navigate("settings", null);
                }}
              >
                <X aria-hidden="true" className="size-4" />
              </Button>
            </div>
            <CheckingAccessPage notice={peopleNotice} />
          </div>
        ) : visible ? (
          <SettingsShell
            inline={mobile}
            onExit={() => {
              navigate("settings", null);
            }}
            sections={sections}
            listHeader={
              mobile && pendingLabel !== null ? (
                <Button
                  variant="ghost"
                  onClick={showPending}
                  className="
                    w-full justify-start gap-3 rounded-xl bg-warning/10 px-3
                    py-3 text-base text-warning
                    hover:text-warning
                    active:text-warning
                  "
                >
                  <Monitor aria-hidden="true" className="size-4" />
                  {pendingLabel}
                </Button>
              ) : null
            }
            listFooter={
              <>
                {disconnect}
                {botMenu}
              </>
            }
            place={place}
            onPlaceChange={showPlace}
          >
            {pageFor}
          </SettingsShell>
        ) : null,
        visible,
      )}
    </>
  );
}

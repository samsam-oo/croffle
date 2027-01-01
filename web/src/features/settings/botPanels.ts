/**
 * The parts of a bot's settings page that have an address of their own, such
 * as `/settings/bot-settings/7/approvals`.
 */
import type { PlainKey } from "../../i18n";

/** The DOM IDs Settings search and these addresses jump to. */
export const MODEL_ORDER_ID = "order";
export const IMAGES_ID = "images";
export const APPROVALS_ID = "approvals";
export const PERMISSIONS_ID = "permissions";
export const ASKING_ID = "asking";
/** Not in the page itself: a page over it has all the answers. */
export const ANSWERS_ID = "remembered-answers";
export const LEARNING_ID = "learning";
export const BROWSER_PROXY_ID = "browser-proxy";
export const DELETE_BOT_ID = "delete-bot";
export const CHANNEL_PERMISSIONS_ID = "channel-permissions";
export const CONNECTED_APPS_ID = "connected-apps";
export const APP_INBOX_ID = "app-inbox";

/**
 * The DOM ID of each part by its name in the address, which may be any text.
 */
export const BOT_PANELS: ReadonlyMap<string, string> = new Map([
  ["model-order", MODEL_ORDER_ID],
  ["images", IMAGES_ID],
  ["approvals", APPROVALS_ID],
  ["permissions", PERMISSIONS_ID],
  ["asking", ASKING_ID],
  ["answers", ANSWERS_ID],
  ["learning", LEARNING_ID],
  ["browser-proxy", BROWSER_PROXY_ID],
  ["delete-bot", DELETE_BOT_ID],
  ["channels", CHANNEL_PERMISSIONS_ID],
  ["connected-apps", CONNECTED_APPS_ID],
  ["app-inbox", APP_INBOX_ID],
]);

/** The tabs of a bot's settings page, each showing some of its parts. */
export type BotTab = "general" | "access" | "channels" | "apps";

/**
 * The tabs in order, each with the DOM ID of the part that stands for it in
 * the address; the page's own address opens the first.
 */
export const BOT_TABS: readonly {
  readonly id: BotTab;
  readonly title: PlainKey;
  readonly item: string | null;
}[] = [
  { id: "general", title: "settings.page.general", item: null },
  { id: "access", title: "settings.bot.access", item: APPROVALS_ID },
  {
    id: "channels",
    title: "settings.page.channels",
    item: CHANNEL_PERMISSIONS_ID,
  },
  { id: "apps", title: "settings.item.apps", item: CONNECTED_APPS_ID },
];

/** The tab that shows the part with the DOM ID `itemId`, if any is named. */
export function botTabOf(itemId: string | undefined): BotTab {
  switch (itemId) {
    case APPROVALS_ID:
    case PERMISSIONS_ID:
      return "access";
    case CHANNEL_PERMISSIONS_ID:
      return "channels";
    case CONNECTED_APPS_ID:
    case APP_INBOX_ID:
      return "apps";
    default:
      return "general";
  }
}

/**
 * The `settings` route of the part with the DOM ID `itemId` on the page of
 * the bot `botId`, or null when no part has that ID.
 */
export function botPanelRoute(botId: number, itemId: string): string | null {
  for (const [name, id] of BOT_PANELS) {
    if (id === itemId) {
      return `bot-settings/${String(botId)}/${name}`;
    }
  }
  return null;
}

/**
 * The link to that part, for `SettingsSection`. In development it stays in
 * the design preview; any other fragment is left out.
 */
export function botPanelHref(
  botId: number,
  itemId: string,
): string | undefined {
  const route = botPanelRoute(botId, itemId);
  if (route === null) {
    return undefined;
  }
  const preview =
    import.meta.env.DEV && window.location.hash === "#design-preview-app";
  return `/settings/${route}${preview ? "#design-preview-app" : ""}`;
}

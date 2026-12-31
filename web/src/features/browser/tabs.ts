/** How the tabs of a bot's browser are called and told apart. */
import { t } from "../../i18n";
import type { BrowserTab } from "./session";

/** The address of an empty tab, and of a popup its opener writes into. */
export const BLANK_URL = "about:blank";

/** An address as it is shown while nobody edits it. */
interface ShortAddress {
  readonly text: string;
  /** Null for anything but a web page. */
  readonly secure: boolean | null;
}

/**
 * `url` without what every address has: the scheme, which `secure` stands
 * for, a leading `www.`, and the slash of a site's first page.
 */
export function shortAddress(url: string): ShortAddress {
  const [, scheme, rest] = /^(https?):\/\/(?:www\.)?(.+)$/i.exec(url) ?? [];
  if (scheme === undefined || rest === undefined) {
    return { text: url, secure: null };
  }
  return {
    text: rest.replace(/^([^/?#]+)\/$/, "$1"),
    secure: scheme.toLowerCase() === "https",
  };
}

/** The site in `url`, which may have been cut short; "" for no web page. */
function siteOf(url: string | null): string {
  const { text, secure } = shortAddress(url ?? "");
  return secure === null ? "" : (/^[^/?#]*/.exec(text)?.[0] ?? "");
}

export function isBlankTab({ title, url }: BrowserTab): boolean {
  return title === BLANK_URL || (title === "" && url === BLANK_URL);
}

export function tabName(tab: BrowserTab): string {
  if (isBlankTab(tab)) {
    return t("browser.newTab");
  }
  const name = tab.title.trim() || siteOf(tab.url);
  return name === "" ? t("browser.tab", { number: tab.index + 1 }) : name;
}

/** What `tab` is called along with the `chat` that has it and what goes on. */
export function tabLabel(tab: BrowserTab, chat: string): string {
  const label = `${tabName(tab)}, ${chat}`;
  return tab.busy ? `${label}, ${t("browser.working")}` : label;
}

/** The first letter or digit of what `tab` is called; "" for an empty tab. */
export function tabLetter(tab: BrowserTab): string {
  const name = tab.title.trim() || siteOf(tab.url);
  return isBlankTab(tab)
    ? ""
    : (/[\p{L}\p{N}]/u.exec(name)?.[0].toUpperCase() ?? "");
}

/** One of `count` looks for `tab`, the same for every page of a site. */
export function tabLook(tab: BrowserTab, count: number): number {
  let hash = 0;
  for (const char of siteOf(tab.url) || tab.title) {
    hash = (hash * 31 + (char.codePointAt(0) ?? 0)) >>> 0;
  }
  return hash % count;
}

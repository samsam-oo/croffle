/**
 * What a Settings page has open, kept in the address below the page's own,
 * such as `/settings/channels/<ID>/access`: an entry by its ID, or `new` for
 * the form that adds one, and the tab or panel of it. Anything not saved, and
 * a confirmation that waits, stays out of it.
 */
import { useCallback, useLayoutEffect, useRef, useState } from "react";

import { releaseStays, stepWithin, useDialogLeaving, useHeld } from "../../ui";
import {
  currentRoute,
  isTemporaryPage,
  navigate,
  parseRouteId,
  rememberEntry,
  stepBack,
  useRouteParam,
} from "../shell/navigation";
import { useWide } from "../shell/useWide";

/** The ID that stands for the form adding an entry. */
const NEW = "new";

/** What the addresses below one section may name. */
interface DetailShape {
  readonly isId: (id: string) => boolean;
  readonly views: readonly string[];
  /** The view of an entry whose address names none. */
  readonly defaultView?: string;
  /** The views of the form adding an entry; absent without such a form. */
  readonly newViews?: readonly string[];
}

const isNumber = (id: string) => parseRouteId(id) !== null;
const isHex = (id: string) => /^[0-9a-f]{32}$/.test(id);

/**
 * By section ID, which comes from the address and so may be any text. The
 * engine serves the same addresses; see `web.rs`.
 */
const SHAPES: ReadonlyMap<string, DetailShape> = new Map<string, DetailShape>([
  [
    "channels",
    {
      isId: isHex,
      views: ["answers", "access", "bots", "setup", "events"],
      newViews: ["discord", "slack", "incoming", "outgoing"],
    },
  ],
  ["nodes", { isId: isNumber, views: ["scopes"] }],
  ["devices", { isId: isNumber, views: [] }],
  ["ai-accounts", { isId: isNumber, views: ["edit"], newViews: [] }],
  ["schedules", { isId: isNumber, views: ["edit"], newViews: [] }],
  ["skills", { isId: isNumber, views: [], newViews: [] }],
  [
    "mcp",
    {
      isId: isHex,
      views: ["access", "signin", "edit"],
      defaultView: "access",
      newViews: [],
    },
  ],
  [
    "integrations",
    {
      isId: (id) => /^app_[0-9a-f]{32}$/.test(id),
      views: ["access", "edit"],
      defaultView: "access",
    },
  ],
]);

/**
 * What a `settings` route such as `mcp/new` names below its section, or null
 * when it names nothing there or is malformed.
 */
export function parseSettingsDetail(route: string): {
  readonly section: string;
  readonly id: string;
  readonly view: string | null;
} | null {
  const [section = "", id, view, ...rest] = route.split("/");
  const shape = SHAPES.get(section);
  if (shape === undefined || id === undefined || rest.length > 0) {
    return null;
  }
  const adding = id === NEW;
  const views = adding
    ? shape.newViews
    : shape.isId(id)
      ? shape.views
      : undefined;
  if (views === undefined || (view !== undefined && !views.includes(view))) {
    return null;
  }
  return {
    section,
    id,
    view: view ?? (adding ? null : (shape.defaultView ?? null)),
  };
}

/** MCP keeps its own detail addresses but shares the Integrations page. */
export function settingsDetailPage(section: string): string {
  return section === "mcp" ? "integrations" : section;
}

/** The bot of `schedules/bots/<bot ID>`, the list of its schedules only. */
export function parseSchedulesBot(route: string): number | null {
  const [section, bots, id = null, ...rest] = route.split("/");
  return section === "schedules" && bots === "bots" && rest.length === 0
    ? parseRouteId(id)
    : null;
}

/** A list may be open at a search result or at its former page address. */
function isSheetList(section: string, route: string | null): boolean {
  const page = settingsDetailPage(section);
  return (
    route === page ||
    route?.startsWith(`${page}/items/`) === true ||
    (route !== null &&
      page === "schedules" &&
      parseSchedulesBot(route) !== null) ||
    (page === "integrations" && (route === "mcp" || route === "mcp/items/mcp"))
  );
}

export interface SettingsDetail {
  /** The entry open, `new` for the form adding one, or null for neither. */
  readonly id: string | null;
  /** The tab or panel of it, or null when the address names none. */
  readonly view: string | null;
  /**
   * Opens an entry, or the section's own page with null: `push` for what the
   * user opens, `replace` when an entry turned out to be gone. It acts only
   * while the address is still the one it was rendered with, so work that
   * ends late never takes the user away from where they went since.
   */
  readonly show: (
    id: string | null,
    view?: string | null,
    mode?: "push" | "replace",
  ) => void;
}

/** The settings page open. One in a window on its way out keeps the last. */
function useSettingsRoute(): string | null {
  return useHeld(useRouteParam("settings"), useDialogLeaving());
}

/** What the address opens on the page of `section`, also after Back. */
export function useSettingsDetail(section: string): SettingsDetail {
  const route = useSettingsRoute();
  const parsed = route === null ? null : parseSettingsDetail(route);
  const detail = parsed?.section === section ? parsed : null;
  const show = useCallback<SettingsDetail["show"]>(
    (id, view = null, mode = "push") => {
      if (currentRoute().settings !== route) {
        return;
      }
      let value = section;
      if (id !== null) {
        value += view === null ? `/${id}` : `/${id}/${view}`;
      }
      stepWithin(() => {
        navigate("settings", value, mode);
      });
    },
    [section, route],
  );
  return { id: detail?.id ?? null, view: detail?.view ?? null, show };
}

/** The bot whose schedules the list shows, also behind an open one. */
export function useSchedulesBot(): number | null {
  const route = useSettingsRoute() ?? "";
  return useHeld(
    parseSchedulesBot(route),
    parseSettingsDetail(route)?.section === "schedules",
  );
}

/** What a history entry holds here, beside what `navigation.ts` keeps. */
interface MarkedState {
  /**
   * Set on a detail opened from its section's list: the page's mount and the
   * address, since `navigate` copies the state to the next page. On phones
   * the caller is the preceding browser entry; a temporary page keeps it
   * locally instead.
   */
  readonly openedFromList?: unknown;
}

function markOf(mount: string): string {
  return `${mount} ${currentRoute().settings ?? ""}`;
}

function isMarked(mount: string): boolean {
  const state = window.history.state as MarkedState | null;
  return state?.openedFromList === markOf(mount);
}

/** Marks the current entry for the page `mount`, or takes its mark with null. */
function markEntry(mount: string | null): void {
  const state = window.history.state as MarkedState | null;
  const openedFromList = mount === null ? undefined : markOf(mount);
  if (state?.openedFromList !== openedFromList) {
    window.history.replaceState({ ...state, openedFromList }, "");
    rememberEntry();
  }
}

export interface SettingsSheet extends SettingsDetail {
  /**
   * Closes what is open: a temporary page restores its list locally; a phone
   * page goes back once if its list opened it. Otherwise the list replaces
   * it, as after a link or reload. Like `show` it acts only while the address is still the
   * one it was rendered with, and only once. The step back ends later; `after`
   * runs once nothing is left to wait for, also when there was nothing to do.
   */
  readonly close: (after?: () => void) => void;
}

/** `useSettingsDetail` for a page that opens its details as pages over it. */
export function useSettingsSheet(section: string): SettingsSheet {
  const wide = useWide();
  const route = useSettingsRoute();
  const { id, view, show: showDetail } = useSettingsDetail(section);
  /** Tells this mount from others, also from one before a reload. */
  const [mount] = useState(() =>
    crypto.getRandomValues(new Uint32Array(4)).join("-"),
  );
  /** What waits for the step back that is under way, or null without one. */
  const leaving = useRef<(() => void) | null>(null);
  const caller = useRef<string | null>(null);

  useLayoutEffect(() => {
    const after = leaving.current;
    leaving.current = null;
    // Remove a copied mark, but never the other sheet's on a shared page.
    const mark = (window.history.state as MarkedState | null)?.openedFromList;
    if (
      typeof mark === "string" &&
      mark.startsWith(`${mount} `) &&
      mark !== markOf(mount)
    ) {
      markEntry(null);
    }
    after?.();
  }, [mount, route]);

  const show = useCallback<SettingsDetail["show"]>(
    (nextId, nextView = null, mode = "push") => {
      const from = currentRoute().settings;
      // An entry added now would be the one the step back leaves.
      if (leaving.current !== null || from !== route) {
        return;
      }
      const fromList =
        mode === "push" ? isSheetList(section, from) : isMarked(mount);
      showDetail(nextId, nextView, mode);
      if (currentRoute().settings !== from) {
        if (isSheetList(section, from) && nextId !== null)
          caller.current = from;
        markEntry(fromList && nextId !== null ? mount : null);
      }
    },
    [mount, route, section, showDetail],
  );

  const close = useCallback<SettingsSheet["close"]>(
    (after) => {
      const temporary = wide || isTemporaryPage();
      if (
        temporary &&
        currentRoute().settings === route &&
        isMarked(mount) &&
        caller.current !== null
      ) {
        navigate("settings", caller.current, "replace");
        caller.current = null;
        after?.();
        return;
      }
      if (
        !temporary &&
        leaving.current === null &&
        currentRoute().settings === route &&
        isMarked(mount)
      ) {
        leaving.current = after ?? (() => undefined);
        releaseStays();
        stepBack();
        return;
      }
      show(null, null, "replace");
      after?.();
    },
    [mount, route, show, wide],
  );

  return { id, view, show, close };
}

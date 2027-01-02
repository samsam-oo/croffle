import {
  ChevronLeftIcon,
  ChevronRightIcon,
  SearchIcon,
  XIcon,
  type LucideIcon,
} from "lucide-react";
import {
  Fragment,
  useCallback,
  useEffect,
  useEffectEvent,
  useId,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  useSyncExternalStore,
  type KeyboardEvent,
  type ReactNode,
  type RefObject,
} from "react";
import { flushSync } from "react-dom";

import { t } from "../i18n";
import { Button } from "./button";
import { cn } from "./cn";
import { Input } from "./input";
import { focusQuietly } from "./landing";
import { leaveThen } from "./leave";
import {
  browserMoved,
  clearSlide,
  paneSlide,
  startSlide,
  useParked,
} from "./paneSlide";
import { SettingsPagesContext } from "./settings-pages";
import { SettingsJumpContext, type SettingsTarget } from "./settings-target";
import { matchesShortcut, useShortcuts } from "./shortcuts";
import { useEdgeBack } from "./useEdgeBack";
import { useSettingsPages } from "./useSettingsPages";

/** A setting Settings search can find; `id` is the DOM id of its element. */
export interface SettingsShellItem {
  readonly id: string;
  readonly title: string;
  /** Extra search words, separated by spaces. Never secrets. */
  readonly keywords?: string | undefined;
}

/** One page of a section with pages of its own, such as one bot. */
export interface SettingsShellSubpage {
  readonly id: number;
  readonly title: string;
  /** A small picture before the title, such as an avatar. */
  readonly icon?: ReactNode;
}

/**
 * A section with one page per thing, such as one per bot. The section's own
 * page lists them; each opens over it and leads back to it.
 */
export interface SettingsShellSubpages {
  /** Names the way back to the list, such as "All bots". */
  readonly all: string;
  /** The page a setting result opens; the first when absent or missing. */
  readonly preferredId?: number | undefined;
  /**
   * Whether `entries` are still to come: until then a page not in the list is
   * loading, not missing.
   */
  readonly loading?: boolean | undefined;
  readonly entries: readonly SettingsShellSubpage[];
}

/**
 * A page of Settings: a section, or one of the pages it has of its own, and
 * the setting on it to show.
 */
export interface SettingsShellPlace {
  readonly section: string;
  readonly subpage: number | null;
  /** The DOM id of a setting to scroll to and highlight, or null. */
  readonly item: string | null;
}

/**
 * Shows another place, or the list with null: `push` when the user went
 * there, `replace` when it only names the page already shown. The user may
 * also choose the place already shown, which returns its page to the start.
 */
type PlaceChange = (
  place: SettingsShellPlace | null,
  mode: "push" | "replace",
) => void;

/** One page of Settings, listed under its group in the rail. */
export interface SettingsShellSection {
  readonly id: string;
  readonly title: string;
  readonly group: string;
  readonly icon: LucideIcon;
  /** A small count beside the title, such as the number of accounts. */
  readonly count?: number | undefined;
  /** Describes the page without changing the button's accessible name. */
  readonly status?: ReactNode;
  readonly items: readonly SettingsShellItem[];
  readonly subpages?: SettingsShellSubpages | undefined;
}

/**
 * A rail entry: a section, one of its pages, or a search result pointing
 * into a section.
 */
interface Entry {
  readonly key: string;
  readonly section: SettingsShellSection;
  readonly item: SettingsShellItem | null;
  /** The ID of the section's page it opens, if any. */
  readonly subpage: number | null;
  readonly icon?: ReactNode;
  readonly title: string;
  readonly crumb: string;
}

/**
 * Where focus goes once the next render has committed: the page, the
 * search, a rail entry by key, either back from a page on a phone (the
 * rail stays scrolled where it was) or revealed by a search, or what opened
 * the page `subpage` in its section's list (`data-settings-subpage`).
 */
type FocusRequest =
  | "page"
  | "search"
  | { readonly entry: string; readonly back: boolean }
  | { readonly subpage: number };

/** What the window shows for the place it was last given. */
interface View {
  readonly place: SettingsShellPlace | null;
  /** The page of `place`; while that is the list, the page shown before. */
  readonly page: SettingsShellPlace;
  /** The rail entry last opened, to return focus to and mark in results. */
  readonly entryKey: string | null;
  /** A fresh object per jump, so opening the same result again re-runs it. */
  readonly target: SettingsTarget | null;
  /** Whether another page came from outside, such as with Back or Forward. */
  readonly moved: boolean;
  /** Whether a finger moved the page off the list, so nothing slides. */
  readonly swiped?: boolean;
}

/** The split layout starts at the `md` breakpoint. */
const WIDE = "(min-width: 48rem)";
const REDUCED_MOTION = "(prefers-reduced-motion: reduce)";
/** How long the highlight stays; matches the animation in tokens.css. */
const HIGHLIGHT_MS = 1600;
/**
 * How long a jump waits for a setting to show, and again for as long as the
 * page says it is still loading (`aria-busy`).
 */
const TARGET_WAIT_MS = 10_000;
/** What a jump focuses; a link to the setting itself is not its control. */
const FOCUSABLE =
  'button:not(:disabled), [href]:not([data-settings-link]), input:not(:disabled), textarea:not(:disabled), [tabindex]:not([tabindex="-1"])';

/** Every rail button; each adds its gap, text size, and padding. */
const ENTRY = `
  flex min-h-8 w-full cursor-pointer items-center rounded-lg px-3 text-left
  text-foreground transition-colors duration-100 ease-standard select-none
  focus-visible:outline-2 focus-visible:outline-offset-2
  focus-visible:outline-ring
  max-md:rounded-none max-md:px-4
  pointer-coarse:min-h-11
`;
const SELECTED = "bg-selected font-semibold";
const IDLE = `
  font-medium
  hover:bg-muted
  active:bg-secondary
`;

function mediaMatches(query: string, fallback: boolean): boolean {
  return "matchMedia" in window ? window.matchMedia(query).matches : fallback;
}

function subscribeWide(onChange: () => void): () => void {
  if (!("matchMedia" in window)) {
    return () => undefined;
  }
  const list = window.matchMedia(WIDE);
  list.addEventListener("change", onChange);
  return () => {
    list.removeEventListener("change", onChange);
  };
}

/** Whether the split layout shows; without matchMedia, assume a desktop. */
function useWide(): boolean {
  return useSyncExternalStore(
    subscribeWide,
    () => mediaMatches(WIDE, true),
    () => true,
  );
}

/** Whether Settings and what it opens use their phone layout, below `md`. */
export function usePhoneLayout(): boolean {
  return !useWide();
}

/** Whether both are the same page, whatever setting they show on it. */
function samePage(
  a: SettingsShellPlace | null,
  b: SettingsShellPlace | null,
): boolean {
  return a?.section === b?.section && a?.subpage === b?.subpage;
}

function samePlace(
  a: SettingsShellPlace | null,
  b: SettingsShellPlace | null,
): boolean {
  return samePage(a, b) && a?.item === b?.item;
}

/** The key of the rail entry that opens the page of `place`. */
function pageKey({
  section,
  subpage,
}: Pick<SettingsShellPlace, "section" | "subpage">): string {
  return subpage === null ? section : `${section}#${String(subpage)}`;
}

/** The key of the entry that opens `place`: a search result or a page's. */
function placeKey(place: SettingsShellPlace): string {
  return place.item === null
    ? pageKey(place)
    : `${place.section}/${place.item}`;
}

/** A new jump to the setting `place` shows, if it shows one. */
function targetOf(place: SettingsShellPlace | null): SettingsTarget | null {
  return place === null || place.item === null ? null : { id: place.item };
}

function sectionEntry(section: SettingsShellSection): Entry {
  return {
    key: section.id,
    section,
    item: null,
    subpage: null,
    title: section.title,
    crumb: section.group === section.title ? "" : section.group,
  };
}

function subpageEntry(
  section: SettingsShellSection,
  subpage: SettingsShellSubpage,
): Entry {
  return {
    key: pageKey({ section: section.id, subpage: subpage.id }),
    section,
    item: null,
    subpage: subpage.id,
    icon: subpage.icon,
    title: subpage.title,
    crumb: section.title,
  };
}

/** The page a setting opens on: the preferred one if it exists, else the first. */
function preferred(subpages: SettingsShellSubpages): number | null {
  const { entries, preferredId } = subpages;
  return (
    (entries.find(({ id }) => id === preferredId) ?? entries[0])?.id ?? null
  );
}

/**
 * Every word must match the title, keywords, section, or group. At least
 * one must match the setting or page itself, so a section name alone
 * doesn't list everything in it.
 */
function search(
  sections: readonly SettingsShellSection[],
  query: string,
): Entry[] {
  const words = query.toLocaleLowerCase().split(/\s+/u);
  const name = words.join(" ");
  const results: Entry[] = [];
  let exactPages = 0;
  let exactTitles = 0;
  const add = (entry: Entry) => {
    if (entry.title.toLocaleLowerCase().replace(/\s+/gu, " ") === name) {
      results.splice(exactPages + exactTitles, 0, entry);
      exactTitles += 1;
    } else {
      results.push(entry);
    }
  };
  for (const section of sections) {
    const place = `${section.title} ${section.group}`.toLocaleLowerCase();
    const matches = (own: string) =>
      words.some((word) => own.includes(word)) &&
      words.every((word) => own.includes(word) || place.includes(word));
    const crumb =
      section.group === "" || section.group === section.title
        ? section.title
        : `${section.group} › ${section.title}`;
    const found: Entry[] = [];
    for (const item of section.items) {
      const own = `${item.title} ${item.keywords ?? ""}`.toLocaleLowerCase();
      if (!matches(own)) {
        continue;
      }
      found.push({
        key: placeKey({ section: section.id, subpage: null, item: item.id }),
        section,
        item,
        subpage: null,
        title: item.title,
        crumb,
      });
    }
    const duplicate = found.some(
      ({ title }) =>
        title.toLocaleLowerCase() === section.title.toLocaleLowerCase(),
    );
    if (!duplicate && words.every((word) => place.includes(word))) {
      add(sectionEntry(section));
    }
    for (const entry of found) add(entry);
    if (section.subpages === undefined) {
      continue;
    }
    for (const page of section.subpages.entries) {
      const title = page.title.toLocaleLowerCase();
      if (!matches(title)) {
        continue;
      }
      const entry = subpageEntry(section, page);
      // Exact bot names take precedence even over an exact setting title.
      if (title.replace(/\s+/gu, " ") === name) {
        results.splice(exactPages, 0, entry);
        exactPages += 1;
      } else {
        results.push(entry);
      }
    }
  }
  return results;
}

function groupsOf(sections: readonly SettingsShellSection[]) {
  const groups = new Map<string, SettingsShellSection[]>();
  for (const section of sections) {
    const members = groups.get(section.group);
    if (members === undefined) {
      groups.set(section.group, [section]);
    } else {
      members.push(section);
    }
  }
  return [...groups];
}

function revealRailEntry(entry: HTMLElement | null | undefined) {
  if (typeof entry?.scrollIntoView === "function") {
    entry.scrollIntoView({ block: "nearest" });
  }
}

/** Focuses the setting's first control, else the element itself. */
function focusTarget(element: HTMLElement) {
  const control = element.matches(FOCUSABLE)
    ? element
    : element.querySelector<HTMLElement>(FOCUSABLE);
  if (control === null) {
    element.tabIndex = -1;
    focusQuietly(element);
  } else {
    focusQuietly(control);
  }
}

function RailEntry({
  entry,
  current,
  result,
  onOpen,
}: {
  readonly entry: Entry;
  readonly current: boolean;
  /** Search results show where they live under their title. */
  readonly result: boolean;
  readonly onOpen: (entry: Entry) => void;
}) {
  const detailId = useId();
  const Icon = entry.section.icon;
  const count = result
    ? undefined
    : (entry.section.count ?? entry.section.subpages?.entries.length);
  const hasCrumb = result && entry.crumb !== "";
  const described = hasCrumb || count !== undefined;
  const status = result ? null : (entry.section.status ?? null);
  return (
    <button
      type="button"
      data-settings-entry={entry.key}
      aria-current={current ? (result ? "true" : "page") : undefined}
      aria-describedby={described || status !== null ? detailId : undefined}
      onClick={() => {
        onOpen(entry);
      }}
      className={cn(
        ENTRY,
        `
          gap-3 text-sm
          max-md:min-h-12
        `,
        result ? "py-2" : "py-1",
        current ? SELECTED : IDLE,
      )}
    >
      {entry.icon === undefined ? (
        <Icon
          aria-hidden="true"
          className={cn(
            "size-4 shrink-0",
            current ? "text-foreground" : "text-muted-foreground",
          )}
        />
      ) : (
        <span aria-hidden="true" className="flex shrink-0">
          {entry.icon}
        </span>
      )}
      {hasCrumb ? (
        <span className="flex min-w-0 flex-1 flex-col">
          <span className="truncate">{entry.title}</span>
          <span
            id={detailId}
            aria-hidden="true"
            className="truncate text-xs font-normal text-muted-foreground"
          >
            {entry.crumb}
          </span>
        </span>
      ) : (
        <span className="min-w-0 flex-1 truncate">{entry.title}</span>
      )}
      {count === undefined && status === null ? null : (
        <span
          id={detailId}
          aria-hidden="true"
          className="
            flex shrink-0 items-center gap-2 text-xs font-medium
            text-muted-foreground tabular-nums
          "
        >
          {status}
          {count}
        </span>
      )}
      <ChevronRightIcon
        aria-hidden="true"
        className="
          size-4 shrink-0 text-muted-foreground
          md:hidden
        "
      />
    </button>
  );
}

interface ShellOptions {
  /** Extra actions before and after the sections, outside search results. */
  readonly listHeader?: ReactNode;
  readonly listFooter?: ReactNode;
  /** Fill the workspace's Settings slot, including its phone tab layout. */
  readonly inline?: boolean;
  /** Leave the tab from its list or split view. */
  readonly onExit?: (() => void) | undefined;
}

/** What scrolls a page of Settings. */
export const SETTINGS_SCROLL = `
  min-h-0 flex-1 settings-scroll overflow-y-auto overscroll-contain px-4 pt-4
  focus:outline-none
  max-md:scroll-bottom
  md:px-10 md:pb-12
`;

/** The bar above a page on phones: the way back and the page's name. */
export function PhoneBar({
  title,
  back,
  label,
  action,
  onBack,
}: {
  readonly title: string | undefined;
  /** What the way back leads to, and its name where that says too little. */
  readonly back: string;
  readonly label?: string | undefined;
  /** A button at the other end. */
  readonly action?: ReactNode;
  readonly onBack: () => void;
}) {
  return (
    <div
      className="
        relative flex settings-bar shrink-0 items-center justify-between gap-2
        px-4
      "
    >
      <Button
        variant="ghost"
        size="sm"
        aria-label={label}
        onClick={onBack}
        className="gap-1 px-0 text-sm text-foreground"
      >
        <ChevronLeftIcon aria-hidden="true" className="size-4" />
        {back}
      </Button>
      <div
        aria-hidden="true"
        className="
          pointer-events-none absolute inset-x-20 flex justify-center text-sm
          font-semibold
        "
      >
        <span className="truncate">{title}</span>
      </div>
      {action}
    </div>
  );
}

/** Give a field its own Escape, otherwise commit its edit before leaving. */
function leaveOnEscape(
  event: globalThis.KeyboardEvent,
  panel: HTMLElement | null,
) {
  const { target } = event;
  if (
    target instanceof Element &&
    target.closest("[data-settings-escape]") !== null
  ) {
    event.preventDefault();
    return false;
  }
  const focused = document.activeElement;
  if (focused instanceof HTMLElement && panel?.contains(focused) === true) {
    focused.blur();
  }
  return true;
}

/**
 * A non-modal Settings screen: a grouped navigation rail beside the shown
 * page, each scrolling independently. Mount it only while Settings is open;
 * `inline` also participates in the workspace's narrow tab layout.
 *
 * `place` is the page shown, null for the list (without a list beside it,
 * the first page), and `onPlaceChange` asks for another. Both together let
 * the caller keep the place, such as in the address; a place it changes by
 * itself, as Back does, shows without remounting the page pane. A field left
 * that way is blurred first, like on a click, so its blur commit runs. An
 * equal place in a new object says that only something inside its page
 * changed. Its `item` is a setting on the page, shown like a search result's
 * whenever the place comes to name it; choosing a page in the rail names none.
 * Without them every opening starts on the first page or the list.
 *
 * From `md` up it fills the workspace with the first section shown. Below
 * `md` it is a full-screen list that opens one page at a time, with "Back to
 * settings" returning to the list where it was scrolled and to the entry
 * used. In the iOS app a swipe from the left edge does the same, and on the
 * list stays in Settings. Opened with a `place` it starts on that page
 * instead, on every width, with focus on the page's title. Search (also
 * Ctrl+F or ⌘F, shown in the empty field) matches page names, setting titles
 * and keywords. Opening a setting result shows its page, scrolls to the
 * element whose DOM id is the item's id (waiting for it when the page
 * loads it later), highlights it briefly, and
 * focuses its first control. The page itself can do the same, learn which
 * setting was jumped to, and name one the user opened there, with
 * `SettingsJumpContext`.
 *
 * A section with `subpages` shows its own page first, `children(id)`, which
 * lists them and opens one with `SettingsJumpContext`. `children(id,
 * subpageId)` is one of them, over the list: from there "All bots", and on
 * phones Back and the swipe, lead to the list, and from the list to Settings.
 * It stays mounted when another is chosen. Search finds every bot by name and
 * opens it at once, as a setting result does the preferred bot. A removed
 * chosen bot is never silently replaced. Back and Forward travel locally
 * within this opening.
 *
 * Elements that handle Escape themselves carry `data-settings-escape`, so
 * Escape there does not close the window; elsewhere Escape first blurs the
 * focused field, so its blur commit runs before closing.
 */
export function SettingsShell({
  sections,
  place,
  onPlaceChange,
  children,
  ...options
}: ShellOptions & {
  readonly sections: readonly SettingsShellSection[];
  readonly children: (id: string, subpageId?: number) => ReactNode;
} & (
    | {
        readonly place: SettingsShellPlace | null;
        readonly onPlaceChange: PlaceChange;
      }
    | { readonly place?: undefined; readonly onPlaceChange?: undefined }
  )) {
  const contentRef = useRef<HTMLDivElement>(null);
  return place === undefined ? (
    <OwnPlaceBody panelRef={contentRef} sections={sections} {...options}>
      {children}
    </OwnPlaceBody>
  ) : (
    <SettingsBody
      panelRef={contentRef}
      sections={sections}
      place={place}
      onPlaceChange={onPlaceChange}
      {...options}
    >
      {children}
    </SettingsBody>
  );
}

/** Keeps the place itself, until the window closes. */
function OwnPlaceBody({
  panelRef,
  sections,
  children,
  ...actions
}: ShellOptions & {
  readonly panelRef: RefObject<HTMLDivElement | null>;
  readonly sections: readonly SettingsShellSection[];
  readonly children: (id: string, subpageId?: number) => ReactNode;
}) {
  const [place, setPlace] = useState<SettingsShellPlace | null>(null);
  return (
    <SettingsBody
      panelRef={panelRef}
      sections={sections}
      place={place}
      onPlaceChange={setPlace}
      {...actions}
    >
      {children}
    </SettingsBody>
  );
}

function SettingsBody({
  panelRef,
  sections,
  place,
  onPlaceChange,
  listHeader,
  listFooter,
  inline = false,
  onExit,
  children,
}: ShellOptions & {
  /** The whole standalone window, which a swipe on its list can dismiss. */
  readonly panelRef: RefObject<HTMLDivElement | null>;
  readonly sections: readonly SettingsShellSection[];
  readonly place: SettingsShellPlace | null;
  readonly onPlaceChange: PlaceChange;
  readonly children: (id: string, subpageId?: number) => ReactNode;
}) {
  const wide = useWide();
  const shortcuts = useShortcuts();
  /** Where this opening started, which decides what is focused first. */
  const [start] = useState(place === null ? "list" : "page");
  const [view, setView] = useState<View>(() => ({
    place,
    page: place ?? {
      section: sections[0]?.id ?? "",
      subpage: null,
      item: null,
    },
    entryKey: place === null ? null : placeKey(place),
    target: targetOf(place),
    moved: false,
  }));
  const [trail, setTrail] = useState<{
    readonly places: readonly (SettingsShellPlace | null)[];
    readonly index: number;
  }>(() => ({
    places: [
      place ??
        (wide && sections[0] !== undefined
          ? { section: sections[0].id, subpage: null, item: null }
          : null),
    ],
    index: 0,
  }));
  const [query, setQuery] = useState("");

  const searchRef = useRef<HTMLInputElement>(null);
  const listRef = useRef<HTMLDivElement>(null);
  const railRef = useRef<HTMLDivElement>(null);
  const detailRef = useRef<HTMLDivElement>(null);
  /** The section's own page, and the one of its pages open over it. */
  const sectionRef = useRef<HTMLDivElement>(null);
  const subpageRef = useRef<HTMLDivElement>(null);
  /** Scrolls the page in use, whichever of the two that is. */
  const scrollRef = useRef<HTMLDivElement>(null);
  const focusRequest = useRef<FocusRequest | null>(null);
  /** The view and the place whose focus was settled last. */
  const settledView = useRef(view);
  const settledPlace = useRef(place);
  /** Back or Forward took the focus out of the page it was in. */
  const leftPage = useRef(false);
  /** The browser itself moved the pages on the last Back or Forward. */
  const travelShown = useRef(false);
  const searchHintId = useId();

  /** Below md: the page is open instead of the list. */
  const detailOpen = view.place !== null;
  const covered = !wide && detailOpen;
  const closed = !wide && !detailOpen;
  useParked(listRef, covered);
  useParked(detailRef, closed);
  const { entryKey, target } = view;
  const shown =
    sections.find(({ id }) => id === view.page.section) ?? sections[0];
  const shownSection = shown?.id;
  /** The chosen page of the shown section, or null for the section's own. */
  const subpage = shown?.subpages === undefined ? null : view.page.subpage;
  const subpageOpen = subpage !== null;
  const shownSubpage = shown?.subpages?.entries.find(
    ({ id }) => id === subpage,
  );
  /** The page chosen is still to come, or gone. */
  const pageMissing = subpageOpen && shownSubpage === undefined;
  const listed = !wide && subpageOpen;
  const lastShownId = useRef<string | undefined>(undefined);
  /** The pages opened from a page, over it; see `DetailPage`. */
  const {
    setHost,
    pages,
    context: pagesContext,
    end: endPages,
    endedSince: pagesEndedSince,
  } = useSettingsPages({
    wide,
    from: shownSubpage?.title ?? shown?.title ?? "",
    scrolled: () => {
      const scroller = scrollRef.current;
      return scroller === null || scroller.offsetParent === null
        ? null
        : { page: lastShownId.current ?? "", top: scroller.scrollTop };
    },
    // Not every browser keeps it while the page is hidden.
    onUncovered: ({ page, top }) => {
      const scroller = scrollRef.current;
      if (scroller !== null && page === lastShownId.current) {
        scroller.scrollTop = top;
      }
    },
    beneath: () =>
      [subpageRef.current ?? sectionRef.current].filter(
        (pane) => pane !== null,
      ),
    onKey: (event) => {
      if (!matchesShortcut(event.nativeEvent, "searchSettings")) return false;
      event.preventDefault();
      focusSearch();
      return true;
    },
  });
  const paged = pages.length > 0;
  useParked(sectionRef, listed || (!wide && paged));
  useParked(subpageRef, !wide && paged);
  const pageShown = wide || detailOpen;
  // Nothing of a page is needed for the list alone, which opens faster so.
  const [opened, setOpened] = useState(pageShown);
  if (pageShown && !opened) setOpened(true);
  const trimmed = query.trim();
  const results = trimmed === "" ? null : search(sections, trimmed);
  const firstResult = results?.[0];

  const navigate: PlaceChange = useCallback(
    (next, mode) => {
      setTrail((current) => {
        if (samePlace(current.places[current.index] ?? null, next))
          return current;
        if (mode === "replace") {
          const places = [...current.places];
          places[current.index] = next;
          return { places, index: current.index };
        }
        return {
          places: [...current.places.slice(0, current.index + 1), next],
          index: current.index + 1,
        };
      });
      onPlaceChange(next, mode);
    },
    [onPlaceChange],
  );

  const travel = (offset: number) => {
    const top = pages.at(-1);
    if (top !== undefined && offset < 0) {
      top.close();
      return;
    }
    const index = trail.index + offset;
    if (index < 0 || index >= trail.places.length) return;
    const next = trail.places[index] ?? null;
    leaveThen(() => {
      const focused = document.activeElement;
      if (
        focused instanceof HTMLElement &&
        scrollRef.current?.contains(focused)
      ) {
        focused.blur();
        leftPage.current = true;
      }
      setTrail({ ...trail, index });
      setView({
        place: next,
        page: next ?? view.page,
        entryKey: next === null ? view.entryKey : placeKey(next),
        target: targetOf(next),
        moved: true,
      });
      endPages();
      onPlaceChange(next, "replace");
    });
  };

  // A place not asked for below, such as from Back or a link. Those asked for
  // are already in the view when they arrive, in the same render.
  if (!samePlace(view.place, place)) {
    const moved = !samePage(view.place, place);
    const named = targetOf(place);
    setView({
      place,
      page: place ?? view.page,
      entryKey: place === null ? view.entryKey : placeKey(place),
      target: named === null ? null : { ...named, by: "history" },
      moved,
    });
    setTrail((current) => {
      if (samePlace(current.places[current.index] ?? null, place))
        return current;
      return {
        places: [...current.places.slice(0, current.index + 1), place],
        index: current.index + 1,
      };
    });
  }

  // Name the page shown: the first one where no list shows by itself.
  useEffect(() => {
    if (shownSection === undefined || (place === null && !wide)) {
      return;
    }
    const named = {
      section: shownSection,
      subpage,
      item: place?.section === shownSection ? place.item : null,
    };
    if (!samePlace(place, named)) {
      onPlaceChange(named, "replace");
    }
  }, [place, wide, shownSection, subpage, onPlaceChange]);

  // Back and Forward leave a page without a click that would take the focus
  // out of its field and commit it. Capturing runs before the place changes,
  // but not in every browser, where a page that it closed has returned the
  // focus already.
  const leaveByStep = useEffectEvent((event: PopStateEvent) => {
    travelShown.current = browserMoved(event);
    if (pagesEndedSince(event.timeStamp)) return;
    const focused = document.activeElement;
    if (
      focused instanceof HTMLElement &&
      scrollRef.current?.contains(focused) === true
    ) {
      leftPage.current = true;
      focused.blur();
    }
  });
  useEffect(() => {
    const leave = (event: PopStateEvent) => {
      leaveByStep(event);
    };
    window.addEventListener("popstate", leave, true);
    return () => {
      window.removeEventListener("popstate", leave, true);
    };
  }, []);

  const open = (entry: Entry) => {
    const { section, item } = entry;
    const { subpages } = section;
    const next = {
      section: section.id,
      // A setting of these pages is on each of them, not on their list.
      subpage:
        subpages === undefined || item === null
          ? entry.subpage
          : preferred(subpages),
      item: item?.id ?? null,
    };
    leaveThen(() => {
      setView({
        place: next,
        page: next,
        entryKey: entry.key,
        target: targetOf(next),
        moved: false,
      });
      if (!wide && item === null) {
        focusRequest.current = "page";
      }
      endPages();
      navigate(next, "push");
    });
  };

  /**
   * What the page may do: show one of its settings like a search result,
   * only name one the user opened there, which leaves the scroll and the
   * focus alone, or open one of the pages it lists.
   */
  const jumps = useMemo(() => {
    const show = (shownTarget: SettingsTarget | null) => {
      if (shownSection === undefined) {
        return;
      }
      const next = {
        section: shownSection,
        subpage,
        item: shownTarget?.id ?? null,
      };
      setView({
        place: next,
        page: next,
        entryKey: placeKey(next),
        target: shownTarget,
        moved: false,
      });
      navigate(next, "push");
    };
    return {
      target,
      jump: (id: string) => {
        show({ id });
      },
      name: (id: string | null) => {
        show(id === null ? null : { id, by: "page" });
      },
      openPage: (id: number) => {
        if (shownSection === undefined) return;
        const next = { section: shownSection, subpage: id, item: null };
        focusRequest.current = "page";
        setView({
          place: next,
          page: next,
          entryKey: placeKey(next),
          target: null,
          moved: false,
        });
        navigate(next, "push");
      },
    };
  }, [target, shownSection, subpage, navigate]);

  const showList = (focus: FocusRequest, swiped = false) => {
    focusRequest.current = focus;
    setView({ ...view, place: null, target: null, moved: false, swiped });
    navigate(null, "push");
  };

  const back = (swiped: boolean) => {
    if (!wide) setQuery("");
    showList(
      { entry: wide ? (entryKey ?? "") : view.page.section, back: true },
      swiped,
    );
  };

  /** From one of a section's pages to the list of them. */
  const showSubpages = () => {
    const focused = document.activeElement;
    if (
      focused instanceof HTMLElement &&
      subpageRef.current?.contains(focused) === true
    ) {
      focused.blur();
    }
    const next = { section: view.page.section, subpage: null, item: null };
    if (subpage !== null) focusRequest.current = { subpage };
    setView({
      place: next,
      page: next,
      entryKey: placeKey(next),
      target: null,
      moved: false,
    });
    navigate(next, "push");
  };
  const besideSubpage = () =>
    [sectionRef.current].filter((pane) => pane !== null);
  /** As after a swipe, the page leaves the address once it is off the screen. */
  const leaveSubpage = () => {
    const page = subpageRef.current;
    if (wide || page === null || paneSlide(true) === null) {
      showSubpages();
      return;
    }
    startSlide(page, besideSubpage(), true, () => {
      flushSync(showSubpages);
      clearSlide(page);
    });
  };
  useEdgeBack(
    subpageRef,
    covered && subpageOpen && !paged,
    () => {
      flushSync(showSubpages);
    },
    besideSubpage,
  );

  // A page can uncover the list, but a tab never swipes to another tab.
  // The workspace tabs belong to the list, and go with it under a page.
  const beneath = () =>
    [
      listRef.current,
      inline
        ? document.querySelector<HTMLElement>('[data-slot="workspace-tabs"]')
        : null,
    ].filter((pane) => pane !== null);
  useEdgeBack(
    detailRef,
    covered && !subpageOpen && !paged,
    () => {
      flushSync(() => {
        back(true);
      });
    },
    beneath,
  );

  // Both panes are mounted anyway, so the slide needs no render of its own;
  // `pane-leaves` keeps the room of a page until it is gone.
  const slide = useEffectEvent((opens: boolean) => {
    const page = detailRef.current;
    if (page === null) return;
    const still = view.swiped === true || (view.moved && travelShown.current);
    if (still || paneSlide(!opens) === null) clearSlide(page);
    else {
      startSlide(page, beneath(), !opens, () => {
        clearSlide(page);
      });
    }
  });
  const before = useRef({ wide, detailOpen });
  useLayoutEffect(() => {
    const last = before.current;
    before.current = { wide, detailOpen };
    if (last.wide !== wide) {
      if (detailRef.current !== null) clearSlide(detailRef.current);
    } else if (!wide && last.detailOpen !== detailOpen) slide(detailOpen);
  }, [wide, detailOpen]);
  useLayoutEffect(() => {
    const page = detailRef.current;
    return () => {
      if (page !== null) clearSlide(page);
    };
  }, []);

  // One of a section's pages comes in over the list it was opened from. Any
  // other change ends a slide, so that a late one leads nowhere.
  const slideIn = useEffectEvent((page: HTMLElement) => {
    if ((view.moved && travelShown.current) || paneSlide(false) === null)
      return;
    startSlide(page, besideSubpage(), false, () => {
      clearSlide(page);
    });
  });
  const listShown = useRef<string | null>(null);
  useLayoutEffect(() => {
    const from = listShown.current;
    listShown.current =
      !wide && detailOpen && !subpageOpen ? (shownSection ?? null) : null;
    const page = subpageRef.current;
    if (page === null) return undefined;
    if (covered && from !== null && from === shownSection) slideIn(page);
    return () => {
      clearSlide(page);
    };
  }, [wide, covered, detailOpen, subpageOpen, subpage, shownSection]);

  const focusSearch = () => {
    if (pageShown && !wide) {
      leaveThen(() => {
        endPages();
        showList("search");
      });
      return;
    }
    searchRef.current?.focus();
    searchRef.current?.select();
  };

  // Focus moves after the layout it depends on has rendered.
  useLayoutEffect(() => {
    const viewChanged = settledView.current !== view;
    if (viewChanged || settledPlace.current !== place) {
      settledView.current = view;
      settledPlace.current = place;
      // Back inside one page takes the focus only if the page did not.
      const refocus =
        viewChanged && view.moved
          ? !wide || leftPage.current
          : leftPage.current &&
            scrollRef.current?.contains(document.activeElement) !== true;
      if (refocus) {
        focusRequest.current =
          view.place === null && !wide
            ? { entry: view.entryKey ?? "", back: true }
            : "page";
      }
      leftPage.current = false;
    }
    const request = focusRequest.current;
    if (request === null) {
      return;
    }
    focusRequest.current = null;
    const rail = railRef.current;
    if (request === "page") {
      // One that the same address opened over it already has the focus.
      const over = document.activeElement?.closest(
        '[data-slot="settings-detail-page"]:not([aria-hidden])',
      );
      if (over) return;
      const scroller = scrollRef.current;
      const title = scroller?.querySelector<HTMLElement>(
        '[data-slot="settings-page-title"]',
      );
      (title ?? scroller)?.focus({ preventScroll: true });
      return;
    }
    if (request === "search") {
      searchRef.current?.focus();
      searchRef.current?.select();
      return;
    }
    if ("subpage" in request) {
      const scroller = scrollRef.current;
      const opener = scroller?.querySelector<HTMLElement>(
        `[data-settings-subpage="${String(request.subpage)}"]`,
      );
      (opener ?? scroller)?.focus({ preventScroll: !wide });
      return;
    }
    const entries = rail?.querySelectorAll<HTMLElement>(
      "[data-settings-entry]",
    );
    const entryOf = (key: string) =>
      [...(entries ?? [])].find(
        (element) => element.dataset["settingsEntry"] === key,
      );
    // A search result is listed only while its search is.
    const used =
      entryOf(request.entry) ??
      entryOf(pageKey(view.page)) ??
      entryOf(view.page.section);
    const entry = used ?? entries?.[0];
    entry?.focus({ preventScroll: request.back });
    if (request.back || entry?.hasAttribute("aria-expanded") === true) {
      revealRailEntry(entry);
    }
  });

  // The page pane stays mounted across sections and their pages, so pages
  // that share state (such as the two AI pages) keep it; a change of page
  // starts at the top. Only fade between pages in the split layout. On
  // phones the pane itself slides in and may be grabbed mid-entrance.
  const shownId =
    shownSection === undefined
      ? undefined
      : pageKey({ section: shownSection, subpage });
  useLayoutEffect(() => {
    const scroller = scrollRef.current;
    const last = lastShownId.current;
    if (scroller === null || !pageShown) {
      return;
    }
    lastShownId.current = shownId;
    // Back on a list that was only covered, it is where it was left.
    if (!mediaMatches(WIDE, true) && last?.startsWith(`${shownId ?? ""}#`)) {
      return;
    }
    scroller.scrollTop = 0;
    if (
      mediaMatches(WIDE, true) &&
      typeof scroller.animate === "function" &&
      !mediaMatches(REDUCED_MOTION, false)
    ) {
      // The values of --animate-fade-in in tokens.css.
      scroller.animate(
        { opacity: [0, 1] },
        { duration: 150, easing: "cubic-bezier(0, 0, 0.2, 1)" },
      );
    }
  }, [shownId, pageShown]);

  // A jump: find the setting (now or once it renders and neither it nor a
  // section above it, which would push it away, is busy loading), then
  // reveal it. A setting that never appears (a failed load) stops the wait,
  // which starts only once its page is there. One the user opened on the
  // page is in view already, with the focus.
  useEffect(() => {
    const scroller = scrollRef.current;
    if (
      target === null ||
      target.by === "page" ||
      pageMissing ||
      scroller === null
    ) {
      return;
    }
    let found: HTMLElement | null = null;
    let fade: number | undefined;
    const reveal = () => {
      const element = scroller.ownerDocument.getElementById(target.id);
      if (
        element === null ||
        !scroller.contains(element) ||
        element.matches('[aria-busy="true"], [aria-busy="true"] ~ *')
      ) {
        return false;
      }
      found = element;
      element.setAttribute("data-settings-highlight", "");
      if (typeof element.scrollIntoView === "function") {
        // Center only if the whole setting fits between sticky tabs and
        // the home indicator, using the same insets as scrollIntoView.
        const style = getComputedStyle(scroller);
        const covered =
          (Number.parseFloat(style.scrollPaddingTop) || 0) +
          (Number.parseFloat(style.scrollPaddingBottom) || 0);
        element.scrollIntoView({
          // A setting taller than the page shows from its start.
          block:
            element.offsetHeight > scroller.clientHeight - covered
              ? "start"
              : "center",
          behavior: mediaMatches(REDUCED_MOTION, false) ? "auto" : "smooth",
        });
      }
      // After Back the page may have returned the focus to what was used.
      const focused = document.activeElement;
      if (
        focused === null ||
        !element.contains(focused) ||
        focused.matches("[data-settings-link]")
      ) {
        focusTarget(element);
      }
      fade = window.setTimeout(() => {
        element.removeAttribute("data-settings-highlight");
      }, HIGHLIGHT_MS);
      return true;
    };
    const observer = new MutationObserver(() => {
      if (reveal()) {
        observer.disconnect();
        window.clearTimeout(giveUp);
      }
    });
    const stopUnlessLoading = () => {
      if (scroller.querySelector('[aria-busy="true"]') === null) {
        observer.disconnect();
      } else {
        giveUp = window.setTimeout(stopUnlessLoading, TARGET_WAIT_MS);
      }
    };
    let giveUp = window.setTimeout(stopUnlessLoading, TARGET_WAIT_MS);
    if (!reveal()) {
      observer.observe(scroller, {
        childList: true,
        subtree: true,
        attributes: true,
        attributeFilter: ["id", "aria-busy"],
      });
    }
    return () => {
      observer.disconnect();
      window.clearTimeout(giveUp);
      window.clearTimeout(fade);
      found?.removeAttribute("data-settings-highlight");
    };
  }, [target, pageMissing]);

  const moveInRail = (event: KeyboardEvent<HTMLElement>) => {
    const entries = [
      ...(railRef.current?.querySelectorAll<HTMLElement>(
        "button[data-settings-entry]",
      ) ?? []),
    ];
    const last = entries.length - 1;
    const index = entries.findIndex(
      (element) => element === document.activeElement,
    );
    const focused = entries[index];
    if (
      focused !== undefined &&
      (event.key === "ArrowLeft" || event.key === "ArrowRight")
    ) {
      const extra = focused.dataset["settingsExtra"];
      const right = event.key === "ArrowRight";
      if (extra !== undefined && !right) {
        entries
          .find((entry) => entry.dataset["settingsEntry"] === extra)
          ?.focus();
      } else if (focused.getAttribute("aria-expanded") === String(!right)) {
        focused.click();
      } else {
        return;
      }
      event.preventDefault();
      return;
    }
    let next: number;
    switch (event.key) {
      case "ArrowDown":
        next = index < 0 ? 0 : Math.min(index + 1, last);
        break;
      case "ArrowUp":
        next = Math.max(index - 1, 0);
        break;
      case "Home":
        next = 0;
        break;
      case "End":
        next = last;
        break;
      default:
        return;
    }
    if (index < 0 && event.key !== "ArrowDown") {
      return;
    }
    event.preventDefault();
    entries[next]?.focus();
  };

  const resultsLabel =
    results === null
      ? ""
      : results.length === 0
        ? t("settings.search.empty")
        : t("settings.search.count", { count: results.length });

  /** What scrolls: `current` is the page in use, not a list beneath it. */
  const pageOf = (current: boolean, content: ReactNode) => (
    <div
      ref={current ? scrollRef : undefined}
      data-slot="settings-scroll"
      tabIndex={-1}
      className={cn(SETTINGS_SCROLL)}
    >
      <SettingsPagesContext value={pagesContext}>
        <SettingsJumpContext value={jumps}>{content}</SettingsJumpContext>
      </SettingsPagesContext>
    </div>
  );

  return (
    <div
      ref={panelRef}
      role="region"
      aria-label={t("settings.title")}
      data-slot="settings-body"
      data-settings-start={start}
      tabIndex={-1}
      onKeyDown={(event) => {
        // A dialog opened from this page has its own keys, outside the tab.
        if (!event.currentTarget.contains(event.target as Node)) return;
        if (matchesShortcut(event.nativeEvent, "searchSettings")) {
          event.preventDefault();
          focusSearch();
        } else if (
          event.key === "Escape" &&
          !event.defaultPrevented &&
          !event.repeat &&
          !event.nativeEvent.isComposing &&
          leaveOnEscape(event.nativeEvent, event.currentTarget)
        ) {
          event.preventDefault();
          const top = pages.at(-1);
          if (top !== undefined) top.close();
          else if (listed && detailOpen) leaveSubpage();
          else if (!wide && detailOpen) back(false);
          else onExit?.();
        }
      }}
      className={cn(
        `
          relative flex min-h-0 min-w-0 flex-1 flex-col bg-background
          focus:outline-none
          md:flex-row
        `,
        // Clip, not hidden: a field focused in a page still off to the side
        // would scroll the panes there.
        `
          overflow-clip
          md:bg-sidebar
        `,
        // On phones a detail covers both workspace rows, also on its way out.
        // Only the list stops above the bar; uncover both together.
        inline &&
          `
            max-md:pane-leaves:pointer-events-none max-md:pane-leaves:row-span-2
            max-md:pane-leaves:grid max-md:pane-leaves:grid-rows-subgrid
            max-md:pane-leaves:bg-transparent
          `,
        inline &&
          detailOpen &&
          `
            max-md:row-span-2 max-md:grid max-md:grid-rows-subgrid
            max-md:has-data-edge-back:bg-transparent
          `,
      )}
    >
      {/* Below md the list and the page share one place, the one not in use
          only parked: the list keeps its scroll and shows under a swipe. */}
      <div
        ref={listRef}
        data-slot="settings-rail"
        aria-hidden={covered || undefined}
        className={cn(
          `
            isolate flex min-h-0 w-full flex-1 flex-col bg-background
            max-md:absolute max-md:inset-0 max-md:pane-layer
            md:settings-rail md:flex-none md:bg-sidebar
          `,
          inline
            ? `
              edge-top edge-left
              max-md:pointer-events-auto max-md:row-start-1 max-md:row-end-2
              max-md:edge-right
            `
            : `
              max-md:edge-top max-md:edge-right max-md:edge-bottom
              max-md:edge-left
            `,
        )}
      >
        <div
          className="
            flex shrink-0 items-center gap-2 px-5 pt-5 pb-4
            max-md:px-4 max-md:pt-6
          "
        >
          {wide && !inline ? (
            <Button
              variant="ghost"
              size="icon"
              aria-label={t("ui.settings.returnToChat")}
              onClick={onExit}
            >
              <ChevronLeftIcon aria-hidden="true" className="size-5" />
            </Button>
          ) : null}
          <h2
            className="
              text-xl font-semibold tracking-tight
              max-md:text-2xl
            "
          >
            {t("settings.title")}
          </h2>
        </div>
        <div
          className="
            shrink-0 px-4 pb-5
            md:px-5 md:pb-4
          "
        >
          <div className="relative flex items-center">
            <SearchIcon
              aria-hidden="true"
              className="
                pointer-events-none absolute left-3 size-4 text-muted-foreground
              "
            />
            <Input
              ref={searchRef}
              type="search"
              aria-label={t("settings.search.label")}
              data-settings-search=""
              aria-keyshortcuts={shortcuts.aria("searchSettings")}
              aria-describedby={searchHintId}
              placeholder={t("settings.search")}
              autoComplete="off"
              spellCheck={false}
              enterKeyHint="search"
              value={query}
              data-settings-escape={query === "" ? undefined : ""}
              onChange={(event) => {
                setQuery(event.target.value);
                // Another list: it starts at its first entry.
                if (railRef.current !== null) {
                  railRef.current.scrollTop = 0;
                }
              }}
              onKeyDown={(event) => {
                if (event.key === "Escape" && query !== "") {
                  setQuery("");
                } else if (event.key === "Enter" && firstResult !== undefined) {
                  event.preventDefault();
                  open(firstResult);
                } else if (event.key === "ArrowDown") {
                  moveInRail(event);
                }
              }}
              className={cn(
                `
                  rounded-full bg-surface-raised pl-10 text-sm
                  hover:bg-surface-raised
                  focus-visible:bg-surface-raised
                  md:bg-surface-sunken
                  md:hover:bg-surface-sunken
                  md:focus-visible:bg-surface-sunken
                `,
                query === "" &&
                  `
                    pr-16
                    pointer-coarse:pr-3
                  `,
              )}
            />
            {query === "" ? (
              <kbd
                aria-hidden="true"
                className="
                  pointer-events-none absolute right-3 font-sans text-xs
                  text-muted-foreground
                  pointer-coarse:hidden
                "
              >
                {shortcuts.label("searchSettings")}
              </kbd>
            ) : null}
          </div>
          <p id={searchHintId} role="status" className="sr-only">
            {resultsLabel}
          </p>
        </div>
        <div
          ref={railRef}
          data-slot="settings-nav"
          onKeyDown={moveInRail}
          className={cn(
            `
              min-h-0 flex-1 scroll-py-1 overflow-y-auto overscroll-contain px-4
              pt-1
              md:px-3 md:pb-3
            `,
            // The inline list ends at the workspace tabs, not the screen.
            inline ? "max-md:pb-4" : "max-md:scroll-bottom",
          )}
        >
          {results === null ? (
            <nav
              aria-label={t("settings.sections")}
              className="
                flex flex-col gap-6
                md:gap-3
              "
            >
              {listHeader}
              {groupsOf(sections).map(([group, members]) => (
                <RailGroup key={group} name={group}>
                  {members.map((section) => (
                    <li key={section.id}>
                      <RailEntry
                        entry={sectionEntry(section)}
                        current={pageShown && section.id === shown?.id}
                        result={false}
                        onOpen={open}
                      />
                    </li>
                  ))}
                </RailGroup>
              ))}
              {listFooter}
            </nav>
          ) : results.length === 0 ? (
            <p
              className="
                px-2 py-6 text-center text-sm wrap-break-word
                text-muted-foreground
              "
            >
              {t("settings.search.noMatch", { query: trimmed })}
            </p>
          ) : (
            <ul
              aria-label={t("settings.search.results")}
              className="
                flex flex-col gap-0.5
                max-md:divide-y max-md:divide-border/30 max-md:overflow-hidden
                max-md:rounded-2xl max-md:bg-surface-raised
              "
            >
              {results.map((entry) => (
                <li key={entry.key}>
                  <RailEntry
                    entry={entry}
                    current={pageShown && entry.key === entryKey}
                    result
                    onOpen={open}
                  />
                </li>
              ))}
            </ul>
          )}
        </div>
      </div>
      <div
        ref={detailRef}
        data-slot="settings-detail"
        aria-hidden={closed || undefined}
        className={cn(
          `
            edge-back-over relative flex min-h-0 min-w-0 flex-1 flex-col
            data-edge-back:shadow-md
            max-md:absolute max-md:inset-0 max-md:edge-top max-md:edge-right
            max-md:edge-bottom max-md:edge-left max-md:bg-background
            max-md:pane-layer
          `,
          "md:settings-pane md:edge-top md:edge-right",
          closed && "pane-away",
        )}
      >
        {wide ? (
          <div
            className="
              relative flex settings-bar shrink-0 items-center justify-between
              gap-2 px-5
            "
          >
            <div className="flex items-center gap-1">
              <Button
                variant="ghost"
                size="icon"
                aria-label={t("ui.settings.previous")}
                disabled={trail.index === 0 && !paged}
                onClick={() => {
                  travel(-1);
                }}
              >
                <ChevronLeftIcon aria-hidden="true" className="size-4" />
              </Button>
              <Button
                variant="ghost"
                size="icon"
                aria-label={t("ui.settings.next")}
                disabled={trail.index === trail.places.length - 1}
                onClick={() => {
                  travel(1);
                }}
              >
                <ChevronRightIcon aria-hidden="true" className="size-4" />
              </Button>
            </div>
            <div
              aria-hidden="true"
              className="
                pointer-events-none absolute inset-x-24 flex justify-center
              "
            >
              <div
                className="
                  flex min-w-0 items-center gap-3 rounded-full bg-surface-raised
                  px-4 py-2 text-xs text-muted-foreground
                "
              >
                {[shown?.group, shown?.title, shownSubpage?.title]
                  .filter((crumb) => crumb !== undefined && crumb !== "")
                  .map((crumb, index, crumbs) => (
                    <Fragment key={index}>
                      {index === 0 ? null : <span>/</span>}
                      <span
                        className={cn(
                          "truncate",
                          index === crumbs.length - 1 && "text-foreground",
                        )}
                      >
                        {crumb}
                      </span>
                    </Fragment>
                  ))}
              </div>
            </div>
            {inline ? null : (
              <Button
                variant="ghost"
                size="icon"
                aria-label={t("common.close")}
                onClick={onExit}
              >
                <XIcon aria-hidden="true" className="size-4" />
              </Button>
            )}
          </div>
        ) : null}
        {/* On phones a section's list stays under the page opened from it. */}
        <div
          ref={sectionRef}
          aria-hidden={listed || paged || undefined}
          className={cn(
            `
              flex min-h-0 min-w-0 flex-1 flex-col
              max-md:pane-layer
            `,
            wide && (subpageOpen || paged) && "hidden",
          )}
        >
          {wide ? null : (
            <PhoneBar
              title={shown?.title}
              back={t("settings.title")}
              label={t("settings.back")}
              onBack={() => {
                back(false);
              }}
            />
          )}
          {shown === undefined || !opened || (wide && subpageOpen)
            ? null
            : pageOf(!subpageOpen, children(shown.id))}
        </div>
        {shown?.subpages === undefined || !opened || subpage === null ? null : (
          <div
            ref={subpageRef}
            aria-hidden={paged || undefined}
            className={cn(
              `
                edge-back-over flex min-h-0 min-w-0 flex-1 flex-col
                data-edge-back:shadow-md
                max-md:absolute max-md:inset-0 max-md:bg-background
                max-md:pane-layer
              `,
              wide && paged && "hidden",
            )}
          >
            {wide ? null : (
              <PhoneBar
                title={shownSubpage?.title}
                back={shown.subpages.all}
                onBack={leaveSubpage}
              />
            )}
            {pageOf(
              true,
              <>
                {wide ? (
                  <div className="mx-auto mb-2 flex w-full settings-page">
                    <Button
                      variant="ghost"
                      size="sm"
                      className="-ml-3"
                      onClick={leaveSubpage}
                    >
                      <ChevronLeftIcon aria-hidden="true" className="size-4" />
                      {shown.subpages.all}
                    </Button>
                  </div>
                ) : null}
                {shownSubpage === undefined ? (
                  <p className="py-10 text-center text-sm text-muted-foreground">
                    {shown.subpages.loading === true
                      ? t("common.loading")
                      : t("settings.unavailable")}
                  </p>
                ) : (
                  children(shown.id, shownSubpage.id)
                )}
              </>,
            )}
          </div>
        )}
        {/* No box of its own, so that its pages are laid out in this one. */}
        <div ref={setHost} className="contents" />
      </div>
    </div>
  );
}

function RailGroup({
  name,
  children,
}: {
  readonly name: string;
  readonly children: ReactNode;
}) {
  return (
    <div
      className="
        flex flex-col gap-2
        md:gap-1
      "
    >
      {name === "" ? null : (
        <h3
          className="
            px-2 text-xs font-medium text-muted-foreground
            max-md:px-4
          "
        >
          {name}
        </h3>
      )}
      <ul
        aria-label={name === "" ? undefined : name}
        className="
          flex flex-col gap-0.5
          max-md:gap-0 max-md:divide-y max-md:divide-border/30
          max-md:overflow-hidden max-md:rounded-2xl max-md:bg-surface-raised
        "
      >
        {children}
      </ul>
    </div>
  );
}

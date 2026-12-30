import {
  ChevronLeftIcon,
  ChevronRightIcon,
  SearchIcon,
  XIcon,
  type LucideIcon,
} from "lucide-react";
import {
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
import { createPortal, flushSync } from "react-dom";

import { t } from "../i18n";
import { Button } from "./button";
import { cn } from "./cn";
import {
  DialogClose,
  DialogDescription,
  DialogTitle,
  SettingsDialogContent,
} from "./dialog";
import { Input } from "./input";
import { menuTrigger, type MenuEvent } from "./menu-trigger";
import {
  browserMoved,
  clearSlide,
  paneSlide,
  startSlide,
  useParked,
} from "./paneSlide";
import { SettingsJumpContext, type SettingsTarget } from "./settings-target";
import { matchesShortcut, useShortcuts } from "./shortcuts";
import { useEdgeBack } from "./useEdgeBack";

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
 * A section with one page per thing, such as one per bot. Each page has
 * its own rail entry in place of the section's.
 */
export interface SettingsShellSubpages {
  /** The accessible name of the list, such as "Bots". */
  readonly label: string;
  /** Shown in place of the list when there are no pages, and as the page. */
  readonly empty: string;
  /** The page a setting result opens; the first when absent or missing. */
  readonly preferredId?: number | undefined;
  /**
   * Whether `entries` and `preferredId` are still to come: until then a page
   * not in the list is loading, not missing, and none is chosen for a place
   * that names only the section.
   */
  readonly loading?: boolean | undefined;
  readonly entries: readonly SettingsShellSubpage[];
  /** Opens the quick actions of the page `id`, from its rail entry. */
  readonly onMenu?: ((event: MenuEvent, id: number) => void) | undefined;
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
 * search, or a rail entry by key, either back from a page on a phone (the
 * rail stays scrolled where it was) or revealed by a search.
 */
type FocusRequest =
  "page" | "search" | { readonly entry: string; readonly back: boolean };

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
/**
 * Room above the first item of the rail and the page, and kept around what
 * scrolls into view, so the scroll edge does not clip a focus outline (2px
 * wide, 2px out). Matches `pt-1` on both scrollers, `scroll-py-1` on the
 * rail, and `settings-scroll` on the page.
 */
const FOCUS_ROOM = 4;
/**
 * Scroll distance after which the page title moves into the toolbar: the
 * height of the page title and the room above it.
 */
const TITLE_SCROLL = 32 + FOCUS_ROOM;
/** What a jump focuses; a link to the setting itself is not its control. */
const FOCUSABLE =
  'button:not(:disabled), [href]:not([data-settings-link]), input:not(:disabled), textarea:not(:disabled), [tabindex]:not([tabindex="-1"])';
const INITIAL_PAGES = 6;

/** Every rail button; each adds its gap, text size, and padding. */
const ENTRY = `
  flex min-h-8 w-full cursor-pointer items-center rounded-lg px-2 text-left
  text-foreground transition-colors duration-100 ease-standard select-none
  focus-visible:outline-2 focus-visible:outline-offset-2
  focus-visible:outline-ring
  max-md:px-3
  pointer-coarse:min-h-11
`;
const SELECTED = "bg-selected font-semibold shadow-sm";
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

/** The default page: the preferred one if it exists, else the first. */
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
      results.push(sectionEntry(section));
    }
    results.push(...found);
    if (section.subpages === undefined) {
      continue;
    }
    for (const page of section.subpages.entries) {
      const title = page.title.toLocaleLowerCase();
      if (!matches(title)) {
        continue;
      }
      const entry = subpageEntry(section, page);
      // Enter opens an exact name even if a setting also matches. Keep
      // the rail's order for all other pages, including those past six.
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
    element.focus({ preventScroll: true });
  } else {
    control.focus({ preventScroll: true });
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
  const count = result ? undefined : entry.section.count;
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
          gap-3 text-base
          max-md:min-h-12 max-md:text-lg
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

/** Each page is a peer of the other rail entries. */
function RailPages({
  section,
  subpages,
  expanded,
  current,
  onToggle,
  onOpen,
}: {
  readonly section: SettingsShellSection;
  readonly subpages: SettingsShellSubpages;
  readonly expanded: boolean;
  readonly current: number | null;
  readonly onToggle: () => void;
  readonly onOpen: (entry: Entry) => void;
}) {
  const { entries, onMenu } = subpages;
  if (entries.length === 0) {
    return (
      <li
        data-settings-entry={section.id}
        tabIndex={-1}
        className="
          px-2 py-2 text-sm text-muted-foreground
          max-md:px-3
        "
      >
        {subpages.loading === true ? t("common.loading") : subpages.empty}
      </li>
    );
  }
  const visible =
    expanded || entries.length <= INITIAL_PAGES
      ? entries
      : entries.slice(0, INITIAL_PAGES);
  return (
    <>
      {visible.map((subpage, index) => {
        const entry = subpageEntry(section, subpage);
        const selected = subpage.id === current;
        return (
          <li key={subpage.id}>
            <button
              type="button"
              data-settings-entry={entry.key}
              data-settings-extra={
                index >= INITIAL_PAGES ? section.id : undefined
              }
              aria-current={selected ? "page" : undefined}
              onClick={() => {
                onOpen(entry);
              }}
              {...(onMenu &&
                menuTrigger((event) => {
                  onMenu(event, subpage.id);
                }))}
              className={cn(
                ENTRY,
                `
                  gap-3 py-1 text-base
                  data-held:select-none
                  max-md:min-h-12 max-md:text-lg
                `,
                selected ? SELECTED : IDLE,
              )}
            >
              {subpage.icon === undefined ? null : (
                <span aria-hidden="true" className="flex shrink-0">
                  {subpage.icon}
                </span>
              )}
              <span className="min-w-0 flex-1 truncate">{subpage.title}</span>
              <ChevronRightIcon
                aria-hidden="true"
                className="
                  size-4 shrink-0 text-muted-foreground
                  md:hidden
                "
              />
            </button>
          </li>
        );
      })}
      {entries.length > INITIAL_PAGES ? (
        <li>
          <button
            type="button"
            data-settings-entry={section.id}
            aria-expanded={expanded}
            onClick={onToggle}
            className={cn(
              ENTRY,
              IDLE,
              `
                gap-3 py-1 text-sm text-muted-foreground
                max-md:min-h-12 max-md:text-base
              `,
            )}
          >
            <ChevronRightIcon
              aria-hidden="true"
              className={cn(
                "size-4 shrink-0",
                expanded ? "-rotate-90" : "rotate-90",
              )}
            />
            {expanded ? t("settings.showLess") : t("settings.showMore")}
          </button>
        </li>
      ) : null}
    </>
  );
}

interface ShellOptions {
  /** Extra actions before and after the sections, outside search results. */
  readonly listHeader?: ReactNode;
  readonly listFooter?: ReactNode;
  /** In the workspace, use a tab instead of a dialog on narrow screens. */
  readonly inline?: boolean;
  /** Leave the tab from its list or split view. */
  readonly onExit?: (() => void) | undefined;
}

function focusSettings(panel: HTMLElement | null, inline: boolean) {
  const body = panel?.querySelector<HTMLElement>('[data-slot="settings-body"]');
  let first: HTMLElement | null | undefined;
  if (body?.dataset["settingsStart"] === "page") {
    // Missing while the page is still loading.
    first = body.querySelector<HTMLElement>(
      '[data-slot="settings-page-title"]',
    );
  } else if (!inline && mediaMatches(WIDE, true)) {
    // Desktop starts in search; a phone keeps its keyboard closed.
    first = body?.querySelector<HTMLElement>("[data-settings-search]");
  }
  // The page may have scrolled to what a link opens on it.
  (first ?? body)?.focus({ preventScroll: true });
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
 * The Settings window: a rail with search and the sections by group beside
 * the shown page, each scrolling on its own. Inside a `Dialog` it brings
 * its own panel, title and close button. With `inline` it fills its place
 * in the workspace instead, without opening a dialog. A responsive caller
 * mounts the shell only while Settings is visible, passing `inline` on both
 * layouts so changes of width keep the same search and unfinished forms.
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
 * From `md` up it is a 1120×800 window with the first section shown. Below
 * `md` it is a full-screen list that opens one page at a time, with "Back to
 * settings" returning to the list where it was scrolled and to the entry
 * used. In the iOS app a swipe from the left edge does the same. On the
 * list it closes only a standalone window, never the Settings tab.
 * Opened with a `place` it starts on that page
 * instead, on every width, with focus on the page's title. Search (also
 * Ctrl+F or ⌘F, shown in the empty field) matches page names, setting titles
 * and keywords. Opening a setting result shows its page, scrolls to the
 * element whose DOM id is the item's id (waiting for it when the page
 * loads it later), highlights it briefly, and
 * focuses its first control. The page itself can do the same, learn which
 * setting was jumped to, and name one the user opened there, with
 * `SettingsJumpContext`.
 *
 * A section with `subpages` (such as one page per bot) lists its first six
 * pages directly and offers to show the rest. Choosing one shows the section's
 * page for it: `children(id, subpageId)` keeps the section's ID, so the page
 * stays mounted from one subpage to the next. Search finds every page by
 * name. A setting result opens the preferred page; the section result
 * reveals the list instead, clearing the search. A chosen page that is
 * removed is never replaced by another of the section.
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
  const descriptionId = useId();
  const inline = options.inline === true;
  // Move the portal's container, not its children. Changing the portal
  // target on resize would remount the page and discard edits. Mount only
  // once the slot exists, so jumps and focus see a connected document.
  const [host, setHost] = useState<HTMLDivElement | null>(null);
  const attach = useCallback(
    (slot: HTMLDivElement | null) => {
      if (slot === null) return;
      if (host === null) {
        const container = document.createElement("div");
        container.className = "contents";
        slot.replaceChildren(container);
        setHost(container);
      } else if (host.parentElement !== slot) {
        slot.append(host);
      }
    },
    [host],
  );
  useLayoutEffect(() => {
    if (host?.isConnected === true) focusSettings(host, inline);
  }, [host, inline]);

  const body =
    place === undefined ? (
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
  const slot = <div ref={attach} className="contents" />;
  const standalone = options.inline === undefined && host === null;
  return (
    <>
      {inline ? (
        slot
      ) : (
        <SettingsDialogContent
          ref={contentRef}
          aria-describedby={descriptionId}
          onOpenAutoFocus={(event) => {
            event.preventDefault();
            focusSettings(contentRef.current, false);
          }}
          onCloseAutoFocus={(event) => {
            // The panel became a tab; focus belongs there, not on the trigger.
            const panel = event.currentTarget;
            if (
              host?.isConnected === true &&
              !(panel instanceof Node && panel.contains(host))
            ) {
              event.preventDefault();
            }
          }}
          onPointerDownOutside={(event) => {
            // The body is inside the panel in the DOM, but not in React's tree.
            const target = event.detail.originalEvent.target;
            if (target instanceof Node && host?.contains(target) === true) {
              event.preventDefault();
            }
          }}
          onEscapeKeyDown={(event) => {
            leaveOnEscape(event, contentRef.current);
          }}
        >
          <DialogDescription id={descriptionId} className="sr-only">
            {t("settings.hint")}
          </DialogDescription>
          {standalone ? body : slot}
        </SettingsDialogContent>
      )}
      {host === null ? null : createPortal(body, host)}
    </>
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
  const [expanded, setExpanded] = useState<ReadonlySet<string>>(
    () => new Set(),
  );
  const [query, setQuery] = useState("");
  const [scrolled, setScrolled] = useState(false);

  const searchRef = useRef<HTMLInputElement>(null);
  const listRef = useRef<HTMLDivElement>(null);
  const railRef = useRef<HTMLDivElement>(null);
  const detailRef = useRef<HTMLDivElement>(null);
  const scrollRef = useRef<HTMLDivElement>(null);
  const closeRef = useRef<HTMLButtonElement>(null);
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
  /** The chosen page of the shown section, if it has pages of its own. */
  let subpage: number | null = null;
  if (shown?.subpages !== undefined) {
    subpage =
      view.page.subpage ??
      (shown.subpages.loading === true ? null : preferred(shown.subpages));
  }
  const shownIndex =
    shown?.subpages?.entries.findIndex(({ id }) => id === subpage) ?? -1;
  const shownSubpage = shown?.subpages?.entries[shownIndex];
  /** The page chosen is still to come, or gone. */
  const pageMissing =
    shown?.subpages !== undefined && shownSubpage === undefined;
  const pageShown = wide || detailOpen;
  // Nothing of a page is needed for the list alone, which opens faster so.
  const [opened, setOpened] = useState(pageShown);
  if (pageShown && !opened) setOpened(true);
  const trimmed = query.trim();
  const results = trimmed === "" ? null : search(sections, trimmed);
  const firstResult = results?.[0];

  const setAllPages = (id: string, open: boolean) => {
    setExpanded((current) => {
      if (current.has(id) === open) {
        return current;
      }
      const next = new Set(current);
      if (open) {
        next.add(id);
      } else {
        next.delete(id);
      }
      return next;
    });
  };

  // Reveal a new destination even if its entry arrived late. A subsequent
  // explicit "Show less" leaves the page open without reopening the list.
  const overflow = shownIndex >= INITIAL_PAGES ? view.page : null;
  const [revealed, setRevealed] = useState<SettingsShellPlace | null>(null);
  if (revealed !== overflow) {
    setRevealed(overflow);
    if (overflow !== null) {
      setAllPages(overflow.section, true);
    }
  }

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
    if (place !== null && moved) {
      setScrolled(false);
    }
  }

  // Name the page shown: the first one where no list shows by itself, or the
  // one chosen for a section with pages of its own.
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
  // out of its field and commit it. Capturing runs before the place changes.
  useEffect(() => {
    const leave = (event: PopStateEvent) => {
      travelShown.current = browserMoved(event);
      const focused = document.activeElement;
      if (
        focused instanceof HTMLElement &&
        scrollRef.current?.contains(focused) === true
      ) {
        leftPage.current = true;
        focused.blur();
      }
    };
    window.addEventListener("popstate", leave, true);
    return () => {
      window.removeEventListener("popstate", leave, true);
    };
  }, []);

  const open = (entry: Entry) => {
    const { section, item } = entry;
    const { subpages } = section;
    if (subpages !== undefined && item === null && entry.subpage === null) {
      // The section's own search result: it has no page, so list its pages.
      const first = subpages.entries[0];
      setQuery("");
      focusRequest.current = {
        entry:
          first === undefined ? section.id : subpageEntry(section, first).key,
        back: false,
      };
      return;
    }
    const chosen =
      subpages === undefined ? null : (entry.subpage ?? preferred(subpages));
    if (section.id !== shownSection || chosen !== subpage) {
      setScrolled(false);
    }
    const next = {
      section: section.id,
      subpage: chosen,
      item: item?.id ?? null,
    };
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
    onPlaceChange(next, "push");
  };

  /**
   * What the page may do: show one of its settings like a search result, or
   * only name one the user opened there, which leaves the scroll and the
   * focus alone.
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
      onPlaceChange(next, "push");
    };
    return {
      target,
      jump: (id: string) => {
        show({ id });
      },
      name: (id: string | null) => {
        show(id === null ? null : { id, by: "page" });
      },
    };
  }, [target, shownSection, subpage, onPlaceChange]);

  const showList = (focus: FocusRequest, swiped = false) => {
    focusRequest.current = focus;
    setView({ ...view, place: null, target: null, moved: false, swiped });
    onPlaceChange(null, "push");
  };

  const back = (swiped: boolean) => {
    showList({ entry: entryKey ?? "", back: true }, swiped);
  };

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
    covered,
    () => {
      flushSync(() => {
        back(true);
      });
    },
    beneath,
  );
  useEdgeBack(panelRef, !inline && !wide && !detailOpen, () => {
    flushSync(() => {
      closeRef.current?.click();
    });
  });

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

  const focusSearch = () => {
    if (pageShown && !wide) {
      showList("search");
      return;
    }
    searchRef.current?.focus();
    searchRef.current?.select();
  };

  // A link or history change can land well below the fold. Position the
  // rail without taking focus from the page, also when leaving search.
  const revealEntry = results === null ? overflow : null;
  useLayoutEffect(() => {
    if (revealEntry !== null) {
      revealRailEntry(
        railRef.current?.querySelector<HTMLElement>(
          '[data-settings-extra][aria-current="page"]',
        ),
      );
    }
  }, [revealEntry]);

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
    const entries = rail?.querySelectorAll<HTMLElement>(
      "[data-settings-entry]",
    );
    const entryOf = (key: string) =>
      [...(entries ?? [])].find(
        (element) => element.dataset["settingsEntry"] === key,
      );
    // A search result is listed only while its search is.
    const used = entryOf(request.entry) ?? entryOf(pageKey(view.page));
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
    shownSubpage === undefined
      ? shown?.id
      : `${shown?.id ?? ""}#${String(shownSubpage.id)}`;
  useLayoutEffect(() => {
    const scroller = scrollRef.current;
    if (scroller === null || !pageShown) {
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

  return (
    <div
      ref={inline ? panelRef : undefined}
      role={inline ? "region" : undefined}
      aria-label={inline ? t("settings.title") : undefined}
      data-slot="settings-body"
      data-settings-start={inline ? (detailOpen ? "page" : "list") : start}
      tabIndex={-1}
      onKeyDown={(event) => {
        // A dialog opened from this page has its own keys, outside the tab.
        if (inline && !event.currentTarget.contains(event.target as Node))
          return;
        if (matchesShortcut(event.nativeEvent, "searchSettings")) {
          event.preventDefault();
          focusSearch();
        } else if (
          inline &&
          event.key === "Escape" &&
          !event.defaultPrevented &&
          !event.repeat &&
          !event.nativeEvent.isComposing &&
          leaveOnEscape(event.nativeEvent, event.currentTarget)
        ) {
          event.preventDefault();
          if (!wide && detailOpen) back(false);
          else onExit?.();
        }
      }}
      className={cn(
        `
          relative flex min-h-0 flex-1 flex-col
          focus:outline-none
          md:flex-row
        `,
        // Clip, not hidden: a field focused in a page still off to the side
        // would scroll the panes there.
        inline ? "min-w-0 overflow-clip" : "max-md:overflow-clip",
        inline && (pageShown ? "bg-background" : "bg-sidebar"),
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
            isolate flex min-h-0 w-full flex-1 flex-col bg-sidebar
            max-md:absolute max-md:inset-0 max-md:pane-layer
            md:settings-rail-compact md:flex-none
            lg:settings-rail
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
        {inline ? (
          <div
            className="
              flex shrink-0 items-center
              max-lg:tab-header
            "
          >
            <h2 className="text-2xl font-semibold tracking-tight">
              {t("settings.title")}
            </h2>
          </div>
        ) : (
          <div
            className="
              flex settings-bar shrink-0 items-center px-6 pr-16
              md:px-5
            "
          >
            <DialogTitle
              className="
                text-xl
                md:text-lg
              "
            >
              {t("settings.title")}
            </DialogTitle>
          </div>
        )}
        <div
          className="
            shrink-0 px-4 pb-1
            md:px-3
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
                  bg-sidebar-raised pl-10
                  hover:bg-sidebar-raised
                  focus-visible:bg-sidebar-raised
                  max-lg:text-lg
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
              className="flex flex-col gap-4"
            >
              {listHeader}
              {groupsOf(sections).map(([group, members]) => (
                <RailGroup
                  key={group}
                  name={group}
                  label={
                    members.length === 1
                      ? members[0]?.subpages?.label
                      : undefined
                  }
                >
                  {members.map((section) =>
                    section.subpages === undefined ? (
                      <li key={section.id}>
                        <RailEntry
                          entry={sectionEntry(section)}
                          current={pageShown && section.id === shown?.id}
                          result={false}
                          onOpen={open}
                        />
                      </li>
                    ) : (
                      <RailPages
                        key={section.id}
                        section={section}
                        subpages={section.subpages}
                        expanded={expanded.has(section.id)}
                        current={
                          pageShown && section.id === shown?.id
                            ? (shownSubpage?.id ?? null)
                            : null
                        }
                        onToggle={() => {
                          const more = !expanded.has(section.id);
                          const first =
                            section.subpages?.entries[INITIAL_PAGES];
                          focusRequest.current = {
                            entry:
                              more && first !== undefined
                                ? subpageEntry(section, first).key
                                : section.id,
                            back: false,
                          };
                          setAllPages(section.id, more);
                        }}
                        onOpen={open}
                      />
                    ),
                  )}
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
                max-md:rounded-xl max-md:bg-sidebar-raised max-md:p-1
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
            edge-back-over flex min-h-0 min-w-0 flex-1 flex-col
            data-edge-back:shadow-md
            max-md:absolute max-md:inset-0 max-md:edge-top max-md:edge-right
            max-md:edge-bottom max-md:edge-left max-md:bg-background
            max-md:pane-layer
          `,
          inline && "md:edge-top md:edge-right",
          closed && "pane-away",
        )}
      >
        <div
          className={cn(
            "flex shrink-0 items-center",
            inline
              ? `
                max-md:pane-header
                md:settings-bar md:px-6
              `
              : `
                settings-bar gap-1 px-2 pr-16
                md:px-6 md:pr-16
              `,
          )}
        >
          <Button
            variant="ghost"
            size={inline ? "icon" : "sm"}
            aria-label={t("settings.back")}
            onClick={() => {
              back(false);
            }}
            className={cn(
              `
                text-foreground
                md:hidden
              `,
              inline ? "max-md:pane-back" : "gap-0.5 pr-3 pl-1 text-sm",
            )}
          >
            <ChevronLeftIcon aria-hidden="true" className="size-5" />
            {inline ? null : t("settings.title")}
          </Button>
          <span
            aria-hidden="true"
            className={cn(
              `
                min-w-0 truncate text-base font-semibold transition-opacity
                duration-150 ease-standard
              `,
              scrolled ? "opacity-100" : "opacity-0",
            )}
          >
            {shownSubpage?.title ?? shown?.title}
          </span>
        </div>
        {shown === undefined || !opened ? null : (
          <div
            ref={scrollRef}
            data-slot="settings-scroll"
            tabIndex={-1}
            onScroll={(event) => {
              setScrolled(event.currentTarget.scrollTop > TITLE_SCROLL);
            }}
            className="
              min-h-0 flex-1 settings-scroll overflow-y-auto overscroll-contain
              px-4 pt-1
              focus:outline-none
              max-md:scroll-bottom
              md:px-6 md:pb-6
            "
          >
            <SettingsJumpContext value={jumps}>
              {shown.subpages === undefined ? (
                children(shown.id)
              ) : shownSubpage === undefined ? (
                <p className="py-10 text-center text-sm text-muted-foreground">
                  {shown.subpages.loading === true
                    ? t("common.loading")
                    : shown.subpages.entries.length === 0
                      ? shown.subpages.empty
                      : t("settings.unavailable")}
                </p>
              ) : (
                children(shown.id, shownSubpage.id)
              )}
            </SettingsJumpContext>
          </div>
        )}
      </div>
      {inline ? null : (
        <div
          className="
            absolute top-2 right-2 z-sticky flex
            max-md:edge-top max-md:edge-right
            pointer-coarse:top-0 pointer-coarse:right-0
          "
        >
          <DialogClose ref={closeRef} asChild>
            <Button variant="ghost" size="icon" aria-label={t("common.close")}>
              <XIcon aria-hidden="true" className="size-4" />
            </Button>
          </DialogClose>
        </div>
      )}
    </div>
  );
}

function RailGroup({
  name,
  label,
  children,
}: {
  readonly name: string;
  readonly label: string | undefined;
  readonly children: ReactNode;
}) {
  return (
    <div className="flex flex-col gap-1">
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
        aria-label={label ?? (name === "" ? undefined : name)}
        className="
          flex flex-col gap-0.5
          max-md:rounded-xl max-md:bg-sidebar-raised max-md:p-1
        "
      >
        {children}
      </ul>
    </div>
  );
}

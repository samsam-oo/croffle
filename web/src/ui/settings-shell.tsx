import {
  ChevronLeftIcon,
  ChevronRightIcon,
  SearchIcon,
  XIcon,
  type LucideIcon,
} from "lucide-react";
import {
  useEffect,
  useId,
  useLayoutEffect,
  useRef,
  useState,
  useSyncExternalStore,
  type KeyboardEvent,
  type ReactNode,
} from "react";

import { Button } from "./button";
import { cn } from "./cn";
import {
  DialogClose,
  DialogDescription,
  DialogTitle,
  SettingsDialogContent,
} from "./dialog";
import { Input } from "./input";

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
 * The pages of a section that has one per thing, such as one per bot. The
 * section's rail entry then opens and closes a nested list of them instead
 * of opening a page, and choosing one shows the section's page for it.
 */
export interface SettingsShellSubpages {
  /** The accessible name of the nested list, such as "Bots". */
  readonly label: string;
  /** Shown in place of the list when there are no pages, and as the page. */
  readonly empty: string;
  /** The page a search result opens; the first when absent or missing. */
  readonly preferredId?: number | undefined;
  /**
   * Whether `entries` and `preferredId` are still to come: until then a page
   * not in the list is loading, not missing, and none is chosen for a place
   * that names only the section.
   */
  readonly loading?: boolean | undefined;
  readonly entries: readonly SettingsShellSubpage[];
}

/** A page of Settings: a section, or one of the pages it has of its own. */
export interface SettingsShellPlace {
  readonly section: string;
  readonly subpage: number | null;
}

/**
 * Shows another place, or the list with null: `push` when the user went
 * there, `replace` when it only names the page already shown.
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
  /** The ID of the section's page it opens, for a nested entry. */
  readonly subpage: number | null;
  readonly title: string;
  readonly crumb: string;
}

/**
 * Where focus goes once the next render has committed: the page, the
 * search, or a rail entry by key, either back from a page on a phone (the
 * rail scrolled back to where it was) or revealed by a search.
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
  readonly target: { readonly id: string } | null;
  /** Whether the place came from outside, such as with Back or Forward. */
  readonly moved: boolean;
}

/** The split layout starts at the `md` breakpoint. */
const WIDE = "(min-width: 48rem)";
const REDUCED_MOTION = "(prefers-reduced-motion: reduce)";
/** How long the highlight stays; matches the animation in tokens.css. */
const HIGHLIGHT_MS = 1600;
/** How long a search jump waits for a page that loads its rows later. */
const TARGET_WAIT_MS = 10_000;
/**
 * Scroll distance after which the page title moves into the toolbar: the
 * height of the page title, which starts right under the toolbar.
 */
const TITLE_SCROLL = 32;
const FOCUSABLE =
  'button:not(:disabled), [href], input:not(:disabled), select:not(:disabled), textarea:not(:disabled), [tabindex]:not([tabindex="-1"])';
/**
 * Shown for a section's page that was removed while chosen, instead of
 * another page of the section.
 */
const UNAVAILABLE = "This page is no longer available.";
const LOADING = "Loading…";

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

function samePlace(
  a: SettingsShellPlace | null,
  b: SettingsShellPlace | null,
): boolean {
  return a?.section === b?.section && a?.subpage === b?.subpage;
}

/** The key of the rail entry that opens `place`. */
function placeKey({ section, subpage }: SettingsShellPlace): string {
  return subpage === null ? section : `${section}#${String(subpage)}`;
}

function sectionEntry(section: SettingsShellSection): Entry {
  return {
    key: section.id,
    section,
    item: null,
    subpage: null,
    title: section.title,
    crumb: section.group,
  };
}

function subpageEntry(
  section: SettingsShellSection,
  subpage: SettingsShellSubpage,
): Entry {
  return {
    key: placeKey({ section: section.id, subpage: subpage.id }),
    section,
    item: null,
    subpage: subpage.id,
    title: subpage.title,
    crumb: section.title,
  };
}

/** The page a search opens: the preferred one if it exists, else the first. */
function preferred(subpages: SettingsShellSubpages): number | null {
  const { entries, preferredId } = subpages;
  return (
    (entries.find(({ id }) => id === preferredId) ?? entries[0])?.id ?? null
  );
}

/**
 * Settings search: every word must appear in a setting's title, keywords,
 * section, or group, and at least one in its own title or keywords, so a
 * section name alone lists the section rather than all of its settings.
 */
function search(
  sections: readonly SettingsShellSection[],
  query: string,
): Entry[] {
  const words = query.toLocaleLowerCase().split(/\s+/u).filter(Boolean);
  if (words.length === 0) {
    return [];
  }
  const all = (text: string) => {
    const haystack = text.toLocaleLowerCase();
    return words.every((word) => haystack.includes(word));
  };
  const some = (text: string) => {
    const haystack = text.toLocaleLowerCase();
    return words.some((word) => haystack.includes(word));
  };
  const results: Entry[] = [];
  for (const section of sections) {
    const place = `${section.title} ${section.group}`;
    const crumb = `${section.group} › ${section.title}`;
    const found: Entry[] = [];
    for (const item of section.items) {
      const own = `${item.title} ${item.keywords ?? ""}`;
      if (!some(own) || !all(`${own} ${place}`)) {
        continue;
      }
      found.push({
        key: `${section.id}/${item.id}`,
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
    if (all(place) && !duplicate) {
      results.push(sectionEntry(section));
    }
    results.push(...found);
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
  const described = result || count !== undefined;
  return (
    <button
      type="button"
      data-settings-entry={entry.key}
      aria-current={current ? (result ? "true" : "page") : undefined}
      aria-describedby={described ? detailId : undefined}
      onClick={() => {
        onOpen(entry);
      }}
      className={cn(
        ENTRY,
        `
          gap-3 text-base
          max-md:min-h-12
        `,
        result ? "py-2" : "py-1",
        current ? SELECTED : IDLE,
      )}
    >
      <Icon
        aria-hidden="true"
        className={cn(
          "size-4 shrink-0",
          current ? "text-foreground" : "text-muted-foreground",
        )}
      />
      {result ? (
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
      {count === undefined ? null : (
        <span
          id={detailId}
          aria-hidden="true"
          className="
            shrink-0 text-xs font-medium text-muted-foreground tabular-nums
          "
        >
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

/**
 * A section with pages of its own: a disclosure button, its chevron turned
 * down while open, over the indented list of the section's pages. Opening
 * and closing the list leaves the shown page as it is.
 */
function RailBranch({
  section,
  subpages,
  open,
  current,
  onToggle,
  onOpen,
}: {
  readonly section: SettingsShellSection;
  readonly subpages: SettingsShellSubpages;
  readonly open: boolean;
  /** The ID of the section's page shown, if one is. */
  readonly current: number | null;
  readonly onToggle: () => void;
  readonly onOpen: (entry: Entry) => void;
}) {
  const listId = useId();
  const countId = useId();
  const buttonRef = useRef<HTMLButtonElement>(null);
  const wasOpen = useRef(open);
  const Icon = section.icon;
  const { count } = section;
  const holdsCurrent = current !== null;

  // A list opened below the fold scrolls into view, as far as it can while
  // its disclosure stays in view.
  useLayoutEffect(() => {
    const opened = open && !wasOpen.current;
    wasOpen.current = open;
    const button = buttonRef.current;
    if (!opened || button === null) {
      return;
    }
    const rail = button.closest<HTMLElement>('[data-slot="settings-nav"]');
    const list = button.ownerDocument.getElementById(listId);
    if (rail === null || list === null) {
      return;
    }
    const railBox = rail.getBoundingClientRect();
    const hidden = list.getBoundingClientRect().bottom - railBox.bottom;
    const room = button.getBoundingClientRect().top - railBox.top;
    if (hidden > 0 && room > 0) {
      rail.scrollTop += Math.min(hidden, room);
    }
  }, [open, listId]);

  return (
    <>
      <button
        ref={buttonRef}
        type="button"
        data-settings-entry={section.id}
        data-settings-branch={section.id}
        aria-expanded={open}
        aria-controls={open ? listId : undefined}
        aria-describedby={count === undefined ? undefined : countId}
        onClick={onToggle}
        className={cn(
          ENTRY,
          `
            gap-3 py-1 text-base
            max-md:min-h-12
          `,
          IDLE,
          holdsCurrent && "font-semibold",
        )}
      >
        <Icon
          aria-hidden="true"
          className={cn(
            "size-4 shrink-0",
            holdsCurrent ? "text-foreground" : "text-muted-foreground",
          )}
        />
        <span className="min-w-0 flex-1 truncate">{section.title}</span>
        {count === undefined ? null : (
          <span
            id={countId}
            aria-hidden="true"
            className="
              shrink-0 text-xs font-medium text-muted-foreground tabular-nums
            "
          >
            {count}
          </span>
        )}
        <ChevronRightIcon
          aria-hidden="true"
          className={cn(
            `
              size-4 shrink-0 text-muted-foreground transition-transform
              duration-150 ease-standard
              motion-reduce:transition-none
            `,
            open && "rotate-90",
          )}
        />
      </button>
      {!open ? null : subpages.entries.length === 0 ? (
        <p
          id={listId}
          className="
            ml-6 px-3 py-2 text-sm text-muted-foreground
            max-md:px-4
          "
        >
          {subpages.loading === true ? LOADING : subpages.empty}
        </p>
      ) : (
        <ul
          id={listId}
          aria-label={subpages.label}
          className="flex flex-col gap-0.5 pt-0.5 pl-6"
        >
          {subpages.entries.map((subpage) => {
            const entry = subpageEntry(section, subpage);
            const selected = subpage.id === current;
            return (
              <li key={subpage.id}>
                <button
                  type="button"
                  data-settings-entry={entry.key}
                  data-settings-parent={section.id}
                  aria-current={selected ? "page" : undefined}
                  onClick={() => {
                    onOpen(entry);
                  }}
                  className={cn(
                    ENTRY,
                    `
                      gap-2 px-3 py-0.5 text-sm
                      max-md:min-h-10 max-md:px-4
                    `,
                    selected ? SELECTED : IDLE,
                  )}
                >
                  {subpage.icon === undefined ? null : (
                    <span aria-hidden="true" className="flex shrink-0">
                      {subpage.icon}
                    </span>
                  )}
                  <span className="min-w-0 flex-1 truncate">
                    {subpage.title}
                  </span>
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
        </ul>
      )}
    </>
  );
}

/**
 * The Settings window: a rail with search and the sections by group beside
 * the shown page, each scrolling on its own. Render it inside a `Dialog`; it
 * brings its own panel, the visible "Settings" title (the dialog's name), and
 * the close button. Its state lives inside the panel, which unmounts on
 * close, so every opening starts with an empty search.
 *
 * `place` is the page shown, null for the list (without a list beside it,
 * the first page), and `onPlaceChange` asks for another. Both together let
 * the caller keep the place, such as in the address; a place it changes by
 * itself, as Back does, shows without remounting the page pane. A field left
 * that way is blurred first, like on a click, so its blur commit runs.
 * Without them every opening starts on the first page or the list.
 *
 * From `md` up it is a 960×680 window with the first section shown. Below
 * `md` it is a full-screen list that opens one page at a time, with "Back to
 * settings" returning to the list where it was scrolled and to the entry
 * used. Opened with a `place` it starts on that page instead, on every
 * width, with focus on the page's title. Search (also Ctrl+F or ⌘F) matches
 * setting titles and keywords; opening a result shows its page, scrolls to
 * the element whose DOM id is the item's id (waiting for it when the page
 * loads it later), highlights it briefly, and focuses its first control.
 *
 * A section with `subpages` (such as one page per bot) is a disclosure in
 * the rail, closed at first, that opens and closes the indented list of its
 * pages without changing the page shown. Choosing one shows the section's
 * page for it: `children(id, subpageId)` keeps the section's ID, so the page
 * stays mounted from one subpage to the next. A search result in such a
 * section opens the preferred page and the list; the section's own result
 * opens the list instead, clearing the search. A chosen page that is removed
 * is never replaced by another of the section.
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
}: {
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
  return (
    <SettingsDialogContent
      ref={contentRef}
      aria-describedby={descriptionId}
      onOpenAutoFocus={(event) => {
        // Desktop starts in search; a phone keeps its keyboard closed.
        event.preventDefault();
        const body = contentRef.current?.querySelector<HTMLElement>(
          '[data-slot="settings-body"]',
        );
        let first: HTMLElement | null | undefined;
        if (body?.dataset["settingsStart"] === "page") {
          // Missing while the page is still loading.
          first = body.querySelector<HTMLElement>(
            '[data-slot="settings-page-title"]',
          );
        } else if (mediaMatches(WIDE, true)) {
          first = body?.querySelector<HTMLElement>("[data-settings-search]");
        }
        (first ?? body)?.focus();
      }}
      onEscapeKeyDown={(event) => {
        const { target: origin } = event;
        if (
          origin instanceof Element &&
          origin.closest("[data-settings-escape]") !== null
        ) {
          event.preventDefault();
          return;
        }
        const focused = document.activeElement;
        if (
          focused instanceof HTMLElement &&
          contentRef.current?.contains(focused) === true
        ) {
          focused.blur();
        }
      }}
    >
      <DialogDescription id={descriptionId} className="sr-only">
        Choose a section or search for a setting.
      </DialogDescription>
      {place === undefined ? (
        <OwnPlaceBody sections={sections}>{children}</OwnPlaceBody>
      ) : (
        <SettingsBody
          sections={sections}
          place={place}
          onPlaceChange={onPlaceChange}
        >
          {children}
        </SettingsBody>
      )}
    </SettingsDialogContent>
  );
}

/** Keeps the place itself, until the window closes. */
function OwnPlaceBody({
  sections,
  children,
}: {
  readonly sections: readonly SettingsShellSection[];
  readonly children: (id: string, subpageId?: number) => ReactNode;
}) {
  const [place, setPlace] = useState<SettingsShellPlace | null>(null);
  return (
    <SettingsBody sections={sections} place={place} onPlaceChange={setPlace}>
      {children}
    </SettingsBody>
  );
}

function SettingsBody({
  sections,
  place,
  onPlaceChange,
  children,
}: {
  readonly sections: readonly SettingsShellSection[];
  readonly place: SettingsShellPlace | null;
  readonly onPlaceChange: PlaceChange;
  readonly children: (id: string, subpageId?: number) => ReactNode;
}) {
  const wide = useWide();
  /** Where this opening started, which decides what is focused first. */
  const [start] = useState(place === null ? "list" : "page");
  const [view, setView] = useState<View>(() => ({
    place,
    page: place ?? { section: sections[0]?.id ?? "", subpage: null },
    entryKey: place === null ? null : placeKey(place),
    target: null,
    moved: false,
  }));
  /** The sections whose lists of pages, if they have one, are open. */
  const [branches, setBranches] = useState<ReadonlySet<string>>(
    () => new Set([view.page.section]),
  );
  const [query, setQuery] = useState("");
  const [scrolled, setScrolled] = useState(false);

  const searchRef = useRef<HTMLInputElement>(null);
  const railRef = useRef<HTMLDivElement>(null);
  const scrollRef = useRef<HTMLDivElement>(null);
  const railScroll = useRef(0);
  const focusRequest = useRef<FocusRequest | null>(null);
  /** The view whose focus was settled last. */
  const settledView = useRef(view);
  /** Back or Forward took the focus out of the page it was in. */
  const leftPage = useRef(false);
  const searchHintId = useId();

  /** Below md: the page is open instead of the list. */
  const detailOpen = view.place !== null;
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
  const shownSubpage = shown?.subpages?.entries.find(
    ({ id }) => id === subpage,
  );
  const pageShown = wide || detailOpen;
  const trimmed = query.trim();
  const results = trimmed === "" ? null : search(sections, trimmed);
  const firstResult = results?.[0];

  const setBranch = (id: string, open: boolean) => {
    setBranches((current) => {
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

  // A place not asked for below, such as from Back or a link. Those asked for
  // are already in the view when they arrive, in the same render.
  if (!samePlace(view.place, place)) {
    setView({
      place,
      page: place ?? view.page,
      entryKey: place === null ? view.entryKey : placeKey(place),
      target: null,
      moved: true,
    });
    if (place !== null) {
      setScrolled(false);
      setBranch(place.section, true);
    }
  }

  // Name the page shown: the first one where no list shows by itself, or the
  // one chosen for a section with pages of its own.
  useEffect(() => {
    if (shownSection === undefined || (place === null && !wide)) {
      return;
    }
    const named = { section: shownSection, subpage };
    if (!samePlace(place, named)) {
      onPlaceChange(named, "replace");
    }
  }, [place, wide, shownSection, subpage, onPlaceChange]);

  // Back and Forward leave a page without a click that would take the focus
  // out of its field and commit it. Capturing runs before the place changes.
  useEffect(() => {
    const leave = () => {
      if (place === null && railRef.current !== null) {
        railScroll.current = railRef.current.scrollTop;
      }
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
  }, [place]);

  const open = (entry: Entry) => {
    const { section, item } = entry;
    const { subpages } = section;
    if (subpages !== undefined && item === null && entry.subpage === null) {
      // The section's own search result: it has no page, so list its pages.
      const first = subpages.entries[0];
      setBranch(section.id, true);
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
    if (subpages !== undefined) {
      setBranch(section.id, true);
    }
    if (!detailOpen && railRef.current !== null) {
      railScroll.current = railRef.current.scrollTop;
    }
    if (section.id !== shownSection || chosen !== subpage) {
      setScrolled(false);
    }
    const next = { section: section.id, subpage: chosen };
    setView({
      place: next,
      page: next,
      entryKey: entry.key,
      target: item === null ? null : { id: item.id },
      moved: false,
    });
    if (!wide && item === null) {
      focusRequest.current = "page";
    }
    if (!samePlace(place, next)) {
      onPlaceChange(next, "push");
    }
  };

  const showList = (focus: FocusRequest) => {
    focusRequest.current = focus;
    setView({ ...view, place: null, moved: false });
    onPlaceChange(null, "push");
  };

  const back = () => {
    showList({ entry: entryKey ?? "", back: true });
  };

  const focusSearch = () => {
    if (pageShown && !wide) {
      showList("search");
      return;
    }
    searchRef.current?.focus();
    searchRef.current?.select();
  };

  // Focus moves after the layout it depends on has rendered.
  useLayoutEffect(() => {
    if (settledView.current !== view) {
      settledView.current = view;
      if (view.moved && (!wide || leftPage.current)) {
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
    const restore = request === "search" || request.back;
    if (restore && rail !== null) {
      rail.scrollTop = railScroll.current;
    }
    if (request === "search") {
      searchRef.current?.focus();
      searchRef.current?.select();
      return;
    }
    const entries = rail?.querySelectorAll<HTMLElement>(
      "[data-settings-entry]",
    );
    const used = [...(entries ?? [])].find(
      (element) => element.dataset["settingsEntry"] === request.entry,
    );
    (used ?? entries?.[0])?.focus({ preventScroll: restore });
  });

  // The page pane stays mounted across sections and their pages, so pages
  // that share state (such as the two AI pages) keep it; a change of page
  // starts at the top and fades the new page in instead of remounting.
  const shownId =
    shownSubpage === undefined
      ? shown?.id
      : `${shown?.id ?? ""}#${String(shownSubpage.id)}`;
  useLayoutEffect(() => {
    const scroller = scrollRef.current;
    if (scroller === null) {
      return;
    }
    scroller.scrollTop = 0;
    if (
      typeof scroller.animate === "function" &&
      !mediaMatches(REDUCED_MOTION, false)
    ) {
      // The values of --animate-fade-in in tokens.css.
      scroller.animate(
        { opacity: [0, 1] },
        { duration: 150, easing: "cubic-bezier(0, 0, 0.2, 1)" },
      );
    }
  }, [shownId]);

  // A search jump: find the setting (now or once it renders and is no longer
  // busy loading), then reveal it. A setting that never appears (a failed
  // load) stops the wait after TARGET_WAIT_MS.
  useEffect(() => {
    const scroller = scrollRef.current;
    if (target === null || scroller === null) {
      return;
    }
    let found: HTMLElement | null = null;
    let fade: number | undefined;
    const reveal = () => {
      const element = scroller.ownerDocument.getElementById(target.id);
      if (
        element === null ||
        !scroller.contains(element) ||
        element.getAttribute("aria-busy") === "true"
      ) {
        return false;
      }
      found = element;
      element.setAttribute("data-settings-highlight", "");
      if (typeof element.scrollIntoView === "function") {
        element.scrollIntoView({
          block: "center",
          behavior: mediaMatches(REDUCED_MOTION, false) ? "auto" : "smooth",
        });
      }
      focusTarget(element);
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
    const giveUp = window.setTimeout(() => {
      observer.disconnect();
    }, TARGET_WAIT_MS);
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
  }, [target]);

  const moveInRail = (event: KeyboardEvent<HTMLElement>) => {
    const entries = [
      ...(railRef.current?.querySelectorAll<HTMLElement>(
        "[data-settings-entry]",
      ) ?? []),
    ];
    const last = entries.length - 1;
    const index = entries.findIndex(
      (element) => element === document.activeElement,
    );
    const focused = entries[index];
    if (
      focused !== undefined &&
      (event.key === "ArrowRight" || event.key === "ArrowLeft")
    ) {
      // Right opens a section's list of pages, then enters it; Left leaves
      // a page for its section, then closes the list.
      const branch = focused.dataset["settingsBranch"];
      const parent = focused.dataset["settingsParent"];
      const right = event.key === "ArrowRight";
      if (branch !== undefined && right && branches.has(branch)) {
        const child = entries[index + 1];
        if (child?.dataset["settingsParent"] !== branch) {
          return;
        }
        child.focus();
      } else if (branch !== undefined && right !== branches.has(branch)) {
        setBranch(branch, right);
      } else if (parent !== undefined && !right) {
        entries
          .find((element) => element.dataset["settingsBranch"] === parent)
          ?.focus();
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
        ? "No results"
        : results.length === 1
          ? "1 result"
          : `${String(results.length)} results`;

  return (
    <div
      data-slot="settings-body"
      data-settings-start={start}
      tabIndex={-1}
      onKeyDown={(event) => {
        if (
          (event.metaKey || event.ctrlKey) &&
          !event.altKey &&
          !event.shiftKey &&
          event.key.toLowerCase() === "f"
        ) {
          event.preventDefault();
          focusSearch();
        }
      }}
      className="
        relative flex min-h-0 flex-1 flex-col
        focus:outline-none
        md:flex-row
      "
    >
      <div
        data-slot="settings-rail"
        className={cn(
          `
            flex min-h-0 w-full flex-1 flex-col bg-sidebar
            md:settings-rail-compact md:flex-none
            lg:settings-rail
          `,
          detailOpen && "max-md:hidden",
        )}
      >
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
            Settings
          </DialogTitle>
        </div>
        <div
          className="
            shrink-0 px-4 pb-2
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
              aria-label="Search settings"
              data-settings-search=""
              aria-keyshortcuts="Control+F Meta+F"
              aria-describedby={searchHintId}
              placeholder="Search"
              autoComplete="off"
              spellCheck={false}
              enterKeyHint="search"
              value={query}
              data-settings-escape={query === "" ? undefined : ""}
              onChange={(event) => {
                setQuery(event.target.value);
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
              className="
                bg-sidebar-raised pl-10
                hover:bg-sidebar-raised
                focus-visible:bg-sidebar-raised
              "
            />
          </div>
          <p id={searchHintId} role="status" className="sr-only">
            {resultsLabel}
          </p>
        </div>
        <div
          ref={railRef}
          data-slot="settings-nav"
          onKeyDown={moveInRail}
          className="
            min-h-0 flex-1 overflow-y-auto overscroll-contain px-4 pb-4
            md:px-3 md:pb-3
          "
        >
          {results === null ? (
            <nav aria-label="Settings sections" className="flex flex-col gap-4">
              {groupsOf(sections).map(([group, members]) => (
                <RailGroup key={group} name={group}>
                  {members.map((section) => (
                    <li key={section.id}>
                      {section.subpages === undefined ? (
                        <RailEntry
                          entry={sectionEntry(section)}
                          current={pageShown && section.id === shown?.id}
                          result={false}
                          onOpen={open}
                        />
                      ) : (
                        <RailBranch
                          section={section}
                          subpages={section.subpages}
                          open={branches.has(section.id)}
                          current={
                            pageShown && section.id === shown?.id
                              ? (shownSubpage?.id ?? null)
                              : null
                          }
                          onToggle={() => {
                            setBranch(section.id, !branches.has(section.id));
                          }}
                          onOpen={open}
                        />
                      )}
                    </li>
                  ))}
                </RailGroup>
              ))}
            </nav>
          ) : results.length === 0 ? (
            <p
              className="
                px-2 py-6 text-center text-sm wrap-break-word
                text-muted-foreground
              "
            >
              No settings match “{trimmed}”.
            </p>
          ) : (
            <ul
              aria-label="Search results"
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
        data-slot="settings-detail"
        className={cn(
          "flex min-h-0 min-w-0 flex-1 flex-col",
          !detailOpen && "max-md:hidden",
        )}
      >
        <div
          className="
            flex settings-bar shrink-0 items-center gap-1 px-2 pr-16
            md:px-6 md:pr-16
          "
        >
          <Button
            variant="ghost"
            size="sm"
            aria-label="Back to settings"
            onClick={back}
            className="
              gap-0.5 pr-3 pl-1 text-sm text-foreground
              md:hidden
            "
          >
            <ChevronLeftIcon aria-hidden="true" className="size-5" />
            Settings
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
        {shown === undefined ? null : (
          <div
            ref={scrollRef}
            data-slot="settings-scroll"
            tabIndex={-1}
            onScroll={(event) => {
              setScrolled(event.currentTarget.scrollTop > TITLE_SCROLL);
            }}
            className="
              min-h-0 flex-1 overflow-y-auto overscroll-contain px-4 pb-6
              focus:outline-none
              md:px-6
            "
          >
            {shown.subpages === undefined ? (
              children(shown.id)
            ) : shownSubpage === undefined ? (
              <p className="py-10 text-center text-sm text-muted-foreground">
                {shown.subpages.loading === true
                  ? LOADING
                  : shown.subpages.entries.length === 0
                    ? shown.subpages.empty
                    : UNAVAILABLE}
              </p>
            ) : (
              children(shown.id, shownSubpage.id)
            )}
          </div>
        )}
      </div>
      <DialogClose asChild>
        <Button
          variant="ghost"
          size="icon"
          aria-label="Close"
          className="
            absolute top-2 right-2 z-sticky
            pointer-coarse:top-0 pointer-coarse:right-0
          "
        >
          <XIcon aria-hidden="true" className="size-4" />
        </Button>
      </DialogClose>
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
  const labelId = useId();
  return (
    <div className="flex flex-col gap-1">
      <p
        id={labelId}
        className="
          px-2 text-xs font-medium text-muted-foreground
          max-md:px-4
        "
      >
        {name}
      </p>
      <ul
        aria-labelledby={labelId}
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

import {
  Clock,
  Dumbbell,
  Lightbulb,
  PawPrint,
  Plane,
  Search,
  Smile,
  Type,
  User,
  Utensils,
  type LucideIcon,
} from "lucide-react";
import {
  memo,
  useDeferredValue,
  useEffect,
  useId,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type ComponentProps,
  type KeyboardEvent,
  type RefObject,
} from "react";

import { t, useLocale, type PlainKey } from "../../i18n";
import { Button, cn, composes, LiveSearchInput } from "../../ui";
import { EMOJI_GROUPS, emojiByGroup, searchEmoji, type Emoji } from "./emoji";
import {
  emojiTone,
  recentEmoji,
  saveEmojiTone,
  TONES,
  type Tone,
} from "./emojiChoices";

/** What a cell shows, and what it is called. */
interface Cell {
  readonly emoji: string;
  readonly name: string;
}

interface Part {
  /** Unicode's number of the group, `recent`, or `found`. */
  readonly id: string;
  readonly label: PlainKey;
  readonly cells: readonly Cell[];
}

/** Each takes the list to one of its parts; the flags are below the signs. */
const TABS: readonly {
  readonly id: string;
  readonly label: PlainKey;
  readonly icon: LucideIcon;
}[] = [
  { id: "recent", label: "chat.emoji.recent", icon: Clock },
  { id: "0", label: "chat.emoji.smileys", icon: Smile },
  { id: "1", label: "chat.emoji.people", icon: User },
  { id: "3", label: "chat.emoji.nature", icon: PawPrint },
  { id: "4", label: "chat.emoji.food", icon: Utensils },
  { id: "5", label: "chat.emoji.travel", icon: Plane },
  { id: "6", label: "chat.emoji.activities", icon: Dumbbell },
  { id: "7", label: "chat.emoji.objects", icon: Lightbulb },
  { id: "8", label: "chat.emoji.symbolsAndFlags", icon: Type },
];

const TONE_NAMES = [
  "chat.emoji.tone.none",
  "chat.emoji.tone.light",
  "chat.emoji.tone.mediumLight",
  "chat.emoji.tone.medium",
  "chat.emoji.tone.mediumDark",
  "chat.emoji.tone.dark",
] as const satisfies readonly PlainKey[];

/** The hand that shows a skin tone. */
const HAND = "✋";

const inTone = ({ emoji, tones }: Emoji, tone: Tone): string =>
  tones[tone - 1] ?? emoji;

const GRID = '[data-slot="emoji-rows"]';

/** How many rows are drawn at once. */
const ROWS = 5;

/**
 * A few rows of the list. They are drawn once they come near, and until then
 * take the room they will need.
 */
const Rows = memo(function Rows({
  cells,
  columns,
  own,
  list,
  onPick,
}: {
  readonly cells: readonly Cell[];
  readonly columns: number;
  readonly own: ReadonlySet<string>;
  readonly list: RefObject<HTMLElement | null>;
  readonly onPick: (emoji: string) => void;
}) {
  useLocale();
  const grid = useRef<HTMLDivElement>(null);
  const [near, setNear] = useState(
    () => typeof IntersectionObserver === "undefined",
  );
  useLayoutEffect(() => {
    grid.current?.style.setProperty(
      "--emoji-rows",
      String(Math.ceil(cells.length / columns)),
    );
  }, [cells.length, columns]);
  useEffect(() => {
    const element = grid.current;
    if (near || element === null) return;
    const observer = new IntersectionObserver(
      (entries) => {
        if (entries.some(({ isIntersecting }) => isIntersecting)) setNear(true);
      },
      { root: list.current, rootMargin: "100% 0px" },
    );
    observer.observe(element);
    return () => {
      observer.disconnect();
    };
  }, [near, list]);
  return (
    <div
      ref={grid}
      data-slot="emoji-rows"
      className={cn(
        "grid emoji-rows justify-items-center",
        columns === 9 ? "grid-cols-9" : "grid-cols-8",
      )}
    >
      {near
        ? cells.map(({ emoji, name }) => (
            <Button
              key={emoji}
              variant="ghost"
              size="icon"
              tabIndex={-1}
              aria-label={name}
              aria-pressed={own.has(emoji)}
              title={name}
              className="
                emoji-button rounded-lg
                aria-pressed:bg-accent
                aria-pressed:hover:bg-accent
                aria-pressed:active:bg-accent
              "
              onClick={() => {
                onPick(emoji);
              }}
            >
              <span
                aria-hidden="true"
                className="
                  emoji-glyph text-xl
                  pointer-coarse:text-2xl
                "
              >
                {emoji}
              </span>
            </Button>
          ))
        : null}
    </div>
  );
});

/** One part of the list, under its name. */
const PartOfList = memo(function PartOfList({
  part: { id, label, cells },
  columns,
  ...rest
}: Omit<ComponentProps<typeof Rows>, "cells"> & { readonly part: Part }) {
  useLocale();
  const headingId = useId();
  const size = ROWS * columns;
  const blocks = useMemo(
    () =>
      Array.from({ length: Math.ceil(cells.length / size) }, (_, at) =>
        cells.slice(at * size, (at + 1) * size),
      ),
    [cells, size],
  );
  return (
    <section data-part={id} aria-labelledby={headingId}>
      <h3 id={headingId} className="px-1 py-2 text-xs text-muted-foreground">
        {t(label)}
      </h3>
      {blocks.map((some, at) => (
        // The same place in the list, whatever it holds.
        <Rows key={at} cells={some} columns={columns} {...rest} />
      ))}
    </section>
  );
});

/** What the arrow keys go to from `from` in the list, by what they show. */
function nextCell(
  list: HTMLElement,
  from: HTMLElement,
  key: string,
  columns: number,
): HTMLElement | undefined {
  const grids = Array.from(list.querySelectorAll<HTMLElement>(GRID));
  const grid = grids.findIndex((each) => each.contains(from));
  const cellsOf = (at: number) =>
    Array.from(grids[at]?.querySelectorAll<HTMLElement>("button") ?? []);
  const cells = cellsOf(grid);
  const at = cells.indexOf(from);
  const column = at % columns;
  const below = cellsOf(grid + 1);
  const above = cellsOf(grid - 1);
  switch (key) {
    case "ArrowRight":
      return cells[at + 1] ?? below[0];
    case "ArrowLeft":
      return cells[at - 1] ?? above.at(-1);
    case "ArrowDown":
      return (
        cells[at + columns] ??
        (at - column + columns < cells.length
          ? cells.at(-1)
          : (below[column] ?? below.at(-1)))
      );
    case "ArrowUp": {
      if (at >= columns) return cells[at - columns];
      const row = above.length - 1 - ((above.length - 1) % columns);
      return above[row + column] ?? above.at(-1);
    }
    case "Home":
      return cells[at - column];
    case "End":
      return cells[at - column + columns - 1] ?? cells.at(-1);
    default:
      return undefined;
  }
}

export interface EmojiPanelProps {
  readonly columns: 8 | 9;
  /** What the user has given already, which a press takes back. */
  readonly own: ReadonlySet<string>;
  readonly only: readonly string[] | undefined;
  readonly note: string | undefined;
  /** The search field, for the focus. */
  readonly search: RefObject<HTMLInputElement | null>;
  readonly onPick: (emoji: string) => void;
}

/**
 * The emoji to choose from: a search in English and Korean, those used last,
 * and all that this device draws, by group. `only` keeps it to a few, and
 * `note` says why. Loaded with the data when the picker first opens.
 */
export function EmojiPanel({
  columns,
  own,
  only,
  note,
  search,
  onPick,
}: EmojiPanelProps) {
  const locale = useLocale();
  const [query, setQuery] = useState("");
  const [tone, setTone] = useState(emojiTone);
  const [toning, setToning] = useState(false);
  // Those of now: what is picked here closes the picker.
  const [recent] = useState(recentEmoji);
  const [at, setAt] = useState<string | null>(null);
  const list = useRef<HTMLDivElement>(null);
  const asked = useDeferredValue(query.trim());

  const parts = useMemo<readonly Part[]>(() => {
    const cellOf = (emoji: Emoji): Cell => ({
      emoji: inTone(emoji, tone),
      name: emoji[locale],
    });
    const groups = emojiByGroup();
    const all = [...groups.values()].flat();
    const known = (emoji: string): readonly Cell[] =>
      all
        .filter((each) => each.emoji === emoji || each.tones.includes(emoji))
        .map((each) => ({ emoji, name: each[locale] }));
    if (asked !== "") {
      const found = searchEmoji(asked).map(cellOf);
      return [
        {
          id: "found",
          label: "chat.emoji.found",
          cells:
            only === undefined
              ? found
              : found.filter(({ emoji }) => only.includes(emoji)),
        },
      ];
    }
    if (only !== undefined) {
      return [
        { id: "0", label: "chat.react.group", cells: only.flatMap(known) },
      ];
    }
    const last = recent.flatMap(known);
    return [
      ...(last.length === 0
        ? []
        : [{ id: "recent", label: "chat.emoji.recent", cells: last } as const]),
      ...EMOJI_GROUPS.map(({ group, label }) => ({
        id: String(group),
        label,
        cells: (groups.get(group) ?? []).map(cellOf),
      })),
    ];
  }, [locale, asked, tone, only, recent]);

  const empty = parts.every(({ cells }) => cells.length === 0);
  const tabbed = only === undefined;
  const current = at ?? parts[0]?.id;

  const sectionOf = (id: string) =>
    list.current?.querySelector<HTMLElement>(`[data-part="${id}"]`);
  const follow = () => {
    const pane = list.current;
    if (pane === null) return;
    const shown = TABS.findLast(({ id }) => {
      const section = sectionOf(id);
      return (
        section !== null &&
        section !== undefined &&
        section.offsetTop <= pane.scrollTop + 8
      );
    });
    setAt(shown?.id ?? null);
  };
  const goTo = (id: string) => {
    const go = () => {
      const top = sectionOf(id)?.offsetTop;
      if (top !== undefined && list.current !== null) {
        list.current.scrollTop = top;
      }
    };
    if (query === "") go();
    else {
      setQuery("");
      // Once the groups are back in place of what was found.
      requestAnimationFrame(() => requestAnimationFrame(go));
    }
  };

  const onKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    const pane = list.current;
    const { target, key } = event;
    if (
      pane === null ||
      !(target instanceof HTMLElement) ||
      composes(event.nativeEvent)
    ) {
      return;
    }
    const inSearch = target === search.current;
    const first = pane.querySelector<HTMLElement>(`${GRID} button`);
    if (inSearch && key === "Enter" && !event.defaultPrevented) {
      event.preventDefault();
      if (query.trim() !== "" && !event.repeat) {
        const best = searchEmoji(query)
          .map((emoji) => inTone(emoji, tone))
          .find((emoji) => only?.includes(emoji) !== false);
        if (best !== undefined) onPick(best);
      }
      return;
    }
    const next = inSearch
      ? key === "ArrowDown"
        ? first
        : undefined
      : pane.contains(target)
        ? key === "ArrowUp" && target === first
          ? search.current
          : target === pane
            ? key === "ArrowDown"
              ? first
              : undefined
            : nextCell(pane, target, key, columns)
        : undefined;
    if (next === undefined || next === null) return;
    event.preventDefault();
    next.focus();
  };

  return (
    <div className="flex min-h-0 flex-1 flex-col" onKeyDown={onKeyDown}>
      <div className="flex shrink-0 items-center gap-1 px-3 pt-2 pb-1">
        <div className="relative flex min-w-0 flex-1 items-center">
          <Search
            aria-hidden="true"
            className="
              pointer-events-none absolute left-3 size-4 text-muted-foreground
            "
          />
          <LiveSearchInput
            ref={search}
            aria-label={t("chat.emoji.search")}
            placeholder={t("chat.emoji.search")}
            value={query}
            onChange={(event) => {
              setQuery(event.target.value);
              if (list.current !== null) list.current.scrollTop = 0;
            }}
            className="pl-8"
          />
        </div>
        {tabbed ? (
          <Button
            variant="ghost"
            size="icon"
            aria-label={t("chat.emoji.tone")}
            aria-expanded={toning}
            title={t("chat.emoji.tone")}
            onClick={() => {
              setToning(!toning);
            }}
          >
            <span aria-hidden="true" className="emoji-glyph text-lg">
              {toned(tone)}
            </span>
          </Button>
        ) : null}
      </div>
      {toning ? (
        <div
          role="group"
          aria-label={t("chat.emoji.tone")}
          className="flex shrink-0 justify-end px-3"
        >
          {TONES.map((each) => (
            <Button
              key={each}
              variant="ghost"
              size="icon"
              aria-label={t(TONE_NAMES[each])}
              aria-pressed={each === tone}
              className="
                rounded-lg
                aria-pressed:bg-accent
                aria-pressed:hover:bg-accent
                aria-pressed:active:bg-accent
              "
              onClick={() => {
                saveEmojiTone(each);
                setTone(each);
                setToning(false);
              }}
            >
              <span aria-hidden="true" className="emoji-glyph text-lg">
                {toned(each)}
              </span>
            </Button>
          ))}
        </div>
      ) : null}
      {note === undefined ? null : (
        <p className="shrink-0 px-4 py-2 text-sm text-muted-foreground">
          {note}
        </p>
      )}
      <div
        ref={list}
        role="group"
        aria-label={t("chat.emoji.title")}
        tabIndex={0}
        onScroll={follow}
        onFocus={({ currentTarget }) => {
          // Shift+Tab leaves the list from inside it, not to the list itself.
          if (!currentTarget.matches(":focus")) {
            currentTarget.tabIndex = -1;
          }
        }}
        onBlur={({ currentTarget }) => {
          currentTarget.tabIndex = 0;
        }}
        className="
          relative min-h-0 flex-1 overflow-y-auto overscroll-contain px-3 pb-2
          focus-visible:outline-2 focus-visible:outline-ring
        "
      >
        {empty ? (
          <p
            role="status"
            className="py-8 text-center text-sm text-muted-foreground"
          >
            {t("chat.emoji.none")}
          </p>
        ) : (
          parts.map((part) => (
            <PartOfList
              key={part.id}
              part={part}
              columns={columns}
              own={own}
              list={list}
              onPick={onPick}
            />
          ))
        )}
      </div>
      {tabbed ? (
        <div
          role="group"
          aria-label={t("chat.emoji.groups")}
          className="
            mx-3 flex shrink-0 justify-between border-t border-border py-1
          "
        >
          {TABS.map(({ id, label, icon: Icon }) => {
            const missing = id === "recent" && recent.length === 0;
            return (
              <Button
                key={id}
                variant="ghost"
                size="icon"
                aria-label={t(label)}
                aria-current={(asked === "" && id === current) || undefined}
                title={t(label)}
                disabled={missing}
                className="
                  emoji-tab min-w-0 rounded-lg
                  aria-current:bg-accent aria-current:text-accent-foreground
                "
                onClick={() => {
                  goTo(id);
                }}
              >
                <Icon aria-hidden="true" className="size-4" />
              </Button>
            );
          })}
        </div>
      ) : null}
    </div>
  );
}

function toned(tone: Tone): string {
  const hand = emojiByGroup()
    .get(1)
    ?.find(({ emoji }) => emoji === HAND);
  return hand === undefined ? HAND : inTone(hand, tone);
}

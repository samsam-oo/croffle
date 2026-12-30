import { ArrowDown, ArrowUp, GripVertical, Plus, X } from "lucide-react";
import {
  Fragment,
  useCallback,
  useEffect,
  useId,
  useRef,
  useState,
  type PointerEvent,
  type ReactNode,
} from "react";

import { t } from "../../i18n";
import { Button, SettingsGroup, cn } from "../../ui";
import { STEP_ROW } from "./BotStep";

/** `list` with the entry at `from` moved to `to`. */
function moved<T>(list: readonly T[], from: number, to: number): T[] {
  const next = [...list];
  const [entry] = next.splice(from, 1);
  if (entry !== undefined) {
    next.splice(to, 0, entry);
  }
  return next;
}

/** A row being dragged by its handle, and where it would land. */
interface Drag {
  readonly from: number;
  readonly to: number;
  /** Vertical centers of the rows when the drag began, in order. */
  readonly centers: readonly number[];
}

/** Where the focus goes in one list, by selectors inside it. */
export interface OrderFocus {
  /** The DOM ID of the list. */
  readonly id: string;
  /** Focuses, after the next render, the first match that is enabled. */
  readonly refocus: (selectors: readonly string[]) => void;
}

export function useOrderFocus(): OrderFocus {
  const id = useId();
  const wanted = useRef<readonly string[] | null>(null);

  useEffect(() => {
    const selectors = wanted.current;
    if (selectors === null) {
      return;
    }
    wanted.current = null;
    const group = document.getElementById(id);
    for (const selector of selectors) {
      const target = group?.querySelector<HTMLElement>(selector);
      if (target?.matches(":disabled") === false) {
        target.focus();
        return;
      }
    }
  });

  const refocus = useCallback((selectors: readonly string[]) => {
    wanted.current = selectors;
  }, []);
  return { id, refocus };
}

/** What a list gives each of its cards. */
export interface CardFrame {
  /** Its place, from 1. */
  readonly number: number;
  /** Being dragged. */
  readonly lifted: boolean;
  /** The drag handle, its empty place, or null. */
  readonly grip: ReactNode;
  readonly actions: ReactNode;
}

/**
 * The drag handle's place at the start of a card's header line. Small
 * touch screens leave it out for room, where the Move buttons reorder.
 */
const GRIP_SLOT = `
  -ml-1 flex h-8 w-6 shrink-0 items-center justify-center
  pointer-coarse:h-11 pointer-coarse:w-8
  pointer-coarse:max-sm:hidden
`;

/**
 * An order of accounts, numbered and tried top to bottom, as cards that are
 * dragged by their handle or moved with their buttons, removed, and added
 * with the button below them. Every change goes to `onChange` as the whole
 * new order. The only entry has no Remove, so an order never becomes empty
 * here.
 */
export function OrderList<T>({
  focus: { id, refocus },
  label,
  entries,
  card,
  onChange,
  adding,
  onAbandon,
  add,
}: {
  readonly focus: OrderFocus;
  readonly label: string;
  readonly entries: readonly T[];
  /** The card of the entry at `index`; an `OrderCard` given `frame`. */
  readonly card: (entry: T, index: number, frame: CardFrame) => ReactNode;
  readonly onChange: (next: readonly T[]) => void;
  /** The card of an entry not in the order yet, or null. */
  readonly adding: ((frame: CardFrame) => ReactNode) | null;
  readonly onAbandon: () => void;
  /** The button that starts one; null where nothing can be added. */
  readonly add: {
    readonly label: string;
    readonly disabled: boolean;
    /** Why there is nothing more to add, or null. */
    readonly note: string | null;
    readonly onStart: () => void;
  } | null;
}) {
  const [drag, setDrag] = useState<Drag | null>(null);
  const places = entries.map((_, index) => index);
  const preview = drag === null ? places : moved(places, drag.from, drag.to);

  const start = (event: PointerEvent<HTMLSpanElement>, from: number) => {
    if (event.button !== 0) {
      return;
    }
    event.preventDefault();
    event.currentTarget.setPointerCapture(event.pointerId);
    // The card of an entry being added comes after all of these.
    const cards = event.currentTarget.closest("ol")?.children;
    const centers = places.map((index) => {
      const rect = cards?.[index]?.getBoundingClientRect();
      return rect === undefined ? 0 : rect.top + rect.height / 2;
    });
    setDrag({ from, to: from, centers });
  };
  const follow = (event: PointerEvent<HTMLSpanElement>) => {
    if (drag === null) {
      return;
    }
    // Rows the pointer passed, measured where they stood at the start.
    const to = drag.centers.filter(
      (center, index) => index !== drag.from && center < event.clientY,
    ).length;
    if (to !== drag.to) {
      setDrag({ ...drag, to });
    }
  };
  const drop = () => {
    if (drag !== null && drag.to !== drag.from) {
      onChange(moved(entries, drag.from, drag.to));
    }
    setDrag(null);
  };
  const move = (index: number, up: boolean) => {
    const to = up ? index - 1 : index + 1;
    const number = String(to + 1);
    // At either end the button is disabled; the other one keeps the focus.
    refocus([
      `[data-move="${number}-${up ? "up" : "down"}"]`,
      `[data-move="${number}-${up ? "down" : "up"}"]`,
    ]);
    onChange(moved(entries, index, to));
  };
  const remove = (index: number) => {
    const next = entries.filter((_, at) => at !== index);
    refocus([
      `[data-account="${String(Math.min(index, next.length - 1) + 1)}"]`,
    ]);
    onChange(next);
  };

  /** Entries can be dragged or moved only when there is more than one. */
  const reorder = entries.length > 1;
  /**
   * Every card keeps the grip's place while there are several, so an entry
   * being added lines up with the saved ones and nothing shifts once saved.
   */
  const gripSlot = entries.length + (adding === null ? 0 : 1) > 1;
  const emptySlot = gripSlot ? (
    <span aria-hidden="true" className={cn(GRIP_SLOT)} />
  ) : null;
  const addingNumber = entries.length + 1;

  return (
    <SettingsGroup id={id} layout="list">
      {entries.length === 0 && adding === null ? null : (
        <ol aria-label={label} className="flex flex-col gap-2">
          {preview.map((index, position) => {
            const entry = entries[index];
            if (entry === undefined) {
              return null;
            }
            const number = position + 1;
            const dragged = drag?.from === index;
            return (
              // By place, not by entry, so a control keeps its focus when its
              // entry changes; moves refocus explicitly.
              <Fragment key={position}>
                {card(entry, index, {
                  number,
                  lifted: dragged,
                  grip: reorder ? (
                    <span
                      aria-hidden="true"
                      title={t("ai.order.drag")}
                      className={cn(
                        GRIP_SLOT,
                        `
                          cursor-grab touch-none rounded-md
                          text-muted-foreground transition-colors duration-150
                          ease-standard
                          hover:bg-muted hover:text-foreground
                          active:cursor-grabbing
                        `,
                        dragged && "cursor-grabbing text-foreground",
                      )}
                      onPointerDown={(event) => {
                        start(event, index);
                      }}
                      onPointerMove={follow}
                      onPointerUp={drop}
                      onPointerCancel={() => {
                        setDrag(null);
                      }}
                    >
                      <GripVertical className="size-4" />
                    </span>
                  ) : (
                    emptySlot
                  ),
                  // The only entry has no Remove: an order always keeps one.
                  actions: reorder ? (
                    <>
                      <Button
                        variant="ghost"
                        size="icon"
                        data-move={`${String(number)}-up`}
                        aria-label={t("ai.order.moveUp.label", { number })}
                        title={t("ai.order.moveUp")}
                        disabled={position === 0}
                        onClick={() => {
                          move(index, true);
                        }}
                      >
                        <ArrowUp aria-hidden="true" className="size-4" />
                      </Button>
                      <Button
                        variant="ghost"
                        size="icon"
                        data-move={`${String(number)}-down`}
                        aria-label={t("ai.order.moveDown.label", { number })}
                        title={t("ai.order.moveDown")}
                        disabled={position === entries.length - 1}
                        onClick={() => {
                          move(index, false);
                        }}
                      >
                        <ArrowDown aria-hidden="true" className="size-4" />
                      </Button>
                      <Button
                        variant="ghost"
                        size="icon"
                        aria-label={t("ai.order.remove.label", { number })}
                        title={t("ai.order.remove")}
                        onClick={() => {
                          remove(index);
                        }}
                      >
                        <X aria-hidden="true" className="size-4" />
                      </Button>
                    </>
                  ) : null,
                })}
              </Fragment>
            );
          })}
          {adding?.({
            number: addingNumber,
            lifted: false,
            grip: emptySlot,
            actions: (
              <Button
                variant="ghost"
                size="icon"
                aria-label={t("ai.order.remove.label", {
                  number: addingNumber,
                })}
                title={t("ai.order.remove")}
                onClick={() => {
                  onAbandon();
                  refocus(["[data-add]"]);
                }}
              >
                <X aria-hidden="true" className="size-4" />
              </Button>
            ),
          })}
        </ol>
      )}
      {/* The entry being added is the one place to finish adding. */}
      {adding === null && add !== null ? (
        <div className="flex flex-wrap items-center gap-x-3 gap-y-1">
          <Button
            data-add
            className="max-lg:text-base"
            variant="secondary"
            disabled={add.disabled}
            onClick={() => {
              add.onStart();
              refocus([`[data-account="${String(addingNumber)}"]`]);
            }}
          >
            <Plus aria-hidden="true" className="size-4" />
            {add.label}
          </Button>
          {add.note === null ? null : (
            <span
              className="
                text-sm text-muted-foreground
                max-lg:text-base
              "
            >
              {add.note}
            </span>
          )}
        </div>
      ) : null}
    </SettingsGroup>
  );
}

/**
 * One entry of an order as a card on a three-column grid. The header line
 * holds its place (drag handle, number, "Primary" or "Fallback"), the
 * account button from `lg` up (on mobile it takes the next row, for room),
 * and the actions flush right. Under it, each a row of `STEP_ROW`: the
 * account tray when open, the `children`, and notes. In the DOM the actions
 * come last, so the account is the card's first control.
 */
export function OrderCard({
  number,
  lifted,
  grip,
  actions,
  account,
  note = null,
  alert = null,
  children,
}: CardFrame & {
  /** The `AccountPicker`. */
  readonly account: ReactNode;
  /** A quiet line under the rest, or null. */
  readonly note?: string | null;
  /** Why the entry cannot be saved yet, or null. */
  readonly alert?: string | null;
  readonly children?: ReactNode;
}) {
  const primary = number === 1;
  return (
    <li
      className={cn(
        `
          grid step-columns items-center gap-x-1 gap-y-2 rounded-xl
          bg-surface-raised p-2 transition-shadow duration-150 ease-standard
        `,
        lifted && "shadow-md",
      )}
    >
      <span
        className="
          col-start-1 row-start-1 flex min-w-0 items-center gap-1
          max-lg:col-span-2 max-lg:flex-wrap
        "
      >
        {grip}
        <span
          aria-hidden="true"
          className={cn(
            `
              flex size-6 shrink-0 items-center justify-center rounded-full
              text-xs font-semibold tabular-nums
            `,
            primary
              ? "bg-primary text-primary-foreground"
              : "bg-muted text-muted-foreground",
          )}
        >
          {number}
        </span>
        {/* Keep desktop columns aligned regardless of the entry's role. */}
        <span
          className="
            px-1 text-base font-medium wrap-anywhere text-muted-foreground
            lg:w-16 lg:shrink-0 lg:text-xs
          "
        >
          {t(primary ? "ai.order.primary" : "ai.order.fallback")}
        </span>
      </span>
      {account}
      {children}
      {note === null ? null : (
        <p
          className={cn(
            STEP_ROW,
            `
              px-1 text-base text-muted-foreground
              lg:text-sm
            `,
          )}
        >
          {note}
        </p>
      )}
      {alert === null ? null : (
        <p
          role="alert"
          className={cn(
            STEP_ROW,
            `
              px-1 text-base text-destructive
              lg:text-sm
            `,
          )}
        >
          {alert}
        </p>
      )}
      <div className="col-start-3 row-start-1 flex items-center">{actions}</div>
    </li>
  );
}

import { ArrowDown, ArrowUp, GripVertical } from "lucide-react";
import { useEffect, useRef, useState, type PointerEvent } from "react";

import { useT } from "../../../i18n";
import { Button, cn } from "../../../ui";
import { PlainText } from "../PlainText";
import { picksOf, type WidgetProps } from "./widget";

/** A row being dragged by its handle, and where it would land. */
interface Drag {
  readonly from: number;
  readonly to: number;
  /** Vertical centers of the rows when the drag began, in order. */
  readonly centers: readonly number[];
}

/** What just became of the order, for a screen reader. */
type Change =
  | "set"
  | {
      readonly option: string;
      readonly place: string;
      readonly total: string;
    };

/** `ids` with the entry at `from` moved to `to`. */
function moved(ids: readonly string[], from: number, to: number): string[] {
  const next = [...ids];
  next.splice(to, 0, ...next.splice(from, 1));
  return next;
}

/**
 * Options to put in order, by dragging a handle or with the Move buttons.
 * The order they come in is no answer until it is changed or confirmed.
 */
export function RankingInput({ question, answer, onChange }: WidgetProps) {
  const t = useT();
  const options = question.options ?? [];
  const picks = picksOf(answer);
  const confirmed = picks.length === options.length && picks.length > 0;
  const order = confirmed ? picks : options.map(({ id }) => id);
  const known = new Map(options.map((option) => [option.id, option]));
  const [drag, setDrag] = useState<Drag | null>(null);
  const [said, setSaid] = useState<Change | null>(null);
  const list = useRef<HTMLOListElement>(null);
  /**
   * Rows by place. They are keyed by place, not by option, so the handle
   * that holds the pointer stays in the page while the rows change around it.
   */
  const rows = useRef(new Map<number, HTMLLIElement>());
  /** Where focus goes after the next render, first match that is enabled. */
  const refocus = useRef<readonly string[] | null>(null);

  useEffect(() => {
    const selectors = refocus.current;
    refocus.current = null;
    for (const selector of selectors ?? []) {
      const target = list.current?.querySelector<HTMLElement>(selector);
      if (target?.matches(":disabled") === false) {
        target.focus();
        return;
      }
    }
  });

  const change = (from: number, to: number) => {
    const next = moved(order, from, to);
    setSaid({
      option: known.get(next[to] ?? "")?.label ?? "",
      place: String(to + 1),
      total: String(next.length),
    });
    onChange({ state: "answered", options: next });
  };
  const move = (from: number, up: boolean) => {
    const to = up ? from - 1 : from + 1;
    // At either end the button is disabled; the other one keeps the focus.
    refocus.current = [
      `[data-move="${String(to)}-${up ? "up" : "down"}"]`,
      `[data-move="${String(to)}-${up ? "down" : "up"}"]`,
    ];
    change(from, to);
  };

  const start = (event: PointerEvent<HTMLSpanElement>, from: number) => {
    if (event.button !== 0 || drag !== null) {
      return;
    }
    event.preventDefault();
    event.currentTarget.setPointerCapture(event.pointerId);
    const centers = order.map((_, index) => {
      const rect = rows.current.get(index)?.getBoundingClientRect();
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
      change(drag.from, drag.to);
    }
    setDrag(null);
  };

  const preview = drag === null ? order : moved(order, drag.from, drag.to);
  return (
    <div className="flex min-w-0 flex-col gap-2">
      <ol
        ref={list}
        tabIndex={-1}
        aria-label={question.title}
        className="
          flex min-w-0 flex-col gap-1 rounded-lg
          focus-visible:outline-2 focus-visible:outline-offset-2
          focus-visible:outline-ring
        "
      >
        {preview.map((id, index) => {
          const option = known.get(id);
          if (option === undefined) {
            return null;
          }
          const { label, description } = option;
          const place = String(index);
          const dragged = drag?.to === index;
          return (
            <li
              key={index}
              ref={(row) => {
                if (row !== null) {
                  rows.current.set(index, row);
                }
                return () => {
                  rows.current.delete(index);
                };
              }}
              className={cn(
                "flex min-w-0 items-center gap-2 rounded-lg px-2 py-1",
                dragged ? "bg-accent" : "bg-input",
              )}
            >
              <span
                aria-hidden="true"
                title={t("chatAsking.ranking.drag")}
                className={cn(
                  `
                    flex h-8 w-6 shrink-0 cursor-grab touch-none items-center
                    justify-center rounded-md text-muted-foreground
                    transition-colors duration-150 ease-standard select-none
                    hover:bg-muted hover:text-foreground
                    active:cursor-grabbing
                    pointer-coarse:h-11 pointer-coarse:w-10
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
              <span
                aria-hidden="true"
                className="
                  w-5 shrink-0 text-right text-sm text-muted-foreground
                  tabular-nums
                "
              >
                {index + 1}
              </span>
              <div className="flex min-w-0 flex-1 flex-col wrap-anywhere">
                <span className="text-base text-foreground">
                  <PlainText text={label} />
                </span>
                {description === undefined ? null : (
                  <span
                    className="
                      text-xs whitespace-pre-wrap text-muted-foreground
                    "
                  >
                    <PlainText text={description} />
                  </span>
                )}
              </div>
              <div className="flex shrink-0">
                <Button
                  variant="ghost"
                  size="icon"
                  data-move={`${place}-up`}
                  aria-label={t("chatAsking.ranking.upOf", { option: label })}
                  title={t("chatAsking.ranking.up")}
                  disabled={index === 0}
                  onClick={() => {
                    move(index, true);
                  }}
                >
                  <ArrowUp aria-hidden="true" className="size-4" />
                </Button>
                <Button
                  variant="ghost"
                  size="icon"
                  data-move={`${place}-down`}
                  aria-label={t("chatAsking.ranking.downOf", { option: label })}
                  title={t("chatAsking.ranking.down")}
                  disabled={index === order.length - 1}
                  onClick={() => {
                    move(index, false);
                  }}
                >
                  <ArrowDown aria-hidden="true" className="size-4" />
                </Button>
              </div>
            </li>
          );
        })}
      </ol>
      <p role="status" className="sr-only">
        {said === null
          ? null
          : said === "set"
            ? t("chatAsking.ranking.set")
            : t("chatAsking.ranking.moved", said)}
      </p>
      {confirmed ? null : (
        <Button
          variant="outline"
          size="sm"
          className="self-start"
          onClick={() => {
            setSaid("set");
            onChange({ state: "answered", options: order });
            // The button goes away with this answer.
            list.current?.focus();
          }}
        >
          {t("chatAsking.ranking.use")}
        </Button>
      )}
    </div>
  );
}

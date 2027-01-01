import { Check, Copy } from "lucide-react";
import { use, type ReactNode } from "react";

import { useT } from "../../i18n";
import { Button, cn, Tooltip, useCopy } from "../../ui";
import { Writing } from "./CodeBlock";

/** Marks on which sides of `box` more of its table lies. */
function track(box: HTMLDivElement): () => void {
  const around = box.parentElement;
  const mark = () => {
    const left = box.scrollLeft;
    around?.toggleAttribute("data-before", left > 1);
    around?.toggleAttribute(
      "data-after",
      left + box.clientWidth < box.scrollWidth - 1,
    );
  };
  box.addEventListener("scroll", mark, { passive: true });
  // The page may get narrower, and a message being written adds cells.
  const sizes =
    typeof ResizeObserver === "undefined" ? null : new ResizeObserver(mark);
  sizes?.observe(box);
  if (box.firstElementChild !== null) sizes?.observe(box.firstElementChild);
  return () => {
    box.removeEventListener("scroll", mark);
    sizes?.disconnect();
  };
}

/**
 * A table of a message, `children` as its table element, drawn as a sheet:
 * lines around every cell, and its rows numbered. Wide and tall tables scroll
 * in their own viewport instead of widening or filling the page, past their
 * head and the numbers, which stay. A shadow tells on which side there is more.
 */
export function TableBlock({ children }: { readonly children: ReactNode }) {
  return (
    <div className="markdown-sheet my-1">
      <div
        ref={track}
        data-slot="markdown-table-scroll"
        tabIndex={0}
        className="
          markdown-table-scroll overflow-auto overscroll-x-contain
          focus-visible:outline-2 focus-visible:outline-offset-2
          focus-visible:outline-ring
        "
      >
        {children}
      </div>
    </div>
  );
}

/**
 * The cell over the numbers of the rows, whose button runs `copy`, which tells
 * whether that worked. Its room is there from the start, so nothing moves once
 * the button shows: a table that is not `closed` could still grow, so it has
 * none while the message is written.
 */
export function TableCorner({
  closed,
  copy,
}: {
  readonly closed: boolean;
  /** Called right in the click, which browsers ask for. */
  readonly copy: () => Promise<boolean>;
}) {
  const writing = use(Writing);
  return <td>{closed || !writing ? <CopyTable copy={copy} /> : null}</td>;
}

function CopyTable({ copy }: { readonly copy: () => Promise<boolean> }) {
  // What `Markdown` draws is cached, so the language comes from here.
  const t = useT();
  const { copied, press, feedback } = useCopy(copy);
  const Icon = copied ? Check : Copy;
  return (
    <>
      <Tooltip
        label={t("chat.copy.table")}
        align="start"
        className="absolute inset-0"
      >
        {(trigger) => (
          <Button
            {...trigger}
            variant="ghost"
            className="
              sheet-corner
              hover:bg-current/10
              active:bg-current/20
            "
            onClick={press}
          >
            <Icon
              aria-hidden="true"
              className={cn("size-4", copied && "text-success")}
            />
          </Button>
        )}
      </Tooltip>
      {feedback}
    </>
  );
}

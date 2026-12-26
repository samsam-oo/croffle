import { Component, type RefObject } from "react";

import { sameArrangement, type Explorer, type RowKey } from "./explorer";

const REDUCED_MOTION = "(prefers-reduced-motion: reduce)";

interface Props {
  /** What scrolls the rows. */
  readonly list: RefObject<HTMLElement | null>;
  readonly explorer: Explorer;
  /** The row a finger holds up, whose copy is on the page. */
  readonly lifted: RowKey | null;
}

/** Where the rows showed just before a change of their arrangement. */
interface Before {
  /** The top of each line in the viewport, by its row or else itself. */
  readonly tops: ReadonlyMap<RowKey | Element, number>;
  /** The row a finger just let go of. */
  readonly landed: RowKey | null;
}

/** Each row's line in `list`, and the line that ends the pinned chats. */
function linesIn(list: HTMLElement): NodeListOf<HTMLElement> {
  return list.querySelectorAll<HTMLElement>(
    "[data-drop-line], [role=separator]",
  );
}

/** A row's key, by which it is known in another section as well. */
function keyOf(line: HTMLElement): RowKey | Element {
  return (
    line.querySelector<HTMLElement>("[data-drop-key]")?.dataset["dropKey"] ??
    line
  );
}

/**
 * Glides the rows to their new places whenever the explorer's arrangement
 * changes, whoever changed it; a row a finger lets go of comes from the copy
 * under the finger. The rows are laid out in their new places at once, only
 * their drawing follows, and a change on the way goes on from where they
 * show. Nothing is measured while the arrangement stays the same or with
 * reduced motion. A class, since only one can look at the page just before
 * React changes it. Renders nothing.
 */
export class RowGlide extends Component<Props> {
  #glides: readonly Animation[] = [];

  override getSnapshotBeforeUpdate(prev: Readonly<Props>): Before | null {
    const list = this.props.list.current;
    if (
      list === null ||
      sameArrangement(prev.explorer, this.props.explorer) ||
      typeof list.animate !== "function" ||
      !("matchMedia" in window) ||
      window.matchMedia(REDUCED_MOTION).matches
    ) {
      return null;
    }
    const landed = this.props.lifted === null ? prev.lifted : null;
    const card =
      landed === null
        ? undefined
        : document.querySelector("[data-lifted]")?.getBoundingClientRect();
    const tops = new Map<RowKey | Element, number>();
    for (const line of linesIn(list)) {
      const key = keyOf(line);
      const { top, height } = line.getBoundingClientRect();
      tops.set(
        key,
        key === landed && card !== undefined
          ? card.top + (card.height - height) / 2
          : top,
      );
    }
    return { tops, landed };
  }

  override componentDidUpdate(
    _prev: Readonly<Props>,
    _state: unknown,
    before: Before | null,
  ) {
    const list = this.props.list.current;
    if (before === null || list === null) return;
    for (const glide of this.#glides) glide.cancel();
    const view = list.getBoundingClientRect();
    const moved: {
      readonly line: HTMLElement;
      readonly by: number;
      readonly landed: boolean;
    }[] = [];
    // Everything is measured before the first glide starts.
    for (const line of linesIn(list)) {
      const key = keyOf(line);
      const from = before.tops.get(key);
      if (from === undefined) continue;
      const { top, bottom, height } = line.getBoundingClientRect();
      const by = from - top;
      if (
        Math.abs(by) < 1 ||
        // Never in view on the way.
        Math.max(from + height, bottom) <= view.top ||
        Math.min(from, top) >= view.bottom
      ) {
        continue;
      }
      moved.push({ line, by, landed: key === before.landed });
    }
    this.#glides = moved.map(({ line, by, landed }) =>
      line.animate(
        {
          transform: [`translateY(${String(by)}px)`, "none"],
          // The row let go of passes over the others.
          ...(landed ? { zIndex: [1, 1] } : {}),
        },
        // The curve of --ease-standard in tokens.css.
        { duration: 200, easing: "cubic-bezier(0.2, 0, 0, 1)" },
      ),
    );
  }

  override render() {
    return null;
  }
}

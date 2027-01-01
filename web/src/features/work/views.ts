/**
 * What is open of the work on this page: the tabs beside the chat, and for
 * each chat which of them is in front. On a phone the one in front is the
 * sheet over the chat. In the memory of the page only.
 */

export type Tab =
  | { readonly kind: "work"; readonly id: number }
  /** All edits of one file. */
  | {
      readonly kind: "file";
      readonly id: number;
      readonly file: string;
      /** Where the work is done, which its path need not repeat. */
      readonly folder: string;
    }
  /** The whole output of one step; `title` is what ran. */
  | {
      readonly kind: "output";
      readonly id: number;
      readonly step: number;
      readonly title: string;
    };

/** In front: a tab, a background command on a phone, or the list of all. */
export type Front =
  | Tab
  | { readonly kind: "job"; readonly id: number }
  | { readonly kind: "list"; readonly over: Tab | null };

export function tabKey(tab: Tab): string {
  const id = String(tab.id);
  switch (tab.kind) {
    case "work":
      return `w:${id}`;
    case "file":
      return `f:${id}:${tab.file}`;
    case "output":
      return `o:${id}:${String(tab.step)}`;
  }
}

export class WorkViews {
  readonly #listeners = new Set<() => void>();
  #tabs: readonly Tab[] = [];
  readonly #fronts = new Map<bigint, Front>();

  readonly subscribe = (listener: () => void): (() => void) => {
    this.#listeners.add(listener);
    return () => {
      this.#listeners.delete(listener);
    };
  };

  readonly tabs = (): readonly Tab[] => this.#tabs;
  front(chat: bigint): Front | null {
    return this.#fronts.get(chat) ?? null;
  }

  /**
   * Brings `tab` to the front of `chat`. A new one of some work's own comes
   * right after the others of that work, any else last.
   */
  open(chat: bigint, tab: Tab): void {
    const key = tabKey(tab);
    if (!this.#tabs.some((one) => tabKey(one) === key)) {
      const beside = this.#tabs.findLastIndex(({ id }) => id === tab.id);
      const at = beside < 0 ? this.#tabs.length : beside + 1;
      this.#tabs = [...this.#tabs.slice(0, at), tab, ...this.#tabs.slice(at)];
    }
    this.show(chat, tab);
  }

  /** Brings `front` to the front without a tab, or with null nothing. */
  show(chat: bigint, front: Front | null): void {
    if (front === null) this.#fronts.delete(chat);
    else this.#fronts.set(chat, front);
    this.#tell();
  }

  /** Closes `tab`; where it was in front, the one beside it takes its place. */
  close(tab: Tab): void {
    const key = tabKey(tab);
    const at = this.#tabs.findIndex((one) => tabKey(one) === key);
    if (at >= 0) this.#tabs = this.#tabs.toSpliced(at, 1);
    const next = this.#tabs[at] ?? this.#tabs[at - 1];
    for (const [chat, front] of this.#fronts) {
      const shown = front.kind === "list" ? front.over : front;
      if (shown === null || shown.kind === "job" || tabKey(shown) !== key) {
        continue;
      }
      if (front.kind === "list") {
        this.#fronts.set(chat, { kind: "list", over: next ?? null });
      } else if (next === undefined) this.#fronts.delete(chat);
      else this.#fronts.set(chat, next);
    }
    this.#tell();
  }

  #tell(): void {
    for (const listener of this.#listeners) listener();
  }
}

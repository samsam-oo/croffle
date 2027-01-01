import { createContext, type KeyboardEvent } from "react";

/** A page opened from a page of Settings, over that. */
export interface OpenPage {
  readonly id: string;
  /** What moves. */
  readonly element: HTMLElement;
  /** Closes it, after asking if something would be lost. */
  readonly close: () => void;
  /** Ends it, if the address does not name it and so would not end it. */
  readonly end: (() => void) | null;
}

/** What Settings has for the pages opened from its own; see `DetailPage`. */
export interface SettingsPages {
  /** Where they go in the page; null before the first render has it. */
  readonly host: HTMLElement | null;
  readonly wide: boolean;
  /** The name of the page that the next one lies over. */
  readonly from: string;
  /** From the lowest to the one shown. */
  readonly pages: readonly OpenPage[];
  /** The panes of Settings that lie under the lowest one. */
  readonly beneath: () => readonly HTMLElement[];
  /**
   * Puts a page on top. What it returns takes it away again, and then runs
   * `after` once what was beneath is back in use.
   */
  readonly open: (page: OpenPage) => (after: () => void) => void;
  /** Whether the page just opened takes the place of another one. */
  readonly replaces: () => boolean;
  /** Takes the shortcuts that hold on every page. */
  readonly onKey: (event: KeyboardEvent<HTMLElement>) => boolean;
}

/** Null outside of Settings. */
export const SettingsPagesContext = createContext<SettingsPages | null>(null);

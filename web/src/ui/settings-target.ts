import { createContext, useContext } from "react";

/**
 * The setting the address names; `id` is the DOM id of its element. Every
 * jump to one makes a new object, also one to the same setting.
 */
export interface SettingsTarget {
  readonly id: string;
  /**
   * `page` when the user opened it right there, so nothing has to move;
   * `history` when the address changed by itself, as Back does. Absent for a
   * search result or a link pressed on the page.
   */
  readonly by?: "page" | "history";
}

/** What `SettingsShell` gives the page it shows; null outside of one. */
export const SettingsJumpContext = createContext<{
  readonly target: SettingsTarget | null;
  /** Reveals the setting `id` of the page shown and puts it in the address. */
  readonly jump: (id: string) => void;
  /**
   * Puts the setting `id` of the page shown in the address, or only the page
   * with null, and leaves the page where it is.
   */
  readonly name: (id: string | null) => void;
  /** Opens the page `id` of a section that lists pages of its own. */
  readonly openPage: (id: number) => void;
} | null>(null);

/** The setting opened on this page, until another page or setting is. */
export function useSettingsTarget(): SettingsTarget | null {
  return useContext(SettingsJumpContext)?.target ?? null;
}

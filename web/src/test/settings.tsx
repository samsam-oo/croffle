import { screen, waitFor, within } from "@testing-library/react";
import { PlugIcon } from "lucide-react";
import { useState, type ReactNode } from "react";

import {
  SettingsShell,
  type SettingsShellPlace,
  type SettingsShellSection,
} from "../ui";

const PAGE: SettingsShellPlace = {
  section: "page",
  subpage: null,
  item: null,
};

const SECTIONS: readonly SettingsShellSection[] = [
  { id: "page", title: "The list", group: "", icon: PlugIcon, items: [] },
];

/** One page of Settings in its shell, where a `DetailPage` opens over it. */
export function InSettings({ children }: { readonly children: ReactNode }) {
  const [place, setPlace] = useState<SettingsShellPlace | null>(PAGE);
  return (
    <SettingsShell
      inline
      sections={SECTIONS}
      place={place}
      onPlaceChange={setPlace}
    >
      {() => children}
    </SettingsShell>
  );
}

const SLOT = '[data-slot="settings-detail-page"]';

/** The open `DetailPage` named `name` with its bar, or null without one. */
export function queryPage(name: string): HTMLElement | null {
  return (
    screen
      .queryAllByRole("region", { name })
      .map((page) => page.closest<HTMLElement>(SLOT))
      .find((page) => page !== null) ?? null
  );
}

export function findPage(name: string): Promise<HTMLElement> {
  return waitFor(() => {
    const page = queryPage(name);
    if (page === null) throw new Error(`No page "${name}" is open.`);
    return page;
  });
}

/** The way back of the `DetailPage` on top, whatever it is named for. */
export function pageBack(): HTMLElement {
  const top = [
    ...document.querySelectorAll<HTMLElement>(`${SLOT}:not([aria-hidden])`),
  ].at(-1);
  if (top === undefined) throw new Error("No page is open over a list.");
  const [back] = within(top).getAllByRole("button");
  if (back === undefined) throw new Error("The page has no way back.");
  return back;
}

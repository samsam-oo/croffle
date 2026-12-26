import { useState } from "react";

import {
  changePreferences,
  currentPreferences,
  keepsPreferences,
} from "../../preferences";

/**
 * Whether chats keep to one line, chosen on this device and kept like the
 * theme, by the app or in this origin's localStorage: never sent to the
 * engine, and nothing about the chats themselves. Only `false` is ever
 * written to localStorage; Compact Mode, the default, leaves no entry.
 */
const COMPACT_CHATS_ENTRY = "croffle.compact-chats";

/** The saved choice; on unless `false` is saved and can be read. */
function loadCompact(): boolean {
  if (keepsPreferences()) return currentPreferences().compact;
  try {
    return localStorage.getItem(COMPACT_CHATS_ENTRY) !== "false";
  } catch {
    return true;
  }
}

/** Without storage access the choice still applies, for this page load only. */
function saveCompact(compact: boolean): void {
  if (keepsPreferences()) {
    changePreferences({ compact });
    return;
  }
  try {
    if (compact) localStorage.removeItem(COMPACT_CHATS_ENTRY);
    else localStorage.setItem(COMPACT_CHATS_ENTRY, "false");
  } catch {
    // Storage denied or full: nothing is kept.
  }
}

/** Compact Mode, starting from the saved choice; a change is saved. */
export function useCompactChats() {
  const [compact, setShown] = useState(loadCompact);

  const setCompact = (next: boolean) => {
    saveCompact(next);
    setShown(next);
  };

  return { compact, setCompact };
}

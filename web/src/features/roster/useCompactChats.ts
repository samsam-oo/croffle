import { useState } from "react";

import {
  changePreferences,
  currentPreferences,
  keepsPreferences,
} from "../../preferences";

/**
 * Whether chats keep to one line, chosen on this device and kept like the
 * theme, by the app or in this origin's localStorage: never sent to the
 * engine, and nothing about the chats themselves. An absent entry leaves
 * the choice to the current layout.
 */
const COMPACT_CHATS_ENTRY = "croffle.compact-chats";

function loadCompact(): boolean | undefined {
  if (keepsPreferences()) return currentPreferences().compact;
  try {
    const saved = localStorage.getItem(COMPACT_CHATS_ENTRY);
    if (saved === "true" || saved === "false") return saved === "true";
  } catch {
    // Storage denied: follow the layout until the user chooses a view.
  }
  return undefined;
}

/** Without storage access the choice still applies, for this page load only. */
function saveCompact(compact: boolean): void {
  if (keepsPreferences()) {
    changePreferences({ compact });
    return;
  }
  try {
    localStorage.setItem(COMPACT_CHATS_ENTRY, String(compact));
  } catch {
    // Storage denied or full: nothing is kept.
  }
}

/** Before an explicit choice, show previews only in the single-pane layout. */
export function useCompactChats(wide = true) {
  const [choice, setChoice] = useState(loadCompact);

  const setCompact = (next: boolean) => {
    saveCompact(next);
    setChoice(next);
  };

  return { compact: choice ?? wide, setCompact };
}

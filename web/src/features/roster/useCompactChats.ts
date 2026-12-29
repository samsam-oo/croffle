import { useState } from "react";

import { changePreferences, currentPreferences } from "../../preferences";

/** Whether chats keep to one line: only once chosen on this device. */
export function useCompactChats() {
  const [compact, setChoice] = useState(
    () => currentPreferences().compact ?? false,
  );

  const setCompact = (next: boolean) => {
    changePreferences({ compact: next });
    setChoice(next);
  };

  return { compact, setCompact };
}

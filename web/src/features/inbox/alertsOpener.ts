import { Bell } from "lucide-react";
import { createContext, type RefObject } from "react";

import { t } from "../../i18n";
import type { QuickAction } from "../../ui";

/** Opens the notification choices of a chat; null while it has none. */
export type AlertsOpener = RefObject<(() => void) | null>;

/**
 * Where a chat's notifications open from the menu of its name, as on a phone:
 * ChatNotifications then puts its opener here and shows no button of its own.
 */
export const AlertsOpenerContext = createContext<AlertsOpener | null>(null);

/** The entry of that menu. */
export function alertsAction(
  opener: AlertsOpener | null,
): readonly QuickAction[] {
  const open = opener?.current ?? null;
  return open === null
    ? []
    : [{ label: t("inbox.alerts.chat"), icon: Bell, onSelect: open }];
}

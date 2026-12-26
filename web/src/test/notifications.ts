import type { Notifications } from "../features/settings/useNotifications";

/** A browser with tab notifications off. */
export const NO_NOTIFICATIONS: Notifications = {
  platform: "tab",
  online: true,
  gateway: undefined,
  on: false,
  banner: null,
  dismiss: () => undefined,
  hold: () => undefined,
  switching: null,
  problem: null,
  choose: () => undefined,
  refresh: () => undefined,
};

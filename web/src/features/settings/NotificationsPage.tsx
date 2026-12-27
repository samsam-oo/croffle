import type { ReactNode } from "react";

import {
  Badge,
  Button,
  SettingsGroup,
  SettingsRow,
  SettingsSection,
  Switch,
} from "../../ui";
import { NotificationCategories } from "../inbox/preferences";
import { Problem } from "./Problem";
import type { Notifications } from "./useNotifications";

function problemText({ platform, problem }: Notifications): string | null {
  switch (problem) {
    case null:
      return null;
    case "check":
      return platform === "web"
        ? "Could not check Web Push. Make sure the engine is reachable and set up for HTTPS, then try again."
        : "Could not check the notifications of this device.";
    case "renew":
      return "Notifications may not arrive: this device could not register again.";
    case "delivery":
      return platform === "windows"
        ? "Windows could not show an alert. Check that croffle is installed and allowed in Settings → System → Notifications, then try again."
        : "This Mac could not show an alert. Check notifications in System Settings, then try again.";
    case "on":
      if (platform === "android") {
        return "Could not turn on notifications. Check your connection and Google Play services, then try again.";
      }
      return platform === "web"
        ? "Could not turn on Web Push. Check your connection and site permissions. For Safari, ask the engine operator to set CROFFLE_WEB_PUSH_SUBJECT."
        : "Could not turn on notifications.";
    case "off":
      return "Could not turn off notifications.";
    case "leave":
      return "Notifications are off, but the notification gateway could not be told yet.";
    case "denied":
      if (platform === "windows") {
        return "Allow notifications for croffle in Windows Settings → System → Notifications, then try again.";
      }
      if (platform === "web") {
        return "Allow notifications for this site in your browser settings, then try again.";
      }
      if (platform === "android") {
        return "In Android Settings → Apps → croffle → Notifications, allow notifications, then try again.";
      }
      return platform === "mac"
        ? "Allow notifications for croffle in System Settings → Notifications, then try again."
        : "iOS does not allow croffle to notify you. Allow notifications for croffle in the Settings app, then try again.";
    case "mismatch":
      return "This app does not work with this engine's notification gateway.";
    case "unsupported":
      if (platform === "web") {
        return "Web Push is unavailable in this browser. Use a supported browser. On iPhone, add croffle to your Home Screen and open it there.";
      }
      return platform === "unsupported"
        ? "This app does not support notifications."
        : "This version of the app cannot get notifications. Update it.";
  }
}

function delivery({ platform, gateway, local }: Notifications): string {
  switch (platform) {
    case "tab":
      return "On HTTP, alerts appear here only while this tab is open. No system permission is needed.";
    case "web":
      return "Your browser’s push service delivers alerts even when this tab is closed.";
    case "windows":
      return "Windows shows previews and a taskbar badge while croffle is running and connected, including in the system tray. Previews can appear on the lock screen.";
    case "mac":
      return gateway === null || local
        ? "This Mac can show alerts only while croffle is running. Alerts when closed need a gateway on both the app and engine."
        : "This Mac shows local alerts while croffle is running. With a gateway, Apple also delivers alerts when the app is closed.";
    case "android":
      return "The notification gateway and Google deliver alerts when croffle is in the background or closed.";
    case "ios":
      return "The notification gateway and Apple deliver alerts while croffle is not open.";
    case "unsupported":
      return "Notifications aren’t available here.";
  }
}

function deviceChoice(notifications: Notifications): {
  readonly description: string;
  readonly control: ReactNode;
} {
  const { platform, online, gateway, on, switching, problem, choose } =
    notifications;
  const checked = switching ?? on;
  if (checked === null) {
    if (online && problem === null) {
      return {
        description: "Checking this device…",
        control: <Badge variant="secondary">Checking</Badge>,
      };
    }
    // Whether they are on is not known, but they can be turned off anyway.
    return {
      description: online
        ? "Not known right now. You can still turn them off."
        : "Connect to the engine to see this. You can still turn them off.",
      control: (
        <Button
          variant="outline"
          size="sm"
          onClick={() => {
            choose(false);
          }}
        >
          Turn off
        </Button>
      ),
    };
  }
  if (
    (platform === "ios" || platform === "android") &&
    gateway === null &&
    !checked
  ) {
    return {
      description: "This engine has no notification gateway, so none are sent.",
      control: <Badge variant="secondary">Not set up</Badge>,
    };
  }
  const needsConnection = !online && platform !== "tab";
  let description = delivery(notifications);
  if (switching !== null) {
    description = switching ? "Turning on…" : "Turning off…";
  } else if (!checked && needsConnection) {
    description = "Connect to the engine to turn this on.";
  }
  return {
    description,
    control: (
      <Switch
        label="Notify this device"
        checked={checked}
        disabled={
          switching !== null ||
          (!checked &&
            (needsConnection ||
              problem === "check" ||
              problem === "unsupported" ||
              problem === "mismatch"))
        }
        onCheckedChange={choose}
      />
    ),
  };
}

/** What sends the failed request again, if that may help. */
function retry({
  problem,
  online,
  on,
  choose,
  refresh,
}: Notifications): (() => void) | undefined {
  switch (problem) {
    case "check":
    case "renew":
    case "delivery":
      return online ? refresh : undefined;
    case "on":
    case "denied":
      if (!online) return undefined;
      return on
        ? refresh
        : () => {
            choose(true);
          };
    case "off":
    case "leave":
      return () => {
        choose(false);
      };
    default:
      return undefined;
  }
}

export function NotificationsPage({
  notifications,
  engineKey,
}: {
  readonly notifications: Notifications;
  readonly engineKey: string;
}) {
  const { description, control } = deviceChoice(notifications);
  return (
    <SettingsSection
      title="Notifications"
      description="Your Inbox keeps activity even with notifications off. Alerts stay quiet while you’re viewing your Inbox or the chat they’re about."
    >
      <SettingsGroup>
        <SettingsRow
          id="reply-finished"
          label="Notify this device"
          description={description}
          control={control}
        />
      </SettingsGroup>
      <Problem onRetry={retry(notifications)}>
        {problemText(notifications)}
      </Problem>
      {notifications.on &&
        notifications.online &&
        notifications.switching === null &&
        notifications.problem === null && (
          <NotificationCategories key={engineKey} engineKey={engineKey} />
        )}
    </SettingsSection>
  );
}

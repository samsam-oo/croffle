import type { ReactNode } from "react";

import { t, useT, type PlainKey } from "../../i18n";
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

function problemText({ platform, problem }: Notifications): PlainKey | null {
  switch (problem) {
    case null:
      return null;
    case "check":
      return platform === "web"
        ? "notifications.check.web"
        : "notifications.check.app";
    case "renew":
      return "notifications.renew";
    case "delivery":
      return platform === "windows"
        ? "notifications.delivery.windows"
        : "notifications.delivery.mac";
    case "on":
      if (platform === "android") {
        return "notifications.on.android";
      }
      return platform === "web"
        ? "notifications.on.web"
        : "notifications.on.app";
    case "off":
      return "notifications.off";
    case "leave":
      return "notifications.leave";
    case "denied":
      if (platform === "windows") {
        return "notifications.denied.windows";
      }
      if (platform === "web") {
        return "notifications.denied.web";
      }
      if (platform === "android") {
        return "notifications.denied.android";
      }
      return platform === "mac"
        ? "notifications.denied.mac"
        : "notifications.denied.ios";
    case "mismatch":
      return "notifications.mismatch";
    case "unsupported":
      if (platform === "web") {
        return "notifications.unsupported.web";
      }
      return platform === "unsupported"
        ? "notifications.unsupported.app"
        : "notifications.unsupported.version";
  }
}

function deviceChoice(notifications: Notifications): {
  readonly description: string | undefined;
  readonly control: ReactNode;
} {
  const { platform, online, gateway, on, switching, problem, choose } =
    notifications;
  const checked = switching ?? on;
  if (checked === null) {
    if (online && problem === null) {
      return {
        description: undefined,
        control: (
          <Badge variant="secondary">{t("notifications.checking")}</Badge>
        ),
      };
    }
    // Whether they are on is not known, but they can be turned off anyway.
    return {
      description: t(
        online ? "notifications.unknown" : "notifications.offline",
      ),
      control: (
        <Button
          variant="outline"
          size="sm"
          onClick={() => {
            choose(false);
          }}
        >
          {t("notifications.turnOff")}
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
      description: t("notifications.noGateway"),
      control: <Badge variant="secondary">{t("notifications.notSetUp")}</Badge>,
    };
  }
  const needsConnection = !online && platform !== "tab";
  let description = platform === "tab" ? t("notifications.tabOnly") : undefined;
  if (switching !== null) {
    description = t(
      switching ? "notifications.turningOn" : "notifications.turningOff",
    );
  } else if (!checked && needsConnection) {
    description = t("notifications.offlineOn");
  }
  return {
    description,
    control: (
      <Switch
        label={t("notifications.notify")}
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
  const t = useT();
  const { description, control } = deviceChoice(notifications);
  const problem = problemText(notifications);
  return (
    <SettingsSection title={t("notifications.title")}>
      <SettingsGroup>
        <SettingsRow
          id="reply-finished"
          label={t("notifications.notify")}
          description={description}
          control={control}
        />
      </SettingsGroup>
      <Problem onRetry={retry(notifications)}>
        {problem === null ? null : t(problem)}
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

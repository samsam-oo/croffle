import { Bell, BellRing, ShieldCheck } from "lucide-react";
import { useState, type ReactNode } from "react";

import { t, useT, type PlainKey } from "../../i18n";
import {
  Badge,
  Button,
  SettingsGroup,
  SettingsPage,
  SettingsRow,
  SettingsSection,
  Switch,
} from "../../ui";
import { NotificationCategories } from "../inbox/preferences";
import type { ChatEvent } from "../connection";
import { AccountPreference } from "./AccountPreference";
import { securityNotifications } from "./api";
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
  online,
  events,
}: {
  readonly notifications: Notifications;
  readonly engineKey: string;
  readonly online: boolean;
  readonly events: readonly ChatEvent[] | undefined;
}) {
  const t = useT();
  const [preview, setPreview] = useState(false);
  const { description, control } = deviceChoice(notifications);
  const problem = problemText(notifications);
  return (
    <SettingsPage
      title={t("notifications.title")}
      description={t("notifications.about")}
      action={
        <Button
          size="sm"
          variant="secondary"
          onClick={() => {
            setPreview((shown) => !shown);
          }}
          aria-expanded={preview}
        >
          <BellRing aria-hidden="true" className="size-4" />
          {t("notifications.preview.action")}
        </Button>
      }
    >
      {preview && (
        <SettingsSection
          title={t("notifications.preview.title")}
          description={t("notifications.preview.hint")}
        >
          <SettingsGroup>
            <SettingsRow
              label={t("notifications.preview.body")}
              control={
                <Button
                  size="sm"
                  variant="ghost"
                  onClick={() => {
                    setPreview(false);
                  }}
                >
                  {t("notifications.dismiss")}
                </Button>
              }
            />
          </SettingsGroup>
        </SettingsSection>
      )}
      <SettingsSection title={t("notifications.device")}>
        <SettingsGroup>
          <SettingsRow
            id="reply-finished"
            leading={
              <span
                className="
                  flex h-10 w-10 shrink-0 items-center justify-center rounded-xl
                  bg-background
                "
              >
                <Bell aria-hidden="true" className="size-5" />
              </span>
            }
            label={t("notifications.notify")}
            description={description}
            control={control}
          />
        </SettingsGroup>
        <Problem onRetry={retry(notifications)}>
          {problem === null ? null : t(problem)}
        </Problem>
      </SettingsSection>
      <NotificationCategories
        key={engineKey}
        engineKey={engineKey}
        online={online}
        events={events}
      >
        <AccountPreference
          engineKey={engineKey}
          online={online}
          events={events}
          setting="notifications.security"
          request={securityNotifications}
          id="security-key-read"
          leading={
            <ShieldCheck
              className="
                size-5 shrink-0
                max-lg:hidden
              "
            />
          }
          label={t("notifications.security")}
          description={
            <>
              {t("notifications.security.hint")}
              <span className="mt-2 block">
                {t("notifications.security.audit")}
              </span>
            </>
          }
        />
      </NotificationCategories>
    </SettingsPage>
  );
}

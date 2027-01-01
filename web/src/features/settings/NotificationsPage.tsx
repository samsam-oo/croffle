import { Bell, ShieldCheck } from "lucide-react";
import type { ReactNode } from "react";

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

/** Where to allow notifications again. */
function allowText(platform: Notifications["platform"]): PlainKey {
  switch (platform) {
    case "windows":
      return "notifications.denied.windows";
    case "web":
      return "notifications.denied.web";
    case "android":
      return "notifications.denied.android";
    case "mac":
      return "notifications.denied.mac";
    default:
      return "notifications.denied.ios";
  }
}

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
      return allowText(platform);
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

/** What became of the test that the user asked for. */
function TestResult({
  notifications: { platform, on, problem, test },
}: {
  readonly notifications: Notifications;
}) {
  const t = useT();
  if (test === null) return null;
  const phone = platform === "ios" || platform === "android";
  let done: string;
  switch (test.result) {
    case "sending":
      // Only here must the user do something before the engine sends it.
      done = t(
        phone && on === true
          ? "notifications.test.leave"
          : "notifications.test.sending",
      );
      break;
    case "sent":
      done = t(
        phone ? "notifications.test.sent.phone" : "notifications.test.sent",
      );
      break;
    case "generic":
      done = t("notifications.test.generic");
      break;
    case "local":
      done = t(
        platform === "tab"
          ? "notifications.test.tab"
          : "notifications.test.local",
      );
      break;
    case "too_soon":
      return (
        <Problem>
          {t("notifications.test.tooSoon", { count: test.seconds })}
        </Problem>
      );
    case "denied":
      return (
        <Problem>
          {/* The page already tells how to allow them after a check. */}
          {problem === "denied"
            ? t("notifications.test.denied")
            : `${t("notifications.test.denied")} ${t(allowText(platform))}`}
        </Problem>
      );
    case "not_configured":
      return (
        <Problem>
          {t(
            platform === "web"
              ? "notifications.test.notConfigured.web"
              : "notifications.test.notConfigured",
          )}
        </Problem>
      );
    case "not_enabled":
      return <Problem>{t("notifications.test.notEnabled")}</Problem>;
    case "gone":
      return <Problem>{t("notifications.test.gone")}</Problem>;
    case "refused":
      return <Problem>{t("notifications.test.refused")}</Problem>;
    case "unavailable":
      return <Problem>{t("notifications.test.unavailable")}</Problem>;
    case "unsupported":
      return <Problem>{t("notifications.test.unsupported")}</Problem>;
    case "offline":
      return <Problem>{t("notifications.test.offline")}</Problem>;
    case "old":
      return <Problem>{t("notifications.test.old")}</Problem>;
    case "failed":
      return <Problem>{t("notifications.test.failed")}</Problem>;
  }
  return (
    <p role="status" className="text-sm text-muted-foreground">
      {done}
    </p>
  );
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
  const { description, control } = deviceChoice(notifications);
  const problem = problemText(notifications);
  return (
    <SettingsPage title={t("notifications.title")}>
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
            description={
              description ??
              t(
                notifications.platform === "windows"
                  ? "notifications.notify.hint.windows"
                  : "notifications.notify.hint",
              )
            }
            control={control}
          />
          <SettingsRow
            label={t("notifications.test")}
            description={t("notifications.test.hint")}
            control={
              <Button
                size="sm"
                variant="secondary"
                aria-label={t("notifications.test.action")}
                disabled={notifications.test?.result === "sending"}
                onClick={notifications.sendTest}
              >
                {t("notifications.send")}
              </Button>
            }
          />
        </SettingsGroup>
        <TestResult notifications={notifications} />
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
          description={t("notifications.security.hint")}
        />
      </NotificationCategories>
    </SettingsPage>
  );
}

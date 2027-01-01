import {
  Bell,
  CalendarClock,
  CircleAlert,
  MessageCircle,
  Smartphone,
} from "lucide-react";
import {
  useContext,
  useId,
  useImperativeHandle,
  useRef,
  useState,
  type ReactNode,
} from "react";

import { t, useT } from "../../i18n";
import {
  Button,
  Choice,
  Dialog,
  DialogBody,
  DialogContent,
  DialogHeader,
  DialogTitle,
  DialogTrigger,
  SettingsGroup,
  SettingsRow,
  SettingsSection,
  SettingsSelect,
  Switch,
} from "../../ui";
import {
  PHONE_AFTER,
  alertPreferences,
  subscribeAlertPreferences,
  type AlertChange,
  type AlertPreferences,
} from "../settings/api";
import { Problem } from "../settings/Problem";
import type { ChatEvent } from "../connection";
import { usePreference } from "../settings/usePreference";
import { AlertsOpenerContext } from "./alertsOpener";

/** Load only when a control is opened. Neither reading nor saving opts in. */
function usePreferences(key: string, online = true, revision = 0n) {
  const t = useT();
  const preference = usePreference<AlertPreferences, AlertChange>(
    key,
    online,
    revision,
    alertPreferences,
    subscribeAlertPreferences,
  );
  const status = !online ? (
    <p role="status" className="px-4 text-sm text-muted-foreground">
      {t("settings.offline")}
    </p>
  ) : preference.failed !== null ? (
    <Problem onRetry={preference.retry}>
      {t(
        preference.failed.change === undefined
          ? "inbox.alerts.loadFailed"
          : "inbox.alerts.saveFailed",
      )}
    </Problem>
  ) : preference.stale ? (
    <p role="status" className="px-4 text-sm text-muted-foreground">
      {t("inbox.alerts.loading")}
    </p>
  ) : null;
  return {
    value: preference.value,
    save: preference.choose,
    saving: preference.disabled,
    status,
  };
}

const categories = [
  {
    id: "important",
    label: "inbox.alerts.important",
    hint: "inbox.alerts.important.hint",
    icon: CircleAlert,
  },
  {
    id: "replies",
    label: "inbox.alerts.replies",
    hint: "inbox.alerts.replies.hint",
    icon: MessageCircle,
  },
  {
    id: "scheduled",
    label: "inbox.alerts.scheduled",
    hint: "inbox.alerts.scheduled.hint",
    icon: CalendarClock,
  },
] as const;

export function NotificationCategories({
  engineKey,
  online = true,
  events,
  children,
}: {
  readonly engineKey: string;
  readonly online?: boolean;
  readonly events?: readonly ChatEvent[] | undefined;
  readonly children?: ReactNode;
}) {
  const t = useT();
  const revision =
    events?.findLast((event) => event.kind === "settings_changed")?.cursor ??
    0n;
  const { value, save, saving, status } = usePreferences(
    engineKey,
    online,
    revision,
  );
  return (
    <>
      <SettingsSection
        title={t("notifications.categories")}
        description={t("notifications.categories.hint")}
      >
        <SettingsGroup>
          {value !== null &&
            categories.map(({ id, label, hint, icon: Icon }) => (
              <SettingsRow
                key={id}
                leading={
                  <Icon
                    className="
                      size-5 shrink-0
                      max-lg:hidden
                    "
                  />
                }
                label={t(label)}
                description={t(hint)}
                control={
                  <Switch
                    label={t(label)}
                    checked={value[id]}
                    disabled={saving}
                    onCheckedChange={(on) => {
                      save({ [id]: on });
                    }}
                  />
                }
              />
            ))}
          {children}
          {status}
        </SettingsGroup>
      </SettingsSection>
      {value !== null && (
        <SettingsSection title={t("notifications.phone")}>
          <SettingsGroup>
            <SettingsRow
              label={t("inbox.alerts.phoneAfter")}
              description={t("inbox.alerts.phoneAfter.hint")}
              leading={
                <Smartphone
                  className="
                    size-5 shrink-0
                    max-lg:hidden
                  "
                />
              }
              control={
                <SettingsSelect
                  aria-label={t("inbox.alerts.phoneAfter")}
                  value={value.phone_after}
                  options={PHONE_AFTER.map((count) => ({
                    value: count,
                    label: t("inbox.alerts.phoneAfter.minutes", { count }),
                  }))}
                  disabled={saving}
                  onValueChange={(picked) => {
                    const minutes = PHONE_AFTER.find(
                      (n) => String(n) === picked,
                    );
                    if (minutes !== undefined) save({ phone_after: minutes });
                  }}
                />
              }
            />
          </SettingsGroup>
        </SettingsSection>
      )}
    </>
  );
}

const modes = [
  { mode: "default", label: "inbox.alerts.mode.default" },
  { mode: "always", label: "inbox.alerts.mode.always" },
  { mode: "muted", label: "inbox.alerts.mode.muted" },
] as const;

interface ChatProps {
  readonly engineKey: string;
  readonly chat: string;
}

function ChatChoices({ engineKey, chat }: ChatProps) {
  const name = useId();
  const { value, save, saving, status } = usePreferences(engineKey);
  return (
    <>
      {value !== null && (
        <div className="flex flex-col gap-2" aria-busy={saving}>
          {modes.map(({ mode, label }) => (
            <Choice
              key={mode}
              type="radio"
              name={name}
              label={t(label)}
              checked={(value.chats.get(chat) ?? "default") === mode}
              disabled={saving}
              onCheckedChange={() => {
                save({ chat, mode });
              }}
            />
          ))}
        </div>
      )}
      {status}
    </>
  );
}

/** A chat's own notification choices, behind its bell or its name's menu. */
export function ChatNotifications(props: ChatProps) {
  return <ChatAlerts key={props.chat} {...props} />;
}

function ChatAlerts(props: ChatProps) {
  const opener = useContext(AlertsOpenerContext);
  const [open, setOpen] = useState(false);
  const from = useRef<Element | null>(null);
  useImperativeHandle(
    opener,
    () => () => {
      from.current = document.activeElement;
      setOpen(true);
    },
    [],
  );
  return (
    <Dialog open={open} onOpenChange={setOpen}>
      {opener === null ? (
        <DialogTrigger asChild>
          <Button
            variant="ghost"
            size="icon"
            aria-label={t("inbox.alerts.chat")}
            className="
              bg-input
              hover:bg-secondary
            "
          >
            <Bell className="size-4" aria-hidden="true" />
          </Button>
        </DialogTrigger>
      ) : null}
      <DialogContent
        aria-describedby={undefined}
        onCloseAutoFocus={
          opener === null
            ? undefined
            : (event) => {
                // Without a trigger Radix would focus nothing.
                event.preventDefault();
                if (from.current instanceof HTMLElement) {
                  from.current.focus({ preventScroll: true });
                }
              }
        }
      >
        <DialogHeader>
          <DialogTitle>{t("inbox.alerts.chat")}</DialogTitle>
        </DialogHeader>
        <DialogBody>
          <ChatChoices key={props.engineKey} {...props} />
        </DialogBody>
      </DialogContent>
    </Dialog>
  );
}

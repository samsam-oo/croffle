import { Bell } from "lucide-react";
import { useEffect, useId, useState } from "react";

import { t, type PlainKey } from "../../i18n";
import {
  Button,
  Choice,
  Dialog,
  DialogContent,
  DialogHeader,
  DialogTitle,
  DialogTrigger,
  SettingsGroup,
  SettingsRow,
  SettingsSelect,
  Switch,
} from "../../ui";
import {
  PHONE_AFTER,
  alertPreferences,
  type AlertChange,
  type AlertPreferences,
} from "../settings/api";
import { Problem } from "../settings/Problem";

/** Load only when a control is opened. Neither reading nor saving opts in. */
function usePreferences(key: string) {
  const [value, setValue] = useState<AlertPreferences | null>(null);
  const [problem, setProblem] = useState<PlainKey | null>(null);
  const [saving, setSaving] = useState(false);
  const [attempt, setAttempt] = useState(0);
  useEffect(() => {
    let current = true;
    void alertPreferences(key).then(
      (result) => {
        if (current) setValue(result);
      },
      () => {
        if (current) setProblem("inbox.alerts.loadFailed");
      },
    );
    return () => {
      current = false;
    };
  }, [key, attempt]);

  function save(change: AlertChange) {
    setSaving(true);
    setProblem(null);
    void alertPreferences(key, change).then(
      (result) => {
        setValue(result);
        setSaving(false);
      },
      () => {
        setProblem("inbox.alerts.saveFailed");
        setSaving(false);
      },
    );
  }
  const status =
    problem !== null ? (
      <Problem
        onRetry={
          value === null
            ? () => {
                setProblem(null);
                setAttempt((n) => n + 1);
              }
            : undefined
        }
      >
        {t(problem)}
      </Problem>
    ) : value === null ? (
      <p role="status" className="text-sm text-muted-foreground">
        {t("inbox.alerts.loading")}
      </p>
    ) : null;
  return { value, save, saving, status };
}

const categories = [
  {
    id: "important",
    label: "inbox.alerts.important",
  },
  {
    id: "replies",
    label: "inbox.alerts.replies",
  },
  {
    id: "scheduled",
    label: "inbox.alerts.scheduled",
  },
] as const;

export function NotificationCategories({
  engineKey,
}: {
  readonly engineKey: string;
}) {
  const { value, save, saving, status } = usePreferences(engineKey);
  return (
    <>
      {value !== null && (
        <SettingsGroup>
          {categories.map(({ id, label }) => (
            <SettingsRow
              key={id}
              label={t(label)}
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
          <SettingsRow
            label={t("inbox.alerts.phoneAfter")}
            description={t("inbox.alerts.phoneAfter.hint")}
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
                  const minutes = PHONE_AFTER.find((n) => String(n) === picked);
                  if (minutes !== undefined) save({ phone_after: minutes });
                }}
              />
            }
          />
        </SettingsGroup>
      )}
      {status}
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

export function ChatNotifications(props: ChatProps) {
  return (
    <Dialog key={props.chat}>
      <DialogTrigger asChild>
        <Button
          variant="ghost"
          size="icon"
          aria-label={t("inbox.alerts.chat")}
          className="
            lg:bg-input
            lg:hover:bg-secondary
          "
        >
          <Bell
            className="
              size-5
              lg:size-4
            "
            aria-hidden="true"
          />
        </Button>
      </DialogTrigger>
      <DialogContent aria-describedby={undefined}>
        <DialogHeader>
          <DialogTitle>{t("inbox.alerts.chat")}</DialogTitle>
        </DialogHeader>
        <ChatChoices key={props.engineKey} {...props} />
      </DialogContent>
    </Dialog>
  );
}

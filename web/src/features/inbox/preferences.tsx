import { Bell } from "lucide-react";
import { useEffect, useId, useState } from "react";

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
  const [problem, setProblem] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);
  const [attempt, setAttempt] = useState(0);
  useEffect(() => {
    let current = true;
    void alertPreferences(key).then(
      (result) => {
        if (current) setValue(result);
      },
      () => {
        if (current) setProblem("Could not load notification settings.");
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
        setProblem(
          "Could not save this change. Check your connection and try again.",
        );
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
        {problem}
      </Problem>
    ) : value === null ? (
      <p role="status" className="text-sm text-muted-foreground">
        Loading notification settings…
      </p>
    ) : null;
  return { value, save, saving, status };
}

const categories = [
  {
    id: "important",
    label: "Important activity",
  },
  {
    id: "replies",
    label: "Replies",
  },
  {
    id: "scheduled",
    label: "Scheduled replies",
  },
] as const;

const phoneAfter = PHONE_AFTER.map((minutes) => ({
  value: minutes,
  label: minutes === 1 ? "1 minute" : `${String(minutes)} minutes`,
}));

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
              label={label}
              control={
                <Switch
                  label={label}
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
            label="Notify phone after"
            description="When you stop using your computer."
            control={
              <SettingsSelect
                aria-label="Notify phone after"
                value={value.phone_after}
                options={phoneAfter}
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
  { mode: "default", label: "Default" },
  { mode: "always", label: "Always" },
  { mode: "muted", label: "Muted" },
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
              label={label}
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
          aria-label="Chat notifications"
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
          <DialogTitle>Chat notifications</DialogTitle>
        </DialogHeader>
        <ChatChoices key={props.engineKey} {...props} />
      </DialogContent>
    </Dialog>
  );
}

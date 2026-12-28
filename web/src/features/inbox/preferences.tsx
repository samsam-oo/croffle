import { Bell } from "lucide-react";
import { useEffect, useId, useState } from "react";

import {
  Button,
  Choice,
  Dialog,
  DialogContent,
  DialogDescription,
  DialogHeader,
  DialogTitle,
  DialogTrigger,
  SettingsGroup,
  SettingsRow,
  Switch,
} from "../../ui";
import {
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
    description:
      "Questions, approvals, mentions, friend requests, shared requests, offers, failures and secure form use, including automatic use.",
  },
  {
    id: "replies",
    label: "Replies",
    description: "New replies in chats and shared rooms.",
  },
  {
    id: "scheduled",
    label: "Scheduled replies",
    description: "Replies to scheduled prompts and check-backs.",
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
          {categories.map(({ id, label, description }) => (
            <SettingsRow
              key={id}
              label={label}
              description={description}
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
        </SettingsGroup>
      )}
      {status}
    </>
  );
}

const modes = [
  {
    mode: "default",
    label: "Default",
    detail: "Use this device’s notification settings.",
  },
  {
    mode: "always",
    label: "Always",
    detail: "Notify me about all activity in this chat.",
  },
  {
    mode: "muted",
    label: "Muted",
    detail: "Keep activity in the Inbox without alerts.",
  },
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
          {modes.map(({ mode, label, detail }) => (
            <Choice
              key={mode}
              type="radio"
              name={name}
              label={label}
              detail={detail}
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
        <Button variant="ghost" size="icon" aria-label="Chat notifications">
          <Bell className="size-5" aria-hidden="true" />
        </Button>
      </DialogTrigger>
      <DialogContent>
        <DialogHeader>
          <DialogTitle>Chat notifications</DialogTitle>
          <DialogDescription>
            Applies when notifications are on for this device. This chat stays
            quiet while you’re looking at it or your Inbox.
          </DialogDescription>
        </DialogHeader>
        <ChatChoices key={props.engineKey} {...props} />
      </DialogContent>
    </Dialog>
  );
}

import {
  useEffect,
  useId,
  useRef,
  useState,
  type RefObject,
  type SubmitEvent,
} from "react";
import { flushSync } from "react-dom";

import { ZoneSelect } from "../features/ai/DreamIdeas";
import { BotAvatar } from "../features/bots/BotAvatar";
import { byteLength } from "../features/chat/text";
import { PRIMARY_TITLE } from "../features/connection";
import { ConnectionDialog } from "../features/settings/ConnectionDialog";
import { Button, Input, SettingsSelect, Textarea } from "../ui";
import { botName, chatName, RunsIn, type Places } from "./ScheduleParts";
import {
  dateIn,
  HERE,
  nextRun,
  ruleWords,
  WEEKDAYS,
  weekdayOf,
  zonePlace,
  type Schedule,
  type Timing,
} from "./schedules";

/**
 * The rules offered here. A bot can make any other in chat; an existing one
 * keeps its rule until another is chosen.
 */
const REPEATS: readonly (readonly [Schedule["repeat"], string])[] = [
  ["daily", "Every day"],
  ["weekdays", "Weekdays"],
  ["weekly", "Every week"],
  ["once", "Once"],
];
const MAX_BYTES = 2048;

export type ScheduleDraft = Timing &
  Pick<Schedule, "bot" | "chat" | "new_chat" | "text">;

function FieldProblem({
  id,
  children,
}: {
  readonly id: string;
  readonly children: string | null;
}) {
  return children === null ? null : (
    <p id={id} role="alert" className="text-xs text-destructive">
      {children}
    </p>
  );
}

/**
 * What to do, when, and where, for a new schedule or an existing one, whose
 * bot, chat and kind stay. Everything else is preset, and shows only where
 * the choice made needs it.
 */
export function ScheduleForm({
  schedule,
  places,
  returnFocus,
  onSave,
  onClose,
}: {
  /** The one to edit; null for a new one. */
  readonly schedule: Schedule | null;
  readonly places: Places;
  readonly returnFocus: RefObject<HTMLElement | null>;
  readonly onSave: (draft: ScheduleDraft) => void;
  readonly onClose: () => void;
}) {
  const id = useId();
  const field = useRef<HTMLTextAreaElement>(null);
  const when = useRef<HTMLDivElement>(null);
  const zoneButton = useRef<HTMLButtonElement>(null);
  const [bot, setBot] = useState(schedule?.bot ?? places.bots[0]?.id ?? 0);
  const [text, setText] = useState(schedule?.text ?? "");
  const [repeat, setRepeat] = useState(schedule?.repeat ?? "daily");
  const [zone, setZone] = useState(schedule?.zone ?? HERE);
  const [choosingZone, setChoosingZone] = useState(false);
  const [date, setDate] = useState(schedule?.at.slice(0, 10) ?? dateIn(1));
  const [time, setTime] = useState(schedule?.at.slice(11) ?? "09:00");
  const [newChat, setNewChat] = useState(schedule?.new_chat ?? false);
  const [chosen, setChosen] = useState(schedule?.chat ?? null);
  /** Problems show from the first try on, and go as they are solved. */
  const [tried, setTried] = useState(false);

  // Only once the dialog holds the focus: before that, the Settings window
  // around it would take it back.
  useEffect(() => {
    const frame = requestAnimationFrame(() => {
      field.current?.focus();
    });
    return () => {
      cancelAnimationFrame(frame);
    };
  }, []);

  const chats = places.chats.filter(
    (chat) =>
      !chat.archived && (chat.botId === bot || chat.members.includes(bot)),
  );
  // A bot's main chat comes first.
  const chat = chosen ?? chats[0]?.id ?? 0;
  const name = botName(places, bot);
  /** Its rule is not one of those offered and has not been changed. */
  const kept = !REPEATS.some(([value]) => value === repeat);
  const timing: Timing =
    schedule !== null && kept
      ? schedule
      : {
          repeat,
          zone,
          at: `${date}T${time}`,
          every_seconds: null,
          cron: null,
        };

  let textProblem: string | null = null;
  if (text.trim() === "") textProblem = `Write what ${name} should do.`;
  else if (byteLength(text) > MAX_BYTES) {
    textProblem = "Shorten the text to 2,048 bytes or less.";
  }
  const timeProblem =
    nextRun(timing) !== null
      ? null
      : repeat === "once"
        ? "Choose a time that is still to come."
        : "Choose a time.";
  const shownText = tried ? textProblem : null;
  const shownTime = tried ? timeProblem : null;

  const submit = (event: SubmitEvent<HTMLFormElement>) => {
    event.preventDefault();
    setTried(true);
    if (textProblem !== null) {
      field.current?.focus();
    } else if (timeProblem !== null) {
      when.current?.querySelector("input")?.focus();
    } else {
      onSave({
        at: timing.at,
        zone: timing.zone,
        repeat: timing.repeat,
        every_seconds: timing.every_seconds,
        cron: timing.cron,
        bot,
        chat,
        new_chat: newChat,
        text: text.trim(),
      });
    }
  };

  return (
    <ConnectionDialog
      title={schedule === null ? "New schedule" : "Edit schedule"}
      description="Schedule"
      action={null}
      onClose={onClose}
      onEscape={undefined}
      returnFocus={returnFocus}
    >
      <form noValidate onSubmit={submit} className="flex flex-col gap-4">
        <div className="flex flex-col gap-2">
          <div className="flex min-w-0 items-center gap-2">
            <BotAvatar name={name} botId={bot} size="tile" />
            {schedule === null ? (
              <SettingsSelect
                aria-label="Bot"
                value={bot}
                options={places.bots.map((entry) => ({
                  value: entry.id,
                  label: entry.name,
                }))}
                onValueChange={(value) => {
                  setBot(Number(value));
                  setChosen(null);
                }}
              />
            ) : (
              <span className="min-w-0 text-base wrap-anywhere">{name}</span>
            )}
          </div>
          <Textarea
            ref={field}
            aria-label={schedule?.kind === "reminder" ? "Reminder" : "Prompt"}
            aria-invalid={shownText !== null}
            aria-describedby={shownText === null ? undefined : `${id}-text`}
            placeholder={`What should ${name} do?`}
            value={text}
            className="
              min-h-20
              pointer-coarse:min-h-20
            "
            onChange={(event) => {
              setText(event.currentTarget.value);
            }}
          />
          <FieldProblem id={`${id}-text`}>{shownText}</FieldProblem>
        </div>
        <div
          ref={when}
          role="group"
          aria-labelledby={`${id}-when`}
          className="flex flex-col gap-1"
        >
          <span id={`${id}-when`} className="text-sm font-medium">
            When
          </span>
          <div className="flex flex-wrap items-center gap-2 text-base">
            <SettingsSelect
              aria-label="Repeat"
              value={repeat}
              options={[
                ...(schedule !== null &&
                !REPEATS.some(([value]) => value === schedule.repeat)
                  ? [{ value: schedule.repeat, label: ruleWords(schedule) }]
                  : []),
                ...REPEATS.map(([value, label]) => ({ value, label })),
              ]}
              onValueChange={(value) => {
                const next =
                  REPEATS.find(([entry]) => entry === value)?.[0] ??
                  schedule?.repeat;
                if (next === undefined) return;
                setRepeat(next);
                // The day an older rule began on is over.
                if (next === "once") setDate(dateIn(1));
              }}
            />
            {repeat === "weekly" ? (
              <span className="flex items-center gap-2">
                on
                <SettingsSelect
                  aria-label="Day of the week"
                  value={weekdayOf(date)}
                  options={[1, 2, 3, 4, 5, 6, 0].map((day) => ({
                    value: day,
                    label: WEEKDAYS[day] ?? "",
                  }))}
                  onValueChange={(value) => {
                    const days = Number(value) - weekdayOf(dateIn(0));
                    setDate(dateIn((days + 7) % 7));
                  }}
                />
              </span>
            ) : null}
            {repeat === "once" ? (
              <span className="flex items-center gap-2">
                on
                <Input
                  compact
                  type="date"
                  aria-label="Date"
                  aria-invalid={shownTime !== null}
                  value={date}
                  className="w-min"
                  onChange={(event) => {
                    setDate(event.currentTarget.value);
                  }}
                />
              </span>
            ) : null}
            {kept ? null : (
              <>
                <span className="flex items-center gap-2">
                  at
                  <Input
                    compact
                    type="time"
                    aria-label="Time"
                    aria-invalid={shownTime !== null}
                    aria-describedby={
                      shownTime === null ? undefined : `${id}-time`
                    }
                    value={time}
                    className="w-min"
                    onChange={(event) => {
                      setTime(event.currentTarget.value);
                    }}
                  />
                </span>
                {choosingZone ? (
                  <span
                    className="flex min-w-0"
                    onBlur={() => {
                      setChoosingZone(false);
                    }}
                  >
                    <ZoneSelect
                      label="Time zone"
                      zone={zone}
                      disabled={false}
                      onChange={(next) => {
                        flushSync(() => {
                          setZone(next);
                          setChoosingZone(false);
                        });
                        zoneButton.current?.focus();
                      }}
                    />
                  </span>
                ) : (
                  <Button
                    ref={zoneButton}
                    variant="ghost"
                    size="sm"
                    aria-haspopup="listbox"
                    className="-ml-2 px-2 text-sm font-normal"
                    onClick={() => {
                      flushSync(() => {
                        setChoosingZone(true);
                      });
                      // One press goes straight to the zones.
                      when.current
                        ?.querySelector<HTMLElement>('[aria-label="Time zone"]')
                        ?.click();
                    }}
                  >
                    {zonePlace(zone)} time
                  </Button>
                )}
              </>
            )}
          </div>
          <FieldProblem id={`${id}-time`}>{shownTime}</FieldProblem>
        </div>
        {schedule?.kind === "reminder" ? null : (
          <RunsIn value={newChat} onChange={setNewChat}>
            {schedule !== null ? (
              chatName(places, chat)
            ) : chats.length > 1 ? (
              <SettingsSelect
                aria-label="Chat"
                value={chat}
                options={chats.map((entry) => ({
                  value: entry.id,
                  // The bot is named above.
                  label:
                    entry.title === PRIMARY_TITLE ? "Main chat" : entry.title,
                }))}
                onValueChange={(value) => {
                  setChosen(Number(value));
                }}
              />
            ) : null}
          </RunsIn>
        )}
        <div className="flex justify-end">
          <Button type="submit">
            {schedule === null ? "Create schedule" : "Save"}
          </Button>
        </div>
      </form>
    </ConnectionDialog>
  );
}

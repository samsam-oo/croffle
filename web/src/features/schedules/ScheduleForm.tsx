import {
  useEffect,
  useId,
  useRef,
  useState,
  type RefObject,
  type SubmitEvent,
} from "react";
import { flushSync } from "react-dom";

import { t, tx, type PlainKey } from "../../i18n";
import {
  Button,
  DetailDialog,
  DialogCancel,
  Input,
  SettingsSelect,
  Textarea,
} from "../../ui";
import { ZoneSelect } from "../ai/DreamIdeas";
import { BotAvatar } from "../bots/BotAvatar";
import { byteLength } from "../chat/text";
import { PRIMARY_TITLE } from "../connection";
import { displayLabels, shownTitle } from "../labels";
import { archiveIndex } from "../roster/explorer";
import { FormProblem } from "../settings/FormProblem";
import {
  createSchedule,
  RequestError,
  updateSchedule,
  type Edit,
  type Schedule,
  type Timing,
} from "./api";
import { botName, homeName, RunsIn, type Places } from "./ScheduleParts";
import {
  HERE,
  ruleWords,
  tomorrow,
  wallNow,
  weekdayName,
  WEEKDAYS,
  weekdayOf,
  zonePlace,
} from "./words";

/**
 * The rules offered here. A bot can make any other in chat; an existing one
 * keeps its rule until another is chosen.
 */
const REPEATS: readonly (readonly [Timing["repeat"], PlainKey])[] = [
  ["daily", "schedules.form.repeat.daily"],
  ["weekdays", "schedules.form.repeat.weekdays"],
  ["weekly", "schedules.form.repeat.weekly"],
  ["once", "schedules.form.repeat.once"],
];
const MAX_BYTES = 2048;

/** What can be entered about the time, whichever rule uses it. */
interface When {
  readonly repeat: Schedule["repeat"];
  readonly weekday: number;
  readonly date: string;
  readonly time: string;
  readonly zone: string;
}

function whenOf(schedule: Schedule | null): When {
  const day = tomorrow();
  if (schedule === null) {
    return {
      repeat: "daily",
      weekday: weekdayOf(day),
      date: day,
      time: "09:00",
      zone: HERE,
    };
  }
  const { at, repeat, zone } = schedule;
  return {
    repeat,
    weekday: weekdayOf(repeat === "weekly" ? at : day),
    date: repeat === "once" ? at.slice(0, 10) : day,
    time: at.slice(11, 16),
    zone,
  };
}

/** As the engine takes it; null for a rule that this form can only keep. */
function timingOf({ repeat, weekday, date, time, zone }: When): Timing | null {
  switch (repeat) {
    case "once":
      return { repeat, at: `${date}T${time}:00`, zone };
    case "weekly":
      return { repeat, weekday, time, zone };
    case "daily":
    case "weekdays":
      return { repeat, time, zone };
    default:
      return null;
  }
}

function timeProblemOf({ date, time }: When, timing: Timing): PlainKey | null {
  const once = timing.repeat === "once";
  if (once && date === "") return "schedules.form.date.missing";
  if (time === "") return "schedules.form.time.missing";
  return once && timing.at <= wallNow(timing.zone)
    ? "schedules.form.time.past"
    : null;
}

function failureOf(creating: boolean, error: unknown): PlainKey {
  switch (error instanceof RequestError ? error.code : "") {
    case "conflict":
      return creating
        ? "schedules.problem.create.changed"
        : "schedules.problem.save.changed";
    case "limited":
      return creating
        ? "schedules.problem.create.full"
        : "schedules.problem.limited";
    case "invalid":
      return "schedules.problem.refused";
    case "forbidden":
      return creating
        ? "schedules.problem.create.chat"
        : "schedules.problem.chat";
    case "unauthorized":
      return "schedules.problem.access";
    default:
      return creating
        ? "schedules.problem.create.unconfirmed"
        : "schedules.problem.save.failed";
  }
}

/**
 * The chats a schedule of `bot` can be made in, its main one first, then the
 * latest: those the chat list shows, whether private or a group.
 */
function chatsOf(places: Places, botId: number) {
  const main = Number(places.bots.find(({ id }) => id === botId)?.sessionId);
  const { chats = [], folders = [] } = places.tree ?? {};
  const { hiddenChat } = archiveIndex(folders);
  const found = chats
    .filter(
      (chat) =>
        (chat.members.length > 0
          ? chat.members.includes(botId)
          : chat.botId === botId) && !hiddenChat(chat),
    )
    .sort(
      (a, b) =>
        Number(b.id === main) - Number(a.id === main) ||
        b.activity - a.activity ||
        b.id - a.id,
    );
  const labels = displayLabels(found, ({ id, title }) =>
    id === main && title === PRIMARY_TITLE
      ? t("schedules.place.main")
      : shownTitle(title),
  );
  return {
    // A schedule brings an archived main chat back when it runs.
    preset: found[0]?.id ?? main,
    options: [...labels].map(([value, label]) => ({ value, label })),
  };
}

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
  engineKey,
  online,
  schedule,
  places,
  botId,
  returnFocus,
  onSaved,
  onReload,
  onClose,
}: {
  readonly engineKey: string;
  readonly online: boolean;
  /** The one to edit; null for a new one. */
  readonly schedule: Schedule | null;
  readonly places: Places;
  /** The bot chosen first for a new one. */
  readonly botId: number;
  readonly returnFocus: RefObject<HTMLElement | null>;
  /** With what was saved, or null when there was nothing to save. */
  readonly onSaved: (schedule: Schedule | null) => void;
  readonly onReload: () => Promise<readonly Schedule[] | null>;
  readonly onClose: () => void;
}) {
  const id = useId();
  const field = useRef<HTMLTextAreaElement>(null);
  const when = useRef<HTMLDivElement>(null);
  const zoneField = useRef<HTMLSpanElement>(null);
  const zoneButton = useRef<HTMLButtonElement>(null);
  const working = useRef(false);
  const [busy, setBusy] = useState(false);
  const [failure, setFailure] = useState<PlainKey | null>(null);
  /**
   * What the edit is of. It stays when the schedule changes meanwhile, so that
   * the engine refuses to overwrite that, and only then becomes the new one.
   */
  const [base, setBase] = useState(schedule);
  // Null for what was not touched, which then shows the schedule's own.
  const [typed, setText] = useState<string | null>(null);
  const [changes, setChanges] = useState<Partial<When>>({});
  const [place, setPlace] = useState<boolean | null>(null);
  const [first] = useState(() => whenOf(null));
  const [chosenBot, setBot] = useState(botId);
  const [chosenChat, setChat] = useState<number | null>(null);
  const [choosingZone, setChoosingZone] = useState(false);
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

  const bot = base?.bot_id ?? chosenBot;
  const name = botName(places, bot);
  const text = typed ?? base?.text ?? "";
  const newChat = place ?? base?.new_chat ?? false;
  const own = base === null ? first : whenOf(base);
  const now: When = { ...own, ...changes };
  const { repeat, weekday, date, time, zone } = now;
  const chats = chatsOf(places, bot);
  const chat = chosenChat ?? chats.preset;
  const change = (next: Partial<When>) => {
    setChanges((before) => ({ ...before, ...next }));
  };

  const dirty =
    text !== (base?.text ?? "") ||
    newChat !== (base?.new_chat ?? false) ||
    JSON.stringify(now) !== JSON.stringify(own) ||
    (base === null && (bot !== botId || chat !== chats.preset));

  const timing = timingOf(now);
  // An edit that leaves the time alone keeps the rule and the next run.
  const retimed =
    timing !== null &&
    (base === null || JSON.stringify(timing) !== JSON.stringify(timingOf(own)));

  let textProblem: string | null = null;
  if (text.trim() === "") {
    textProblem = t("schedules.form.text.missing", { bot: name });
  } else if (byteLength(text.trim()) > MAX_BYTES) {
    textProblem = t("schedules.form.text.long", { size: MAX_BYTES });
  }
  const timeProblem = retimed ? timeProblemOf(now, timing) : null;
  const shownText = tried ? textProblem : null;
  const shownTime = tried && timeProblem !== null ? t(timeProblem) : null;

  const save = async (): Promise<Schedule | null> => {
    if (base === null) {
      // Only a rule that is kept has no timing, and a new one keeps none.
      if (timing === null) return null;
      return createSchedule(engineKey, {
        bot_id: bot,
        session_id: chat,
        text: text.trim(),
        timing,
        new_chat: newChat,
      });
    }
    const edit: Edit = {
      ...(text.trim() === base.text ? {} : { text: text.trim() }),
      ...(retimed ? { timing } : {}),
      ...(newChat === base.new_chat ? {} : { new_chat: newChat }),
    };
    return Object.keys(edit).length === 0
      ? null
      : updateSchedule(engineKey, base, edit);
  };

  const submit = (event: SubmitEvent<HTMLFormElement>) => {
    event.preventDefault();
    if (working.current) return;
    setTried(true);
    setFailure(null);
    if (textProblem !== null) {
      field.current?.focus();
      return;
    }
    if (timeProblem !== null) {
      const inputs = [...(when.current?.querySelectorAll("input") ?? [])];
      (inputs.find(({ value }) => value === "") ?? inputs[0])?.focus();
      return;
    }
    working.current = true;
    setBusy(true);
    save()
      .then(onSaved, async (error: unknown) => {
        setFailure(failureOf(base === null, error));
        // What the engine has may differ from what is shown here.
        const all = await onReload();
        const latest = all?.find((entry) => entry.id === base?.id);
        if (latest !== undefined) setBase(latest);
      })
      .finally(() => {
        working.current = false;
        setBusy(false);
      });
  };

  return (
    <DetailDialog
      title={base === null ? t("schedules.new") : t("schedules.edit.title")}
      description={t("schedules.schedule")}
      action={null}
      onClose={onClose}
      onEscape={undefined}
      returnFocus={returnFocus}
      dirty={dirty}
      footer={
        <>
          <DialogCancel />
          <Button
            type="submit"
            form={`${id}-form`}
            disabled={!online}
            aria-busy={busy}
          >
            {base === null
              ? busy
                ? t("schedules.form.creating")
                : t("schedules.form.create")
              : busy
                ? t("schedules.form.saving")
                : t("schedules.form.save")}
          </Button>
        </>
      }
    >
      <form
        id={`${id}-form`}
        noValidate
        onSubmit={submit}
        className="flex flex-col gap-4"
      >
        <div className="flex flex-col gap-2">
          <div className="flex min-w-0 items-center gap-2">
            <BotAvatar name={name} botId={bot} size="tile" />
            {base === null ? (
              <SettingsSelect
                aria-label={t("schedules.bot")}
                value={bot}
                options={places.bots.map((entry) => ({
                  value: entry.id,
                  label: botName(places, entry.id),
                }))}
                onValueChange={(value) => {
                  setBot(Number(value));
                  setChat(null);
                }}
              />
            ) : (
              <span className="min-w-0 text-base wrap-anywhere">{name}</span>
            )}
          </div>
          <Textarea
            ref={field}
            aria-label={
              base?.kind === "reminder"
                ? t("schedules.reminder")
                : t("schedules.form.prompt")
            }
            aria-invalid={shownText !== null}
            aria-describedby={shownText === null ? undefined : `${id}-text`}
            placeholder={t("schedules.form.text", { bot: name })}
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
            {t("schedules.when")}
          </span>
          <div className="flex flex-wrap items-center gap-2 text-base">
            <SettingsSelect
              aria-label={t("schedules.form.repeat")}
              value={repeat}
              options={[
                ...(base !== null && timingOf(own) === null
                  ? [{ value: base.repeat, label: ruleWords(base) }]
                  : []),
                ...REPEATS.map(([value, label]) => ({
                  value,
                  label: t(label),
                })),
              ]}
              onValueChange={(value) => {
                const next =
                  REPEATS.find(([entry]) => entry === value)?.[0] ??
                  base?.repeat;
                if (next !== undefined) change({ repeat: next });
              }}
            />
            {repeat === "weekly" ? (
              <span className="flex items-center gap-2">
                {tx("schedules.form.on", {
                  day: (
                    <SettingsSelect
                      aria-label={t("schedules.form.weekday")}
                      value={weekday}
                      options={WEEKDAYS.map((value) => ({
                        value,
                        label: weekdayName(value),
                      }))}
                      onValueChange={(value) => {
                        change({ weekday: Number(value) });
                      }}
                    />
                  ),
                })}
              </span>
            ) : null}
            {repeat === "once" ? (
              <span className="flex items-center gap-2">
                {tx("schedules.form.on", {
                  day: (
                    <Input
                      compact
                      type="date"
                      aria-label={t("schedules.form.date")}
                      aria-invalid={shownTime !== null}
                      aria-describedby={
                        shownTime === null ? undefined : `${id}-time`
                      }
                      value={date}
                      className="w-min"
                      onChange={(event) => {
                        change({ date: event.currentTarget.value });
                      }}
                    />
                  ),
                })}
              </span>
            ) : null}
            {timing === null ? null : (
              <>
                <span className="flex items-center gap-2">
                  {tx("schedules.form.at", {
                    time: (
                      <Input
                        compact
                        type="time"
                        aria-label={t("schedules.form.time")}
                        aria-invalid={shownTime !== null}
                        aria-describedby={
                          shownTime === null ? undefined : `${id}-time`
                        }
                        value={time}
                        className="w-min"
                        onChange={(event) => {
                          change({ time: event.currentTarget.value });
                        }}
                      />
                    ),
                  })}
                </span>
                {choosingZone ? (
                  <span
                    ref={zoneField}
                    className="flex min-w-0"
                    onBlur={() => {
                      setChoosingZone(false);
                    }}
                  >
                    <ZoneSelect
                      label={t("schedules.zone")}
                      zone={zone}
                      disabled={false}
                      onChange={(next) => {
                        flushSync(() => {
                          change({ zone: next });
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
                      zoneField.current?.querySelector("button")?.click();
                    }}
                  >
                    {t("schedules.form.zone", { place: zonePlace(zone) })}
                  </Button>
                )}
              </>
            )}
          </div>
          <FieldProblem id={`${id}-time`}>{shownTime}</FieldProblem>
        </div>
        {base?.kind === "reminder" ||
        (base?.channel ?? null) !== null ? null : (
          <RunsIn value={newChat} onChange={setPlace}>
            {base !== null ? (
              homeName(base, places)
            ) : chats.options.length > 1 ? (
              <SettingsSelect
                aria-label={t("schedules.form.chat")}
                value={chat}
                options={chats.options}
                onValueChange={(value) => {
                  setChat(Number(value));
                }}
              />
            ) : null}
          </RunsIn>
        )}
        {online ? null : (
          <p role="status" className="text-sm text-muted-foreground">
            {t("schedules.offline")}
          </p>
        )}
        <FormProblem>{failure === null ? null : t(failure)}</FormProblem>
      </form>
    </DetailDialog>
  );
}

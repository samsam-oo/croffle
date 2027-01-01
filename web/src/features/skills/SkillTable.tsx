import { Check, Minus, Users } from "lucide-react";
import type { ReactNode, RefObject } from "react";

import { relativeTimeFormat, t, type PlainKey } from "../../i18n";
import { Button, cn } from "../../ui";
import { BotAvatar } from "../bots/BotAvatar";
import type { Bot } from "../connection";
import { botLabels } from "../labels";
import { documentDate } from "../profile/DocumentParts";
import type { Skill } from "./api";
import { SkillSwitch } from "./SkillControls";

const DAY_MS = 24 * 60 * 60_000;
const near = relativeTimeFormat({ numeric: "auto" });
const past = relativeTimeFormat();

/** Such as "today" or "3 days ago", by the days of the calendar. */
function daysAgo(time: Date): string {
  const day = (date: Date) =>
    Date.UTC(date.getFullYear(), date.getMonth(), date.getDate());
  const days = Math.max(0, Math.round((day(new Date()) - day(time)) / DAY_MS));
  return days < 2 ? near(-days, "day") : past(-days, "day");
}

/** A checkbox that shows only its box, also for some of several. */
function Pick({
  ref,
  label,
  checked,
  disabled,
  onChange,
}: {
  readonly ref?: RefObject<HTMLButtonElement | null>;
  readonly label: string;
  readonly checked: boolean | "mixed";
  readonly disabled: boolean;
  readonly onChange: (checked: boolean) => void;
}) {
  const Mark = checked === "mixed" ? Minus : Check;
  return (
    <Button
      ref={ref}
      variant="ghost"
      role="checkbox"
      aria-checked={checked}
      aria-label={label}
      disabled={disabled}
      className="
        group w-full scroll-mb-20 px-0
        hover:bg-transparent
        active:bg-transparent
      "
      onClick={() => {
        onChange(checked !== true);
      }}
    >
      <span
        aria-hidden="true"
        className={cn(
          "inline-flex h-5 w-5 items-center justify-center rounded-sm border",
          checked === false
            ? `
              border-muted-foreground bg-surface-raised
              group-hover:border-foreground
            `
            : "border-primary bg-primary text-primary-foreground",
        )}
      >
        {checked === false ? null : <Mark className="size-4" />}
      </span>
    </Button>
  );
}

/** Who can use it: a bot, how many of them, or all. */
export function UsedBy({
  skill,
  bots,
  names,
  wide,
  large = false,
}: {
  readonly skill: Skill;
  readonly bots: readonly Bot[];
  readonly names: ReadonlyMap<number, string>;
  readonly wide: boolean;
  /** On the skill's own page. */
  readonly large?: boolean;
}) {
  const ids = new Set([
    ...(skill.bot_id === null ? [] : [skill.bot_id]),
    ...(skill.bot_ids ?? []),
  ]);
  const [first, ...others] = bots.filter((bot) => ids.has(bot.id));
  let content: ReactNode;
  if (skill.visibility === "all") {
    content = (
      <>
        <Users aria-hidden="true" className="size-4 shrink-0" />
        <span className="truncate">{t("skills.allBots")}</span>
      </>
    );
  } else if (first === undefined) {
    const text = t(ids.size === 0 ? "skills.ownerRemoved" : "skills.bot");
    content = (
      <span className="truncate" title={text}>
        {text}
      </span>
    );
  } else {
    const name =
      others.length === 0
        ? (names.get(first.id) ?? first.name)
        : t("skills.bots.count", { count: others.length + 1 });
    content = (
      <>
        {[first, ...others.slice(0, 1)].map((bot) => (
          <BotAvatar key={bot.id} name={bot.name} botId={bot.id} size="sm" />
        ))}
        <span
          className={
            // Without room, two pictures say enough for two bots.
            cn(wide || others.length > 1 ? "truncate" : "sr-only")
          }
        >
          {name}
        </span>
      </>
    );
  }
  return (
    <span
      className={cn(
        "flex w-full min-w-0 items-center",
        large
          ? "gap-2 text-sm text-foreground"
          : "gap-1 text-xs text-muted-foreground",
        !wide && "justify-end",
      )}
    >
      {content}
    </span>
  );
}

/** One page of skills, a line each, to open, choose and turn on or off. */
export function SkillTable({
  engineKey,
  skills,
  bots,
  chosen,
  wide,
  online,
  locked,
  openId,
  all,
  onOpen,
  onChoose,
  onChanged,
  onProblem,
  remember,
}: {
  readonly engineKey: string;
  readonly skills: readonly Skill[];
  readonly bots: readonly Bot[];
  readonly chosen: ReadonlyMap<number, unknown>;
  /** Room for every column. */
  readonly wide: boolean;
  readonly online: boolean;
  /** The chosen ones are being changed. */
  readonly locked: boolean;
  readonly openId: string | null;
  /** The checkbox for the whole page. */
  readonly all: RefObject<HTMLButtonElement | null>;
  readonly onOpen: (id: number) => void;
  readonly onChoose: (skills: readonly Skill[], checked: boolean) => void;
  readonly onChanged: (skill: Skill) => void;
  readonly onProblem: (problem: PlainKey | null) => void;
  /** Takes the button of the skill that is open. */
  readonly remember: (button: HTMLButtonElement | null) => void;
}) {
  const names = botLabels(bots);
  const count = skills.filter(({ id }) => chosen.has(id)).length;
  return (
    <table
      aria-label={t("settings.page.skills")}
      className="
        w-full table-fixed border-separate border-spacing-0 text-left text-sm
        select-none
      "
    >
      <thead className="text-xs text-muted-foreground">
        <tr className="*:p-0 *:font-normal">
          <th
            scope="col"
            className="
              w-10
              pointer-coarse:w-12
            "
          >
            <Pick
              ref={all}
              label={t("skills.select.page")}
              checked={count === 0 ? false : count === skills.length || "mixed"}
              disabled={locked}
              onChange={(checked) => {
                onChoose(skills, checked);
              }}
            />
          </th>
          <th scope="col">{t("skills.skill")}</th>
          <th
            scope="col"
            className={cn(
              wide
                ? "w-1/6"
                : `
                  w-24 text-right
                  sm:w-1/4
                `,
            )}
          >
            <span className={cn(!wide && "pr-3")}>
              {t("skills.column.bots")}
            </span>
          </th>
          {wide ? (
            <>
              <th scope="col" className="w-24">
                {t("skills.column.updated")}
              </th>
              <th scope="col" className="w-16">
                {t("skills.switch")}
              </th>
            </>
          ) : null}
        </tr>
      </thead>
      <tbody>
        {skills.map((skill) => {
          const { id, title, summary } = skill;
          const picked = chosen.has(id);
          const updated = new Date(skill.updated_at);
          return (
            <tr
              key={id}
              className={cn(
                `
                  *:h-10 *:p-0
                  *:first:rounded-l-lg
                  *:last:rounded-r-lg
                  pointer-coarse:*:h-11
                `,
                picked ? "*:bg-selected" : "hover:*:bg-muted",
              )}
            >
              <td>
                <Pick
                  label={t("skills.select", { title })}
                  checked={picked}
                  disabled={locked}
                  onChange={(checked) => {
                    onChoose([skill], checked);
                  }}
                />
              </td>
              <td>
                <Button
                  ref={String(id) === openId ? remember : undefined}
                  variant="ghost"
                  className="
                    w-full scroll-mb-20 justify-start px-0 pr-3 text-left
                    font-normal
                    hover:bg-transparent
                    active:bg-transparent
                  "
                  onClick={() => {
                    onOpen(id);
                  }}
                >
                  <span className="truncate">
                    <bdi
                      className={cn(
                        "font-medium text-foreground",
                        !wide && "text-base",
                      )}
                    >
                      {title}
                    </bdi>
                    {wide && summary.trim() !== "" ? (
                      <span className="ml-2 text-xs text-muted-foreground">
                        {summary}
                      </span>
                    ) : null}
                  </span>
                </Button>
              </td>
              <td>
                <span className="flex min-w-0 pr-3">
                  <UsedBy skill={skill} bots={bots} names={names} wide={wide} />
                </span>
              </td>
              {wide ? (
                <>
                  <td>
                    <time
                      dateTime={skill.updated_at}
                      title={documentDate(updated)}
                      className="
                        text-xs whitespace-nowrap text-muted-foreground
                      "
                    >
                      {daysAgo(updated)}
                    </time>
                  </td>
                  <td>
                    <span className="flex">
                      <SkillSwitch
                        engineKey={engineKey}
                        skill={skill}
                        label={t("skills.enable", { title })}
                        disabled={!online || locked}
                        onChanged={onChanged}
                        onProblem={onProblem}
                      />
                    </span>
                  </td>
                </>
              ) : null}
            </tr>
          );
        })}
      </tbody>
    </table>
  );
}

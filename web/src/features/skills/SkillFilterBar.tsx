import { Search, SlidersHorizontal } from "lucide-react";
import { useId, useState } from "react";

import { formatNumber, t } from "../../i18n";
import { Button, cn, Input, SettingsSelect } from "../../ui";
import type { Bot } from "../connection";
import { botLabels } from "../labels";
import type { SkillFilters, SkillPage, SkillVisibility } from "./api";

/** What the list shows first: everything, the last changed on top. */
export const NO_FILTERS: SkillFilters = { query: "", sort: "updated" };

const STATES = [undefined, true, false] as const;
const SCOPES: readonly SkillVisibility[] = ["owner", "selected", "all"];
const ANY = "any";

/** Search, filters and order; without room, the last two behind a button. */
export function SkillFilterBar({
  filters,
  counts,
  bots,
  wide,
  locked,
  onChange,
}: {
  readonly filters: SkillFilters;
  /** Unknown until the first answer. */
  readonly counts: Pick<SkillPage, "enabled" | "disabled"> | undefined;
  readonly bots: readonly Bot[];
  /** Room for all of them. */
  readonly wide: boolean;
  readonly locked: boolean;
  readonly onChange: (filters: SkillFilters) => void;
}) {
  const id = useId();
  const [open, setOpen] = useState(false);
  const { query = "", enabled, visibility, botId, sort } = filters;
  const states = STATES.map((state) => {
    const label = t(
      state === undefined
        ? "skills.filter.all"
        : state
          ? "skills.enabled"
          : "skills.disabled",
    );
    const count =
      counts === undefined
        ? undefined
        : state === undefined
          ? counts.enabled + counts.disabled
          : state
            ? counts.enabled
            : counts.disabled;
    return {
      state,
      label:
        count === undefined ? label : [label, formatNumber(count)].join(" "),
    };
  });
  const scope = (
    <SettingsSelect
      aria-label={t("skills.filter.scope")}
      value={visibility ?? ANY}
      disabled={locked}
      options={[
        { value: ANY, label: t("skills.filter.scope.any") },
        { value: "owner", label: t("skills.filter.scope.one") },
        { value: "selected", label: t("skills.selectedBots") },
        { value: "all", label: t("skills.allBots") },
      ]}
      onValueChange={(value) => {
        onChange({
          ...filters,
          visibility: SCOPES.find((known) => known === value),
        });
      }}
    />
  );
  const order = (
    <SettingsSelect
      aria-label={t("skills.sort")}
      value={sort ?? "title"}
      disabled={locked}
      options={[
        { value: "updated", label: t("skills.sort.updated") },
        { value: "title", label: t("skills.sort.title") },
      ]}
      onValueChange={(value) => {
        onChange({ ...filters, sort: value === "title" ? "title" : "updated" });
      }}
    />
  );
  return (
    <div className="flex min-w-0 flex-col gap-3 pb-1">
      <div className="flex min-w-0 items-center gap-3">
        <div className="relative min-w-0 flex-1">
          <Search
            aria-hidden="true"
            className="
              absolute inset-y-0 left-3 my-auto size-4 text-muted-foreground
            "
          />
          <Input
            aria-label={t("skills.search")}
            placeholder={t("skills.search")}
            maxLength={256}
            disabled={locked}
            className="w-full rounded-full pl-10"
            value={query}
            onChange={(event) => {
              onChange({ ...filters, query: event.currentTarget.value });
            }}
          />
        </div>
        {wide ? (
          <div
            role="group"
            aria-label={t("skills.filter.state")}
            className="flex shrink-0 gap-0.5 rounded-full bg-input p-1"
          >
            {states.map(({ state, label }) => (
              <Button
                key={String(state)}
                variant="ghost"
                size="sm"
                aria-pressed={enabled === state}
                disabled={locked}
                className="
                  rounded-full px-4 text-sm tabular-nums
                  aria-pressed:bg-surface-raised aria-pressed:font-semibold
                  aria-pressed:text-foreground aria-pressed:shadow-sm
                  aria-pressed:hover:bg-surface-raised
                  aria-pressed:hover:text-foreground
                  aria-pressed:active:bg-surface-raised
                "
                onClick={() => {
                  if (enabled !== state)
                    onChange({ ...filters, enabled: state });
                }}
              >
                {label}
              </Button>
            ))}
          </div>
        ) : null}
      </div>
      <div className="flex min-w-0 items-center gap-2">
        {wide ? null : (
          <SettingsSelect
            aria-label={t("skills.filter.state")}
            value={String(enabled)}
            disabled={locked}
            options={states.map(({ state, label }) => ({
              value: String(state),
              label,
            }))}
            onValueChange={(value) => {
              onChange({
                ...filters,
                enabled: STATES.find((state) => String(state) === value),
              });
            }}
          />
        )}
        <SettingsSelect
          aria-label={t("skills.bot")}
          value={botId ?? ANY}
          disabled={locked}
          options={[
            { value: ANY, label: t("skills.filter.bot.any") },
            ...[...botLabels(bots)].map(([value, label]) => ({ value, label })),
          ]}
          onValueChange={(value) => {
            onChange({
              ...filters,
              botId: bots.find((bot) => String(bot.id) === value)?.id,
            });
          }}
        />
        {wide ? scope : null}
        <span className="ml-auto flex shrink-0">
          {wide ? (
            order
          ) : (
            <Button
              variant="ghost"
              size="icon"
              aria-label={t("skills.filter.more")}
              title={t("skills.filter.more")}
              aria-expanded={open}
              aria-controls={open ? id : undefined}
              className={cn(
                (open || visibility !== undefined) &&
                  "bg-secondary text-foreground",
              )}
              onClick={() => {
                setOpen(!open);
              }}
            >
              <SlidersHorizontal aria-hidden="true" className="size-5" />
            </Button>
          )}
        </span>
      </div>
      {!wide && open ? (
        <div id={id} className="flex min-w-0 flex-wrap items-center gap-2">
          {scope}
          {order}
        </div>
      ) : null}
    </div>
  );
}

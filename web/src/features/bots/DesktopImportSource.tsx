import { useId } from "react";

import { Button, Checkbox, cn, SettingsSelect } from "../../ui";
import { Problem } from "../settings/Problem";
import type { DesktopBot } from "./desktopImport";

export interface DesktopChoice {
  readonly bots: readonly DesktopBot[];
  readonly selected: DesktopBot | undefined;
  readonly history: boolean;
  readonly problem: string | null;
}

interface Props {
  readonly choice: DesktopChoice;
  readonly loading: boolean;
  readonly disabled: boolean;
  readonly manual: boolean;
  readonly onChange: (next: DesktopChoice) => void;
  readonly onLoad: () => void;
  readonly onManual: () => void;
  readonly onRetry: () => void;
}

export function DesktopImportSource({
  choice,
  loading,
  disabled,
  manual,
  onChange,
  onLoad,
  onManual,
  onRetry,
}: Props) {
  const field = useId();
  const { bots, selected, history, problem } = choice;
  return (
    <div className="flex min-w-0 flex-col gap-4 text-sm">
      {bots.length ? (
        <>
          <div
            className="
              flex min-w-0 flex-col gap-2
              *:*:w-full *:*:justify-between *:*:py-2
            "
          >
            <label
              className="
                text-sm font-medium text-foreground
                max-lg:text-base
              "
              htmlFor={field}
            >
              Detected bot
            </label>
            <SettingsSelect
              id={field}
              mobileField
              disabled={disabled}
              value={selected?.id ?? ""}
              options={[
                { value: "", label: "Choose a bot", disabled: true },
                ...bots.map(({ id, label }) => ({ value: id, label })),
              ]}
              onValueChange={(id) => {
                onChange({
                  bots,
                  selected: bots.find((bot) => bot.id === id),
                  history: false,
                  problem: null,
                });
              }}
            />
          </div>
          <div>
            <Checkbox
              label="Include chat history"
              className="font-medium"
              aria-describedby={`${field}-hint`}
              checked={history}
              disabled={!selected || disabled}
              onCheckedChange={(checked) => {
                onChange({ ...choice, history: checked, problem: null });
              }}
            />
            <p
              id={`${field}-hint`}
              className="pl-8 text-xs text-muted-foreground"
            >
              Files stay on this device until you create the bot. History can
              expose secrets, full chats and the entire Hermes state.db.
              <span className={cn(history ? "mt-1 block" : "sr-only")}>
                Stop writes before loading. For databases over 64 MiB (up to 8
                GiB) or with a stable WAL, an updated app loads a smaller copy
                with recent chats.
              </span>
            </p>
          </div>
          <div className="flex flex-wrap items-center gap-2">
            <Button disabled={!selected || disabled} onClick={onLoad}>
              {loading ? "Loading bot…" : "Load bot"}
            </Button>
            {manual ? null : (
              <Button
                size="sm"
                variant="ghost"
                disabled={disabled}
                onClick={onManual}
              >
                Can&apos;t find your bot?
              </Button>
            )}
          </div>
        </>
      ) : problem === null ? (
        <p role="status" className="text-muted-foreground">
          No local bots found.
        </p>
      ) : null}
      <Problem>{problem}</Problem>
      {manual ? (
        <Button size="sm" variant="ghost" onClick={onRetry}>
          Search again
        </Button>
      ) : null}
    </div>
  );
}

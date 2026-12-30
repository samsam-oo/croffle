import { useId } from "react";

import { t, type PlainKey } from "../../i18n";
import { Button, Checkbox, SettingsSelect } from "../../ui";
import { Problem } from "../settings/Problem";
import { desktopBotLabel, type DesktopBot } from "./desktopImport";
import { isMausBot } from "./openMausBot";

export interface DesktopChoice {
  readonly bots: readonly DesktopBot[];
  readonly selected: DesktopBot | undefined;
  readonly history: boolean;
  readonly problem: PlainKey | null;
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
              {t("bots.detect.title")}
            </label>
            <SettingsSelect
              id={field}
              mobileField
              disabled={disabled}
              value={selected?.id ?? ""}
              options={[
                { value: "", label: t("bots.detect.choose"), disabled: true },
                ...bots.map((bot) => ({
                  value: bot.id,
                  label: desktopBotLabel(bot),
                })),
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
          {selected !== undefined && isMausBot(selected.id) ? null : (
            <Checkbox
              label={t("bots.load.history")}
              className="font-medium"
              checked={history}
              disabled={!selected || disabled}
              onCheckedChange={(checked) => {
                onChange({ ...choice, history: checked, problem: null });
              }}
            />
          )}
          <div className="flex flex-wrap items-center gap-2">
            <Button disabled={!selected || disabled} onClick={onLoad}>
              {loading ? t("bots.load.bot.loading") : t("bots.load.bot")}
            </Button>
            {manual ? null : (
              <Button
                size="sm"
                variant="ghost"
                disabled={disabled}
                onClick={onManual}
              >
                {t("bots.detect.manual")}
              </Button>
            )}
          </div>
        </>
      ) : problem === null ? (
        <p role="status" className="text-muted-foreground">
          {t("bots.detect.noneLocal")}
        </p>
      ) : null}
      <Problem>{problem && t(problem)}</Problem>
      {manual ? (
        <Button size="sm" variant="ghost" onClick={onRetry}>
          {t("bots.detect.again")}
        </Button>
      ) : null}
    </div>
  );
}

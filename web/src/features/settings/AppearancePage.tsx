import { ArrowUp, Check, Search, Settings } from "lucide-react";
import { useState } from "react";

import { setLocale, systemLocale, useLocaleChoice, useT } from "../../i18n";
import { isLanguage } from "../../preferences";
import {
  Button,
  SettingsGroup,
  SettingsRow,
  SettingsSection,
  SettingsSelect,
  ThemeScope,
  cn,
} from "../../ui";
import { BotAvatar } from "../bots/BotAvatar";
import type { ThemeChoice } from "../theme/theme";
import { Problem } from "./Problem";

const THEMES = [
  { theme: "light", name: "settings.theme.light" },
  { theme: "dark", name: "settings.theme.dark" },
  { theme: "system", name: "settings.theme.system" },
] as const;

/**
 * A miniature of the app in one theme, drawn with that theme's tokens: the
 * roster rail with the selected bot, the conversation, and the composer.
 */
function Preview({ theme }: { readonly theme: ThemeChoice }) {
  const t = useT();
  const rail = (
    <span className="flex w-1/3 flex-col bg-sidebar px-1">
      <Search aria-hidden="true" className="size-4 text-muted-foreground" />
      {THEMES.map((option, index) => (
        <span
          key={option.theme}
          className={cn(
            "flex min-w-0 items-center gap-1 rounded-sm",
            index === 0 && "bg-selected",
          )}
        >
          <BotAvatar name={t(option.name)} size="sm" />
          <span className="h-1 flex-1 rounded-full bg-muted-foreground/40" />
        </span>
      ))}
      <Settings
        aria-hidden="true"
        className="mt-auto size-4 text-muted-foreground"
      />
    </span>
  );
  return (
    <ThemeScope theme={theme === "system" ? "light" : theme}>
      <span
        aria-hidden="true"
        className="
          flex h-24 w-full overflow-hidden rounded-lg border border-border
          bg-background
        "
      >
        {theme === "system" ? (
          <ThemeScope theme="dark">{rail}</ThemeScope>
        ) : (
          rail
        )}
        <span className="flex min-w-0 flex-1 flex-col gap-1 p-2">
          <span
            className="
              mx-auto flex items-center gap-1 rounded-full bg-surface-raised
              px-1
            "
          >
            <BotAvatar name={t("settings.theme.light")} size="sm" />
            <span className="h-1 w-4 rounded-full bg-muted-foreground/40" />
          </span>
          <span className="h-2 w-2/3 rounded-md bg-bubble-other" />
          <span className="ml-auto h-2 w-1/2 rounded-md bg-bubble-self" />
          <span className="h-2 w-3/5 rounded-md bg-bubble-other" />
          <span
            className="
              mt-auto flex h-4 items-center justify-end rounded-md bg-input px-1
            "
          >
            <ArrowUp
              aria-hidden="true"
              className="size-4 rounded-full bg-primary text-primary-foreground"
            />
          </span>
        </span>
      </span>
    </ThemeScope>
  );
}

/** Each language goes by its own name, so that its speakers find it. */
function LanguageSetting() {
  const t = useT();
  const choice = useLocaleChoice();
  const system = systemLocale();
  const [failed, setFailed] = useState(false);
  const choose = (value: string) => {
    if (!isLanguage(value)) return;
    setFailed(false);
    setLocale(value).catch(() => {
      setFailed(true);
    });
  };
  return (
    <>
      <SettingsRow
        id="language"
        label={t("settings.language")}
        control={
          <SettingsSelect
            aria-label={t("settings.language")}
            value={choice}
            options={[
              {
                value: "system",
                label: `${t("settings.language.system")} · ${system === "ko" ? "한국어" : "English"}`,
              },
              { value: "en", label: "English" },
              { value: "ko", label: "한국어" },
            ]}
            onValueChange={choose}
          />
        }
      />
      <Problem>{failed ? t("settings.language.failed") : null}</Problem>
    </>
  );
}

/**
 * Preview each choice side by side. The theme and the language apply at once,
 * to this browser or app only, which remembers them.
 */
export function AppearancePage({
  theme,
  onChooseTheme,
}: {
  readonly theme: ThemeChoice;
  readonly onChooseTheme: (theme: ThemeChoice) => void;
}) {
  const t = useT();
  return (
    <SettingsSection title={t("settings.appearance")}>
      <SettingsGroup id="theme">
        <div
          role="group"
          aria-label={t("settings.theme")}
          className="grid grid-cols-3 gap-2 p-2"
        >
          {THEMES.map((option) => {
            const chosen = option.theme === theme;
            return (
              <Button
                key={option.theme}
                variant="ghost"
                aria-pressed={chosen}
                onClick={() => {
                  if (!chosen) onChooseTheme(option.theme);
                }}
                className={cn(
                  `
                    min-w-0 flex-col items-stretch gap-2 rounded-xl border p-1
                    aria-pressed:bg-background aria-pressed:text-foreground
                    aria-pressed:hover:bg-background
                    aria-pressed:hover:text-foreground
                    aria-pressed:active:bg-background
                    lg:p-2
                  `,
                  chosen
                    ? "border-foreground bg-background"
                    : "border-transparent",
                )}
              >
                <Preview theme={option.theme} />
                <span className="flex items-center justify-center gap-1">
                  {t(option.name)}
                  {chosen ? (
                    <Check
                      aria-hidden="true"
                      className="
                        size-4 rounded-full bg-foreground text-background
                      "
                    />
                  ) : null}
                </span>
              </Button>
            );
          })}
        </div>
        <LanguageSetting />
      </SettingsGroup>
    </SettingsSection>
  );
}

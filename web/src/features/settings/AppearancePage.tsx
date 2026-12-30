import { Check } from "lucide-react";
import { useState } from "react";

import { setLocale, useLocaleChoice, useT } from "../../i18n";
import { isLanguage } from "../../preferences";
import {
  Button,
  SettingsGroup,
  SettingsRow,
  SettingsSection,
  SettingsSelect,
  ThemeScope,
} from "../../ui";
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
  const rail = (
    <span className="flex w-1/3 flex-col gap-1 bg-sidebar p-1">
      <span className="flex items-center rounded-sm bg-selected p-1">
        <span className="mr-1 h-2 w-2 rounded-full bg-avatar-caramel" />
        <span className="h-1 flex-1 rounded-full bg-foreground" />
      </span>
      <span className="flex items-center p-1">
        <span className="mr-1 h-2 w-2 rounded-full bg-avatar-berry" />
        <span className="h-1 w-1/2 rounded-full bg-muted-foreground" />
      </span>
      <span className="flex items-center p-1">
        <span className="mr-1 h-2 w-2 rounded-full bg-avatar-mint" />
        <span className="h-1 w-2/3 rounded-full bg-muted-foreground" />
      </span>
    </span>
  );
  return (
    <ThemeScope theme={theme === "system" ? "light" : theme}>
      <span
        aria-hidden="true"
        className="flex h-24 w-full overflow-hidden rounded-lg bg-background"
      >
        {theme === "system" ? (
          <ThemeScope theme="dark">{rail}</ThemeScope>
        ) : (
          rail
        )}
        <span className="flex min-w-0 flex-1 flex-col gap-1 p-2">
          <span className="h-3 w-2/3 rounded-md bg-bubble-other" />
          <span className="ml-auto h-3 w-1/2 rounded-md bg-bubble-self" />
          <span className="h-3 w-3/5 rounded-md bg-bubble-other" />
          <span
            className="
              mt-auto flex h-4 items-center justify-end rounded-md bg-input px-1
            "
          >
            <span className="h-2 w-2 rounded-full bg-primary" />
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
  const [failed, setFailed] = useState(false);
  const choose = (value: string) => {
    if (!isLanguage(value)) return;
    setFailed(false);
    setLocale(value).catch(() => {
      setFailed(true);
    });
  };
  return (
    <SettingsGroup>
      <SettingsRow
        id="language"
        label={t("settings.language")}
        control={
          <SettingsSelect
            aria-label={t("settings.language")}
            value={choice}
            options={[
              { value: "system", label: t("settings.language.system") },
              { value: "en", label: "English" },
              { value: "ko", label: "한국어" },
            ]}
            onValueChange={choose}
          />
        }
      />
      <Problem>{failed ? t("settings.language.failed") : null}</Problem>
    </SettingsGroup>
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
                className="flex-col items-stretch gap-2 rounded-xl p-2"
              >
                <Preview theme={option.theme} />
                <span className="flex items-center justify-center gap-1">
                  {t(option.name)}
                  {chosen ? (
                    <Check aria-hidden="true" className="size-4" />
                  ) : null}
                </span>
              </Button>
            );
          })}
        </div>
      </SettingsGroup>
      <LanguageSetting />
    </SettingsSection>
  );
}

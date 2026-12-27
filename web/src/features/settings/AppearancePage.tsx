import { isTauri } from "@tauri-apps/api/core";
import { Check } from "lucide-react";

import { keepsPreferences } from "../../preferences";
import {
  Button,
  cn,
  SettingsGroup,
  SettingsSection,
  ThemeScope,
} from "../../ui";
import { inWindowsApp } from "../../windows";
import type { ThemeChoice } from "../theme/theme";

const THEMES = [
  { theme: "light", name: "Light" },
  { theme: "dark", name: "Dark" },
] as const;
const WINDOWS_THEMES = [
  ...THEMES,
  { theme: "system", name: "System" },
] as const;

/**
 * A miniature of the app in one theme, drawn with that theme's tokens: the
 * roster rail with the selected bot, the conversation, and the composer.
 */
function Preview({ theme }: { readonly theme: ThemeChoice }) {
  const rail = (
    <span className="flex w-1/3 flex-col gap-1 bg-sidebar p-1">
      <span className="flex items-center rounded-sm bg-selected p-1">
        <span className="mr-1 h-2 w-2 rounded-full bg-avatar-pine" />
        <span className="h-1 flex-1 rounded-full bg-foreground" />
      </span>
      <span className="flex items-center p-1">
        <span className="mr-1 h-2 w-2 rounded-full bg-avatar-clay" />
        <span className="h-1 w-1/2 rounded-full bg-muted-foreground" />
      </span>
      <span className="flex items-center p-1">
        <span className="mr-1 h-2 w-2 rounded-full bg-avatar-blue" />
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

/**
 * Preview each choice side by side. The theme applies at once, to
 * this browser or app only, which remembers it. An app that does not keep
 * the preferences, as on iOS, forgets it when it is closed.
 */
export function AppearancePage({
  theme,
  onChooseTheme,
}: {
  readonly theme: ThemeChoice;
  readonly onChooseTheme: (theme: ThemeChoice) => void;
}) {
  const windows = inWindowsApp() && keepsPreferences();
  const inApp = isTauri();
  const host = inApp ? "this app" : "this browser";
  const remembered = !inApp || keepsPreferences();
  return (
    <SettingsSection
      title="Appearance"
      description={
        windows
          ? "System follows Windows. Your choice is saved in this app for this server."
          : remembered
            ? `Your theme is saved only in ${host}.`
            : "This app starts in Light each time it opens."
      }
    >
      <SettingsGroup id="theme">
        <div
          role="group"
          aria-label="Theme"
          className={cn(
            "grid gap-2 p-2",
            windows ? "grid-cols-3" : "grid-cols-2",
          )}
        >
          {(windows ? WINDOWS_THEMES : THEMES).map((option) => {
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
                  {option.name}
                  {chosen ? (
                    <Check aria-hidden="true" className="size-4" />
                  ) : null}
                </span>
              </Button>
            );
          })}
        </div>
      </SettingsGroup>
    </SettingsSection>
  );
}

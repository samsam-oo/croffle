import { Check } from "lucide-react";
import { useId, useState } from "react";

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
import { botFigure } from "../bots/botFigure";
import type { ThemeChoice } from "../theme/theme";
import { Problem } from "./Problem";

const THEMES = [
  { theme: "light", name: "settings.theme.light" },
  { theme: "dark", name: "settings.theme.dark" },
  { theme: "system", name: "settings.theme.system" },
] as const;

/** The bots down the side of the miniature, each with its own color. */
const FIGURES = ["Maple", "Juniper", "Atlas", "Quill"];

/**
 * The app's window over a wallpaper, drawn with the tokens of the theme
 * around it. `half` leaves only what is right of a slanted cut, to lie over
 * the other theme.
 */
function Miniature({
  dark = false,
  half = false,
}: {
  readonly dark?: boolean;
  readonly half?: boolean;
}) {
  const id = useId();
  return (
    <svg
      viewBox="0 0 200 148"
      className={cn("block w-full", half && "absolute inset-0")}
    >
      <defs>
        <linearGradient id={`${id}-sky`} x1="0" y1="0" x2="1" y2="1">
          <stop
            offset="0"
            stopColor="currentColor"
            stopOpacity={dark ? 0.34 : 0.38}
            className={cn(dark ? "text-avatar-berry" : "text-avatar-caramel")}
          />
          <stop
            offset="1"
            stopColor="currentColor"
            stopOpacity={dark ? 0.2 : 0.24}
            className={cn(dark ? "text-avatar-mint" : "text-avatar-berry")}
          />
        </linearGradient>
        <clipPath id={`${id}-window`}>
          <rect x="16" y="18" width="168" height="150" rx="12" />
        </clipPath>
        <clipPath id={`${id}-cut`}>
          <path d="M116 0H200V148H86Z" />
        </clipPath>
      </defs>
      <g clipPath={half ? `url(#${id}-cut)` : undefined}>
        <rect width="200" height="148" className="fill-background" />
        <rect width="200" height="148" fill={`url(#${id}-sky)`} />
        <g clipPath={`url(#${id}-window)`}>
          <rect
            x="16"
            y="18"
            width="168"
            height="150"
            className="fill-background"
          />
          <rect
            x="16"
            y="18"
            width="60"
            height="150"
            className="fill-sidebar"
          />
        </g>
        <rect
          x="16"
          y="18"
          width="168"
          height="150"
          rx="12"
          fill="none"
          className="stroke-border"
        />
        <g className="fill-muted-foreground" opacity="0.4">
          <circle cx="27" cy="29" r="2.5" />
          <circle cx="35" cy="29" r="2.5" />
          <circle cx="43" cy="29" r="2.5" />
        </g>
        <rect
          x="23"
          y="38"
          width="47"
          height="22"
          rx="6"
          className="fill-selected"
        />
        {FIGURES.map((name, index) => {
          const y = 41 + index * 28;
          return (
            <g key={name} className="fill-muted-foreground">
              <image
                href={botFigure(name, "low")}
                x="26"
                y={y}
                width="16"
                height="16"
              />
              <rect
                x="47"
                y={y + 2}
                width={index % 2 === 0 ? 13 : 17}
                height="4"
                rx="2"
                opacity="0.55"
              />
              <rect
                x="47"
                y={y + 10}
                width="19"
                height="4"
                rx="2"
                opacity="0.22"
              />
            </g>
          );
        })}
        <g className="fill-bubble-other">
          <rect x="86" y="30" width="66" height="26" rx="9" />
          <rect x="86" y="90" width="58" height="18" rx="9" />
        </g>
        <rect
          x="130"
          y="64"
          width="44"
          height="18"
          rx="9"
          className="fill-bubble-self"
        />
        <g className="fill-muted-foreground" opacity="0.4">
          <rect x="93" y="37" width="48" height="4" rx="2" />
          <rect x="93" y="45" width="30" height="4" rx="2" />
          <rect x="93" y="97" width="33" height="4" rx="2" />
        </g>
        <rect
          x="137"
          y="71"
          width="30"
          height="4"
          rx="2"
          opacity="0.6"
          className="fill-muted-foreground"
        />
      </g>
    </svg>
  );
}

/** What the app looks like in a theme; the system's may be either. */
function Preview({ theme }: { readonly theme: ThemeChoice }) {
  return (
    <span
      aria-hidden="true"
      className="relative block overflow-hidden rounded-lg"
    >
      <ThemeScope theme={theme === "dark" ? "dark" : "light"}>
        <Miniature dark={theme === "dark"} />
      </ThemeScope>
      {theme === "system" ? (
        <ThemeScope theme="dark">
          <Miniature dark half />
        </ThemeScope>
      ) : null}
    </span>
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
          className="
            grid grid-cols-3 gap-1 p-2
            sm:gap-2 sm:p-3
          "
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
                className="
                  group min-w-0 flex-col items-stretch gap-2 rounded-xl p-0 pb-1
                  hover:bg-transparent
                  active:bg-transparent
                  aria-pressed:bg-transparent aria-pressed:text-foreground
                  aria-pressed:hover:bg-transparent
                  aria-pressed:hover:text-foreground
                  aria-pressed:active:bg-transparent
                "
              >
                <span
                  className={cn(
                    "rounded-xl p-1 ring-2",
                    chosen
                      ? "ring-foreground"
                      : `
                        ring-transparent
                        group-hover:ring-border
                      `,
                  )}
                >
                  <Preview theme={option.theme} />
                </span>
                <span className="flex items-center justify-center gap-1">
                  {t(option.name)}
                  {chosen ? (
                    <Check
                      aria-hidden="true"
                      className="
                        size-4 rounded-full bg-foreground p-0.5 text-background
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

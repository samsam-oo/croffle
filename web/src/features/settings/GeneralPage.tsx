import { ArrowUpRight, FolderHeart } from "lucide-react";
import type { ReactNode } from "react";

import { useT } from "../../i18n";
import {
  Button,
  SettingsGroup,
  SettingsPage,
  SettingsRow,
  SettingsSection,
  cn,
} from "../../ui";
import type { ChatEvent } from "../connection";
import { navigate } from "../shell/navigation";
import type { ThemeChoice } from "../theme/theme";
import { AccountPreference } from "./AccountPreference";
import { AppearancePage } from "./AppearancePage";
import { autoOrganize } from "./api";
import { OrganizationContext } from "./organizationContext";
import { PrivacyPage } from "./PrivacyPage";
import { useHasKeyboard } from "./ShortcutsPage";
import type { Telemetry } from "./useTelemetry";

function GeneralFooter({
  telemetry,
  keyboard,
}: {
  readonly telemetry: Telemetry;
  readonly keyboard: boolean;
}) {
  return (
    <div className={cn("grid gap-6", keyboard && "lg:grid-cols-2")}>
      {keyboard && <MessageInput />}
      <PrivacyPage telemetry={telemetry} />
    </div>
  );
}

function MessageInput() {
  const t = useT();
  return (
    <SettingsSection title={t("ai.input")}>
      <SettingsGroup>
        <SettingsRow
          label={t("ai.input.enter")}
          description={t("ai.input.hint")}
          control={
            <Button
              size="sm"
              variant="ghost"
              onClick={() => {
                navigate("settings", "shortcuts");
              }}
            >
              {t("shortcuts.title")}
              <ArrowUpRight aria-hidden="true" className="size-4" />
            </Button>
          }
        />
      </SettingsGroup>
    </SettingsSection>
  );
}

export function GeneralPage({
  theme,
  onChooseTheme,
  telemetry,
  events,
  online,
  engineKey,
  children,
}: {
  readonly theme: ThemeChoice;
  readonly onChooseTheme: (theme: ThemeChoice) => void;
  readonly telemetry: Telemetry;
  readonly events: readonly ChatEvent[] | undefined;
  readonly online: boolean;
  readonly engineKey: string;
  readonly children?: ReactNode;
}) {
  const t = useT();
  const keyboard = useHasKeyboard();
  const auto = (
    <AccountPreference
      engineKey={engineKey}
      online={online}
      events={events}
      setting="chats.auto_organize"
      request={autoOrganize}
      id="auto-topic"
      label={t("ai.organize.auto")}
      description={t("ai.organize.hint")}
      leading={
        <FolderHeart
          className="
            size-5 shrink-0
            max-lg:hidden
          "
        />
      }
    />
  );
  return (
    <SettingsPage
      title={t("settings.page.general")}
      description={t("ai.general.about")}
    >
      <AppearancePage theme={theme} onChooseTheme={onChooseTheme} />
      {children === null || children === undefined ? (
        <SettingsSection
          title={t("ai.organize")}
          description={t("ai.organize.note")}
        >
          <SettingsGroup>{auto}</SettingsGroup>
        </SettingsSection>
      ) : (
        <OrganizationContext.Provider value={auto}>
          {children}
        </OrganizationContext.Provider>
      )}
      <GeneralFooter telemetry={telemetry} keyboard={keyboard} />
    </SettingsPage>
  );
}

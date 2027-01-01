import { FolderHeart } from "lucide-react";
import type { ReactNode } from "react";

import { useT } from "../../i18n";
import { SettingsGroup, SettingsPage, SettingsSection } from "../../ui";
import type { ChatEvent } from "../connection";
import type { ThemeChoice } from "../theme/theme";
import { AccountPreference } from "./AccountPreference";
import { AppearancePage } from "./AppearancePage";
import { autoOrganize } from "./api";
import { OrganizationContext } from "./organizationContext";
import { PrivacyPage } from "./PrivacyPage";
import type { Telemetry } from "./useTelemetry";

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
  const auto = (
    <AccountPreference
      engineKey={engineKey}
      online={online}
      events={events}
      setting="chats.auto_organize"
      request={autoOrganize}
      id="auto-topic"
      label={t("ai.organize.auto")}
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
    <SettingsPage title={t("settings.page.general")}>
      <AppearancePage theme={theme} onChooseTheme={onChooseTheme} />
      {children === null || children === undefined ? (
        <SettingsSection title={t("ai.organize")}>
          <SettingsGroup>{auto}</SettingsGroup>
        </SettingsSection>
      ) : (
        <OrganizationContext.Provider value={auto}>
          {children}
        </OrganizationContext.Provider>
      )}
      <PrivacyPage telemetry={telemetry} />
    </SettingsPage>
  );
}

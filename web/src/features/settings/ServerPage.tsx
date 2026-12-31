import { t } from "../../i18n";
import { useServerSetup } from "../../server";
import {
  Button,
  SettingsGroup,
  SettingsPage,
  SettingsRow,
  SettingsSection,
} from "../../ui";
import { Problem } from "./Problem";

/** The page's ID and that of its only setting. */
export const SERVER_ID = "server";

/**
 * The server this app shows, and the way to another one. Only in the apps
 * that can change it (see `canChangeServer`); needs no connection.
 */
export function ServerPage() {
  const { open, problem } = useServerSetup();
  return (
    <SettingsPage
      title={t("nodes.server")}
      description={t("nodes.server.description")}
    >
      <SettingsSection>
        <SettingsGroup>
          <SettingsRow
            id={SERVER_ID}
            label={t("nodes.server.current")}
            description={
              <p className="wrap-break-word">{window.location.origin}</p>
            }
            control={
              <Button variant="outline" size="sm" onClick={open}>
                {t("nodes.server.change")}
              </Button>
            }
          />
        </SettingsGroup>
        <Problem>{problem}</Problem>
      </SettingsSection>
    </SettingsPage>
  );
}

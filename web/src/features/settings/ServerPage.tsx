import { inDesktopApp } from "../../desktop";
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
      title="Server"
      description="The croffle server this app connects to."
    >
      <SettingsSection
        description={`This device keeps its key for this server, so you can switch back without pairing again. A different server may ask you to pair first.${inDesktopApp() ? " A node running on this computer stops before the switch." : ""}`}
      >
        <SettingsGroup>
          <SettingsRow
            id={SERVER_ID}
            label="Current server"
            description={
              <p className="wrap-break-word">{window.location.origin}</p>
            }
            control={
              <Button variant="outline" size="sm" onClick={open}>
                Change server…
              </Button>
            }
          />
        </SettingsGroup>
        <Problem>{problem}</Problem>
      </SettingsSection>
    </SettingsPage>
  );
}

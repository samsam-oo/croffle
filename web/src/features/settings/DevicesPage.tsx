import { ArrowUpRight } from "lucide-react";
import { useRef, useState, type ComponentProps } from "react";

import { useT } from "../../i18n";
import {
  Button,
  DialogExit,
  SettingsGroup,
  SettingsPage,
  SettingsSection,
} from "../../ui";
import { PairingDialog } from "../people/PairingDialog";
import type { PeopleApi } from "../people/types";
import { DevicesList } from "../shell/DevicesList";
import { navigate } from "../shell/navigation";
import { UsableLinks } from "./Links";

/** Mounted for one account only, so a late reply cannot reopen its link. */
export function DevicesPage({
  engineKey,
  api,
  online,
  deviceProps,
}: {
  readonly engineKey: string;
  readonly api: PeopleApi | null;
  readonly online: boolean;
  readonly deviceProps: ComponentProps<typeof DevicesList>;
}) {
  const t = useT();
  const [pairing, setPairing] = useState(false);
  const returnFocus = useRef<HTMLButtonElement>(null);
  const me = api?.accounts.me;
  const unavailable = !online
    ? t("settings.devices.offline")
    : me === undefined || me.suspended
      ? t("settings.devices.unavailable")
      : undefined;
  return (
    <SettingsPage
      title={t("settings.page.devices")}
      description={unavailable ?? undefined}
      action={
        <Button
          ref={returnFocus}
          size="sm"
          aria-haspopup="dialog"
          disabled={unavailable !== undefined || api?.busy === true}
          onClick={() => {
            setPairing(true);
          }}
        >
          {t("people.pair")}
        </Button>
      }
    >
      <DevicesList {...deviceProps} id="devices" />
      <UsableLinks
        engineKey={engineKey}
        online={online}
        kind="device"
        accounts={api?.accounts}
      />
      <SettingsSection>
        <SettingsGroup layout="list">
          <Button
            size="sm"
            variant="secondary"
            onClick={() => {
              navigate("settings", "nodes");
            }}
            className="self-start"
          >
            {t("nodes.title")}
            <ArrowUpRight aria-hidden="true" className="size-4" />
          </Button>
        </SettingsGroup>
      </SettingsSection>
      <DialogExit>
        {pairing && api !== null ? (
          <PairingDialog
            api={api}
            op="pair"
            returnFocus={returnFocus}
            onClose={() => {
              setPairing(false);
            }}
          />
        ) : null}
      </DialogExit>
    </SettingsPage>
  );
}

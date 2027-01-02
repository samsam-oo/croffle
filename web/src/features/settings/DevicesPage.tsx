import { useRef, useState, type ComponentProps } from "react";

import { useT } from "../../i18n";
import { DialogExit, SettingsPage } from "../../ui";
import type { Bot } from "../connection";
import { PairingDialog } from "../people/PairingDialog";
import type { PeopleApi } from "../people/types";
import { DevicesList } from "../shell/DevicesList";
import { AddRow } from "./AddRow";
import { DeviceNodes } from "./DeviceNodes";
import { UsableLinks } from "./Links";
import type { NodesEngine } from "./nodeEntries";

/** Mounted for one account only, so a late reply cannot reopen its link. */
export function DevicesPage({
  engineKey,
  api,
  online,
  deviceProps,
  nodesEngine,
  bots,
}: {
  readonly engineKey: string;
  readonly api: PeopleApi | null;
  readonly online: boolean;
  readonly deviceProps: ComponentProps<typeof DevicesList>;
  readonly nodesEngine: NodesEngine;
  readonly bots: readonly Bot[];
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
    >
      <DevicesList
        {...deviceProps}
        id="devices"
        add={
          <AddRow
            ref={returnFocus}
            aria-haspopup="dialog"
            disabled={unavailable !== undefined || api?.busy === true}
            onClick={() => {
              setPairing(true);
            }}
          >
            {t("people.pair")}
          </AddRow>
        }
      />
      <UsableLinks
        engineKey={engineKey}
        online={online}
        kind="device"
        accounts={api?.accounts}
      />
      <DeviceNodes
        engine={nodesEngine}
        bots={bots}
        currentId={deviceProps.currentId}
      />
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

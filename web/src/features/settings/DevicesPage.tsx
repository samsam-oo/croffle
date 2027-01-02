import { useRef, useState, type ComponentProps } from "react";

import { useT } from "../../i18n";
import { SettingsPage } from "../../ui";
import type { Bot } from "../connection";
import { RequestError } from "../connection/http";
import type { PeopleApi } from "../people/types";
import { DevicesList } from "../shell/DevicesList";
import { AddRow } from "./AddRow";
import { DeviceNodes } from "./DeviceNodes";
import type { NodesEngine } from "./nodeEntries";
import { PairingDialog } from "./PairingDialog";
import { Problem } from "./Problem";

type Pairing = "pending" | "failed" | "limited" | { token: string | null };

/** Mounted for one account only, so a late reply cannot reopen its link. */
export function DevicesPage({
  api,
  online,
  deviceProps,
  nodesEngine,
  bots,
}: {
  readonly api: PeopleApi | null;
  readonly online: boolean;
  readonly deviceProps: ComponentProps<typeof DevicesList>;
  readonly nodesEngine: NodesEngine;
  readonly bots: readonly Bot[];
}) {
  const t = useT();
  const [pairing, setPairing] = useState<Pairing | null>(null);
  const returnFocus = useRef<HTMLButtonElement>(null);
  const me = api?.accounts.me;
  const unavailable = !online
    ? t("settings.devices.offline")
    : me === undefined || me.suspended
      ? t("settings.devices.unavailable")
      : undefined;
  const pending = pairing === "pending";
  const disabled = unavailable !== undefined || api?.busy === true || pending;
  async function pair() {
    if (api === null) return;
    setPairing("pending");
    try {
      const { token } = await api.account({ op: "pair" });
      setPairing(token === undefined ? "failed" : { token });
    } catch (reason) {
      const limited = reason instanceof RequestError && reason.status === 429;
      setPairing(limited ? "limited" : "failed");
    }
  }
  return (
    <SettingsPage
      title={t("settings.page.devices")}
      description={unavailable ?? undefined}
      scope={
        pairing === "failed" || pairing === "limited" ? (
          <Problem>
            {t(
              pairing === "limited"
                ? "settings.devices.limited"
                : "settings.devices.failed",
            )}
          </Problem>
        ) : undefined
      }
    >
      <DevicesList
        {...deviceProps}
        id="devices"
        add={
          <AddRow
            ref={returnFocus}
            aria-haspopup="dialog"
            aria-busy={pending}
            disabled={disabled}
            onClick={() => {
              void pair();
            }}
          >
            {t(pending ? "settings.devices.pairing" : "settings.devices.pair")}
          </AddRow>
        }
      />
      <DeviceNodes
        engine={nodesEngine}
        bots={bots}
        currentId={deviceProps.currentId}
      />
      {typeof pairing === "object" && pairing !== null && me !== undefined ? (
        <PairingDialog
          title={t("settings.devices.link")}
          description={t("settings.devices.link.hint")}
          token={pairing.token}
          username={me.username}
          returnFocus={returnFocus}
          onExpire={() => {
            setPairing({ token: null });
          }}
          onClose={() => {
            setPairing(null);
          }}
        />
      ) : null}
    </SettingsPage>
  );
}

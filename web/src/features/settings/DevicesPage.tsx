import { ArrowUpRight } from "lucide-react";
import { useRef, useState, type ComponentProps } from "react";

import { useT } from "../../i18n";
import { Button, SettingsGroup, SettingsPage, SettingsSection } from "../../ui";
import { RequestError } from "../connection/http";
import { PairingLink } from "../people/AccountForms";
import type { PeopleApi } from "../people/types";
import { DevicesList } from "../shell/DevicesList";
import { navigate } from "../shell/navigation";
import { ConnectionDialog } from "./ConnectionDialog";
import { Problem } from "./Problem";

type Pairing = "pending" | "failed" | "limited" | { token: string | null };

/** Mounted for one account only, so a late reply cannot reopen its link. */
export function DevicesPage({
  api,
  online,
  deviceProps,
}: {
  readonly api: PeopleApi | null;
  readonly online: boolean;
  readonly deviceProps: ComponentProps<typeof DevicesList>;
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
  const close = () => {
    setPairing(null);
  };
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
      description={unavailable ?? t("nodes.devices.description")}
      action={
        <Button
          ref={returnFocus}
          size="sm"
          aria-haspopup="dialog"
          aria-busy={pending}
          disabled={disabled}
          onClick={() => {
            void pair();
          }}
        >
          {t(pending ? "settings.devices.pairing" : "settings.devices.pair")}
        </Button>
      }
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
      <DevicesList {...deviceProps} id="devices" />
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
      {typeof pairing === "object" && pairing !== null && me !== undefined ? (
        <ConnectionDialog
          instant
          title={t("settings.devices.link")}
          description={t("settings.devices.link.hint")}
          action={null}
          onClose={close}
          onEscape={undefined}
          returnFocus={returnFocus}
        >
          <PairingLink
            token={pairing.token}
            username={me.username}
            expire={() => {
              setPairing({ token: null });
            }}
            close={close}
          />
        </ConnectionDialog>
      ) : null}
    </SettingsPage>
  );
}

import { useRef, useState, type ComponentProps } from "react";

import { Button, SettingsPage } from "../../ui";
import { RequestError } from "../connection/http";
import { PairingLink } from "../people/AccountForms";
import type { PeopleApi } from "../people/types";
import { DevicesList } from "../shell/DevicesList";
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
  const [pairing, setPairing] = useState<Pairing | null>(null);
  const returnFocus = useRef<HTMLButtonElement>(null);
  const me = api?.accounts.me;
  const unavailable = !online
    ? "Reconnect to pair another device."
    : me === undefined || me.suspended
      ? "Device pairing is unavailable right now."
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
      title="Devices"
      description={
        unavailable ?? "Use a private QR code or link on your other device."
      }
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
          {pending ? "Creating link…" : "Pair another device"}
        </Button>
      }
      scope={
        pairing === "failed" || pairing === "limited" ? (
          <Problem>
            {pairing === "limited"
              ? "Could not create a pairing link. Wait a moment and try again."
              : "Could not create a pairing link. Try again."}
          </Problem>
        ) : undefined
      }
    >
      <DevicesList {...deviceProps} id="devices" />
      {typeof pairing === "object" && pairing !== null && me !== undefined ? (
        <ConnectionDialog
          instant
          title="Private QR code and link"
          description="Sign in to your account on another device."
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

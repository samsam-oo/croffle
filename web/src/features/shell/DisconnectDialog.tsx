import { LogOut } from "lucide-react";
import { useRef, useState } from "react";

import { inAndroidApp } from "../../android";
import { inDesktopApp } from "../../desktop";
import { inIosApp } from "../../ios";
import { canChangeServer } from "../../server";
import {
  Button,
  Dialog,
  DialogClose,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
  DialogTrigger,
} from "../../ui";
import { useLocalAction } from "../chat/manageLocal";
import { navigate } from "./navigation";

interface Props {
  /** The name of the node the app runs on this computer, or null for none. */
  readonly node: string | null;
  readonly onDisconnect: () => void;
}

/** The standalone control, also available after an account is suspended. */
export function DisconnectDialog(props: Props) {
  return useDisconnect(props).dialog;
}

/**
 * Forgets this browser's or app's device key after confirmation; the engine
 * keeps the device, and the node linked with it, until it is revoked.
 * Only the button moves into Settings. Keep the local action and confirmation
 * mounted even with Settings closed or the window changing size.
 */
export function useDisconnect({
  node,
  onDisconnect,
  mobile = false,
}: Props & { readonly mobile?: boolean }) {
  const [open, setOpen] = useState(false);
  const button = useRef<HTMLButtonElement>(null);
  const android = inAndroidApp();
  const inApp = android || canChangeServer() || inDesktopApp();
  const keyPlace = android
    ? "this Android device"
    : inIosApp()
      ? "Keychain"
      : "this computer";
  // A bot may bring the question up; only the user answers it.
  useLocalAction("open_disconnect", () => {
    navigate("settings", null, "replace");
    setOpen(true);
  });
  // Inside Settings, a DialogTrigger would toggle Settings itself.
  const listButton = mobile ? (
    <Button
      ref={button}
      variant="ghost"
      aria-haspopup="dialog"
      onClick={() => {
        setOpen(true);
      }}
      className="
        w-full justify-start gap-3 rounded-xl bg-sidebar-raised px-3 py-3
        text-base text-destructive
        hover:text-destructive
        active:text-destructive
      "
    >
      <LogOut aria-hidden="true" className="size-4" />
      Disconnect
    </Button>
  ) : null;
  const dialog = (
    <Dialog open={open} onOpenChange={setOpen}>
      {mobile ? null : (
        <DialogTrigger asChild>
          <Button variant="ghost" size="icon" aria-label="Disconnect">
            <LogOut aria-hidden="true" className="size-4" />
          </Button>
        </DialogTrigger>
      )}
      <DialogContent
        onCloseAutoFocus={(event) => {
          if (button.current !== null) {
            event.preventDefault();
            button.current.focus({ preventScroll: true });
          }
        }}
      >
        <DialogHeader>
          <DialogTitle>
            {inApp ? "Disconnect this app?" : "Disconnect this browser?"}
          </DialogTitle>
          <DialogDescription>
            {inApp
              ? `This app removes its device key for this server from ${keyPlace}`
              : "This browser forgets its device key"}{" "}
            and needs a new pairing link to reconnect.{" "}
            {node === null
              ? "To cut off its access on the engine as well, revoke it in Settings → Devices first."
              : `The node on this computer, ${node}, stops and has to be set up again after pairing. The device and its node stay listed on the engine until the device is revoked. To remove both now, revoke it in Settings → Devices instead.`}
          </DialogDescription>
        </DialogHeader>
        <DialogFooter>
          <DialogClose asChild>
            <Button variant="secondary">Cancel</Button>
          </DialogClose>
          <Button variant="destructive" onClick={onDisconnect}>
            Disconnect
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
  return { listButton, dialog };
}

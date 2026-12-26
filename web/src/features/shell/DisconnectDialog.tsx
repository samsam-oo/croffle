import { LogOut } from "lucide-react";
import { useState } from "react";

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

/**
 * Forgets this browser's or app's device key after confirmation; the engine
 * keeps the device, and the node linked with it, until it is revoked.
 */
export function DisconnectDialog({
  node,
  onDisconnect,
}: {
  /** The name of the node the app runs on this computer, or null for none. */
  readonly node: string | null;
  readonly onDisconnect: () => void;
}) {
  const [open, setOpen] = useState(false);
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
  return (
    <Dialog open={open} onOpenChange={setOpen}>
      <DialogTrigger asChild>
        <Button variant="ghost" size="icon" aria-label="Disconnect">
          <LogOut aria-hidden="true" className="size-4" />
        </Button>
      </DialogTrigger>
      <DialogContent>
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
}

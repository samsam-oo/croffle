import { LogOut } from "lucide-react";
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

/** Forgets this browser's device key after confirmation; the engine keeps the device until it is revoked. */
export function DisconnectDialog({
  onDisconnect,
}: {
  readonly onDisconnect: () => void;
}) {
  return (
    <Dialog>
      <DialogTrigger asChild>
        <Button variant="ghost" size="icon" aria-label="Disconnect">
          <LogOut aria-hidden="true" className="size-4" />
        </Button>
      </DialogTrigger>
      <DialogContent>
        <DialogHeader>
          <DialogTitle>Disconnect this browser?</DialogTitle>
          <DialogDescription>
            This browser forgets its device key and needs a new pairing link to
            reconnect. To cut off its access on the engine as well, revoke it in
            Settings → Devices first.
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

import { MonitorSmartphone } from "lucide-react";
import { useState } from "react";
import type { Device } from "../connection";
import {
  Badge,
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

function kindLabel(kind: string): string {
  return kind.length === 0
    ? "Device"
    : kind.charAt(0).toLocaleUpperCase() + kind.slice(1);
}

function ConfirmRevoke({
  device,
  own,
  onCancel,
  onConfirm,
}: {
  readonly device: Device | null;
  readonly own: boolean;
  readonly onCancel: () => void;
  readonly onConfirm: (id: number) => void;
}) {
  return (
    <Dialog
      open={device !== null}
      onOpenChange={(open) => {
        if (!open) onCancel();
      }}
    >
      {device === null ? null : (
        <DialogContent>
          <DialogHeader>
            <DialogTitle>Revoke device {device.id}?</DialogTitle>
            <DialogDescription>
              {own
                ? "This is the device you are using. It loses access right away and has to be paired again."
                : "It loses access right away and cannot reconnect. Pair it again with a new link if needed."}
            </DialogDescription>
          </DialogHeader>
          <DialogFooter>
            <DialogClose asChild>
              <Button variant="secondary">Cancel</Button>
            </DialogClose>
            <Button
              variant="destructive"
              onClick={() => {
                onConfirm(device.id);
              }}
            >
              Revoke
            </Button>
          </DialogFooter>
        </DialogContent>
      )}
    </Dialog>
  );
}

/**
 * Paired devices of this engine. Revoking asks first and is not applied
 * locally: the list changes once the engine reports it.
 */
export function DevicesDialog({
  devices,
  currentId,
  onRevoke,
  disabled,
}: {
  readonly devices: readonly Device[];
  /** This browser's device ID, or null before the engine confirmed it. */
  readonly currentId: number | null;
  readonly onRevoke: (id: number) => void;
  readonly disabled: boolean;
}) {
  const [pending, setPending] = useState<Device | null>(null);

  return (
    <Dialog>
      <DialogTrigger asChild>
        <Button variant="ghost" size="icon" aria-label="Devices">
          <MonitorSmartphone aria-hidden="true" className="size-4" />
        </Button>
      </DialogTrigger>
      <DialogContent>
        <DialogHeader>
          <DialogTitle>Devices</DialogTitle>
          <DialogDescription>
            Apps and nodes paired with this engine. Revoke any you no longer use
            or trust.
          </DialogDescription>
        </DialogHeader>
        {devices.length === 0 ? (
          <p className="text-sm text-muted-foreground">
            The device list is loading.
          </p>
        ) : (
          <ul
            aria-label="Paired devices"
            className="
              flex flex-col divide-y divide-border rounded-md border
              border-border
            "
          >
            {devices.map((device) => {
              const own = device.id === currentId;
              return (
                <li
                  key={device.id}
                  className="flex items-center justify-between gap-3 px-3 py-2"
                >
                  <span className="flex min-w-0 flex-wrap items-center gap-2">
                    <span className="text-sm font-medium text-foreground">
                      {kindLabel(device.kind)} {device.id}
                    </span>
                    {own ? <Badge variant="outline">This device</Badge> : null}
                    {device.revoked ? (
                      <Badge variant="secondary">Revoked</Badge>
                    ) : null}
                  </span>
                  {device.revoked ? null : (
                    <Button
                      variant="outline"
                      size="sm"
                      disabled={disabled}
                      aria-label={`Revoke device ${String(device.id)}`}
                      onClick={() => {
                        setPending(device);
                      }}
                    >
                      Revoke
                    </Button>
                  )}
                </li>
              );
            })}
          </ul>
        )}
        <DialogFooter>
          <DialogClose asChild>
            <Button variant="secondary">Done</Button>
          </DialogClose>
        </DialogFooter>
      </DialogContent>
      <ConfirmRevoke
        device={pending}
        own={pending?.id === currentId}
        onCancel={() => {
          setPending(null);
        }}
        onConfirm={(id) => {
          setPending(null);
          onRevoke(id);
        }}
      />
    </Dialog>
  );
}

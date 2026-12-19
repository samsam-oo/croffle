import type { Engine } from "../connection";
import { Badge } from "../../ui";

type PairedStatus = Exclude<Engine["status"], "unpaired" | "pairing">;

const labels: Readonly<
  Record<
    PairedStatus,
    { readonly text: string; readonly variant: "success" | "idle" | "warning" }
  >
> = {
  online: { text: "Online", variant: "success" },
  connecting: { text: "Connecting", variant: "idle" },
  offline: { text: "Offline", variant: "warning" },
};

/**
 * Live connection state of a paired device, announced politely. Below `sm`
 * only the colored dot shows; the label stays for assistive technology.
 */
export function ConnectionStatus({
  status,
}: {
  readonly status: PairedStatus;
}) {
  const { text, variant } = labels[status];
  return (
    <span role="status" aria-label="Connection" className="flex">
      <Badge variant={variant} dot>
        <span
          className="
            sr-only
            sm:not-sr-only
          "
        >
          {text}
        </span>
      </Badge>
    </span>
  );
}

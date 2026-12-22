import { Gamepad2, Hash, Send, Webhook, type LucideIcon } from "lucide-react";

import { cn } from "../../ui";
import type { Provider } from "./channels";

/** Each kind's picture and ink, on the paper bot avatars use. */
const LOOKS: Readonly<
  Record<Provider, { readonly Icon: LucideIcon; readonly ink: string }>
> = {
  discord: { Icon: Gamepad2, ink: cn("text-avatar-blue") },
  slack: { Icon: Hash, ink: cn("text-avatar-plum") },
  incoming: { Icon: Webhook, ink: cn("text-avatar-pine") },
  outgoing: { Icon: Send, ink: cn("text-avatar-clay") },
};

/** The picture of a kind of channel; its name always stands beside it. */
export function ChannelIcon({ provider }: { readonly provider: Provider }) {
  const { Icon, ink } = LOOKS[provider];
  return (
    <span
      aria-hidden="true"
      className={cn(
        `
          flex h-10 w-10 shrink-0 items-center justify-center rounded-lg
          bg-avatar-paper
        `,
        ink,
      )}
    >
      <Icon className="size-5" />
    </span>
  );
}

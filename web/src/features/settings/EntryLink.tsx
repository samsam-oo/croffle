import { ChevronRight } from "lucide-react";
import { flushSync } from "react-dom";

import { Button } from "../../ui";
import { navigate } from "../shell/navigation";

const KINDS = { devices: "device", nodes: "node" } as const;

/**
 * Opens a device or node by its name on its own Settings page, from the entry
 * it is linked with. The button leaves with its page, so the focus goes to
 * the entry opened: a device's row, which its page marks with
 * `data-settings-opened`, or a node's dialog, which takes the focus itself.
 */
export function EntryLink({
  section,
  id,
  name,
}: {
  readonly section: keyof typeof KINDS;
  readonly id: number;
  /** What its page calls it. */
  readonly name: string;
}) {
  return (
    <Button
      variant="outline"
      size="sm"
      aria-label={`Open ${KINDS[section]} ${name}`}
      className="max-w-full min-w-0 shrink"
      onClick={() => {
        flushSync(() => {
          navigate("settings", `${section}/${String(id)}`);
        });
        // The page scrolled to it as it opened.
        document
          .querySelector<HTMLElement>("[data-settings-opened]")
          ?.focus({ preventScroll: true });
      }}
    >
      <span className="truncate">{name}</span>
      <ChevronRight aria-hidden="true" className="size-4 shrink-0" />
    </Button>
  );
}

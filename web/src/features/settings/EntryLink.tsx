import { ChevronRight } from "lucide-react";
import { flushSync } from "react-dom";

import { t } from "../../i18n";
import { Button, leaveThen } from "../../ui";
import { navigate } from "../shell/navigation";

const LABELS = {
  devices: "settings.openDevice",
  nodes: "settings.openNode",
} as const;

/**
 * Opens a device or node by its name on its own Settings page, from the entry
 * it is linked with, once what is not saved may go. The button leaves with its
 * page, so the focus goes to the entry opened: a device's row, which its page
 * marks with `data-settings-opened`, or a node's page, which takes the focus
 * itself.
 */
export function EntryLink({
  section,
  id,
  name,
}: {
  readonly section: keyof typeof LABELS;
  readonly id: number;
  /** What its page calls it. */
  readonly name: string;
}) {
  return (
    <Button
      variant="outline"
      size="sm"
      aria-label={t(LABELS[section], { name })}
      className="max-w-full min-w-0 shrink"
      onClick={() => {
        leaveThen(() => {
          flushSync(() => {
            navigate("settings", `${section}/${String(id)}`);
          });
          // The page scrolled to it as it opened.
          document
            .querySelector<HTMLElement>("[data-settings-opened]")
            ?.focus({ preventScroll: true });
        });
      }}
    >
      <span className="truncate">{name}</span>
      <ChevronRight aria-hidden="true" className="size-4 shrink-0" />
    </Button>
  );
}

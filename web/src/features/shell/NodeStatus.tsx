import { Monitor } from "lucide-react";

import { showNode, useNodeState } from "../../desktop";
import { Button, cn, Tooltip } from "../../ui";
import { NODE_STATES } from "./nodeStates";

/**
 * The state of the node on this computer, and the way to the dialog about it
 * (`ThisComputer`), also while the engine is offline. Its tooltip names
 * the state shown by the dot. Only the macOS and Windows apps have one.
 */
export function NodeStatus() {
  const state = NODE_STATES[useNodeState() ?? ""];
  return (
    <Tooltip
      label={state === undefined ? "Node status" : `Node: ${state.text}`}
    >
      {(trigger) => (
        <Button
          {...trigger}
          variant="ghost"
          size="icon"
          aria-haspopup="dialog"
          onClick={(event) => {
            // Safari's engine does not focus a pressed button, and the
            // dialog returns the focus to what had it.
            event.currentTarget.focus({ preventScroll: true });
            showNode();
          }}
        >
          <span aria-hidden="true" className="relative flex h-4 w-4 shrink-0">
            <Monitor className="size-4" />
            <span
              className={cn(
                `
                  absolute -right-0.5 -bottom-0.5 h-2 w-2 scale-75 rounded-full
                  ring-2 ring-sidebar forced-color-adjust-none
                `,
                state?.dot ?? "bg-idle",
              )}
            />
          </span>
        </Button>
      )}
    </Tooltip>
  );
}

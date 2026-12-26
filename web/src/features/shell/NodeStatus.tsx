import { showNode, useNodeState } from "../../desktop";
import { Button, cn, Tooltip } from "../../ui";
import { NODE_STATES } from "./nodeStates";

/**
 * The state of the node on this computer, and the way to the dialog about it
 * (`ThisComputer`), also while the engine is offline: an icon button with
 * just a dot, whose tooltip says the state in words. Rendered only in the
 * macOS and Windows apps.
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
          <span
            aria-hidden="true"
            className={cn(
              "h-2 w-2 shrink-0 rounded-full forced-color-adjust-none",
              state?.dot ?? "bg-idle",
            )}
          />
        </Button>
      )}
    </Tooltip>
  );
}

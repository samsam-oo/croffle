import { useId, useRef, useState } from "react";

import type { Engine, NodeInfo } from "../connection";
import { MESSAGES } from "../connection/client";
import { Input } from "../../ui";
import { Problem } from "../settings/Problem";

/** Whether `field` is on screen, not unmounted or in a pane out of view. */
function isShown(field: HTMLInputElement | null): boolean {
  return (
    field !== null && (!("checkVisibility" in field) || field.checkVisibility())
  );
}

/**
 * A node's name as a field. Enter or leaving the field saves it, Escape
 * keeps the old name. While it is empty the node goes by the placeholder,
 * its host name or "Unnamed node", so clearing it goes back to that. A name
 * that could not be saved stays in the field, with the reason below it, until
 * it is sent again or changed; leaving the field does not send it again.
 */
export function NodeNameField({
  node,
  disabled,
  onRename,
  onUnsaved,
}: {
  readonly node: Pick<NodeInfo, "id" | "name" | "hostname">;
  readonly disabled: boolean;
  readonly onRename: NonNullable<Engine["renameNode"]>;
  /** Told whether the field holds text that is not saved yet. */
  readonly onUnsaved: (unsaved: boolean) => void;
}) {
  const { id, name = "", hostname } = node;
  const problemId = useId();
  const field = useRef<HTMLInputElement>(null);
  /** The unsaved text; null while the field shows the saved name. */
  const [draft, setDraft] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);
  const [failure, setFailure] = useState<string | null>(null);

  const edit = (text: string | null) => {
    setDraft(text);
    setFailure(null);
    onUnsaved(text !== null);
  };

  const save = () => {
    if (draft === null || saving) return;
    const next = draft.trim();
    if (next === name) {
      edit(null);
      return;
    }
    setSaving(true);
    setFailure(null);
    void onRename(id, next === "" ? null : next, (message) => {
      setFailure(message);
      return isShown(field.current);
    }).then((saved) => {
      setSaving(false);
      if (saved) edit(null);
    });
  };

  return (
    <div className="flex flex-col gap-2 text-left">
      <Input
        ref={field}
        aria-label="Node name"
        aria-busy={saving}
        aria-invalid={failure === null ? undefined : true}
        aria-describedby={failure === null ? undefined : problemId}
        data-settings-escape={draft === null ? undefined : ""}
        value={draft ?? name}
        placeholder={hostname ?? "Unnamed node"}
        autoComplete="off"
        enterKeyHint="done"
        disabled={disabled}
        readOnly={saving}
        onChange={(event) => {
          edit(event.target.value);
        }}
        onKeyDown={(event) => {
          if (event.nativeEvent.isComposing) return;
          if (event.key === "Enter") {
            event.preventDefault();
            save();
          } else if (event.key === "Escape" && draft !== null && !saving) {
            event.preventDefault();
            edit(null);
          }
        }}
        onBlur={() => {
          if (failure === null) save();
        }}
      />
      <Problem
        id={problemId}
        onRetry={
          disabled || failure === MESSAGES.nodeName
            ? undefined
            : () => {
                // The button leaves with the failure: keep focus here.
                field.current?.focus();
                save();
              }
        }
      >
        {failure}
      </Problem>
    </div>
  );
}

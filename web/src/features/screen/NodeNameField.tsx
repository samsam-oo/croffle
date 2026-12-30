import { useId, useRef, type Dispatch, type SetStateAction } from "react";

import { t } from "../../i18n";
import type { Engine, NodeInfo } from "../connection";
import { problemOf, problemText } from "../connection/problems";
import type { ProblemKey } from "../connection/types";
import { Input } from "../../ui";
import { Problem } from "../settings/Problem";

/**
 * Whether `element` is on screen, not unmounted or in a pane out of view,
 * which a phone's Settings only makes invisible.
 */
export function isShown(element: HTMLElement | null): boolean {
  return (
    element !== null &&
    (!("checkVisibility" in element) ||
      element.checkVisibility({ visibilityProperty: true }))
  );
}

/** What was typed in a name field and is not saved yet. */
export interface NameEdit {
  /** The unsaved text; null while the field shows the saved name. */
  readonly text: string | null;
  readonly saving: boolean;
  readonly failure: ProblemKey | null;
}

export const NO_NAME_EDIT: NameEdit = {
  text: null,
  saving: false,
  failure: null,
};

/**
 * A node's name as a field. Enter or leaving the field saves it, Escape
 * keeps the old name. While it is empty the node goes by the placeholder,
 * its host name or "Unnamed node", so clearing it goes back to that. A name
 * that could not be saved stays in the field, with the reason below it, until
 * it is sent again or changed; leaving the field does not send it again. The
 * parent keeps the edit, so it outlives a field that is moved or closed.
 */
export function NodeNameField({
  node,
  disabled,
  edit,
  onEdit,
  onRename,
}: {
  readonly node: Pick<NodeInfo, "id" | "name" | "hostname">;
  readonly disabled: boolean;
  readonly edit: NameEdit;
  readonly onEdit: Dispatch<SetStateAction<NameEdit>>;
  readonly onRename: NonNullable<Engine["renameNode"]>;
}) {
  const { id, name = "", hostname } = node;
  const problemId = useId();
  const field = useRef<HTMLInputElement>(null);
  const { text, saving, failure } = edit;

  const save = () => {
    if (text === null || saving) return;
    const next = text.trim();
    if (next === name) {
      onEdit(NO_NAME_EDIT);
      return;
    }
    onEdit({ text, saving: true, failure: null });
    void onRename(id, next === "" ? null : next, (message) => {
      const problem = problemOf(message) ?? "connection.unavailable";
      onEdit({ text, saving: true, failure: problem });
      return isShown(field.current);
    }).then((saved) => {
      onEdit((current) =>
        saved ? NO_NAME_EDIT : { ...current, saving: false },
      );
    });
  };

  return (
    <div className="flex flex-col gap-2 text-left">
      <Input
        ref={field}
        aria-label={t("screen.nodeName")}
        aria-busy={saving}
        aria-invalid={failure === null ? undefined : true}
        aria-describedby={failure === null ? undefined : problemId}
        data-settings-escape={text === null ? undefined : ""}
        value={text ?? name}
        placeholder={hostname ?? t("screen.unnamedNode")}
        autoComplete="off"
        enterKeyHint="done"
        disabled={disabled}
        readOnly={saving}
        onChange={(event) => {
          onEdit({ ...NO_NAME_EDIT, text: event.target.value });
        }}
        onKeyDown={(event) => {
          if (event.nativeEvent.isComposing) return;
          if (event.key === "Enter") {
            event.preventDefault();
            save();
          } else if (event.key === "Escape" && text !== null && !saving) {
            event.preventDefault();
            onEdit(NO_NAME_EDIT);
          }
        }}
        onBlur={() => {
          if (failure === null) save();
        }}
      />
      <Problem
        id={problemId}
        onRetry={
          disabled || failure === "connection.nodeName"
            ? undefined
            : () => {
                // The button leaves with the failure: keep focus here.
                field.current?.focus();
                save();
              }
        }
      >
        {failure && problemText(failure)}
      </Problem>
    </div>
  );
}

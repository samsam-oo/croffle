import { Plus, X } from "lucide-react";
import { useRef, useState, type SubmitEvent } from "react";

import { Button } from "../../ui";
import * as api from "./channels";
import { Field } from "./McpServerForm";

/** The words for one kind of ID on one platform. */
export interface IdText {
  readonly title: string;
  readonly one: string;
  readonly placeholder: string;
  /** What an empty list means. */
  readonly empty: string;
  /** The list keeps its entries out instead of letting them in. */
  readonly blocks?: boolean;
}

/** One list of platform IDs: remove any, or paste one or more to add. */
export function IdList({
  provider,
  kind,
  text,
  ids,
  disabled = false,
  refuse,
  onChange,
}: {
  readonly provider: "discord" | "slack";
  readonly kind: api.IdKind;
  readonly text: IdText;
  readonly ids: readonly string[];
  readonly disabled?: boolean;
  /** Why this list does not take an ID of the right kind, or null. */
  readonly refuse?: (id: string) => string | null;
  readonly onChange: (ids: readonly string[]) => void;
}) {
  const field = useRef<HTMLInputElement>(null);
  const [typed, setTyped] = useState("");
  const [problem, setProblem] = useState<string | null>(null);

  const add = text.blocks === true ? "Block" : "Add";
  const remove = text.blocks === true ? "Unblock" : "Remove";

  const submit = (event: SubmitEvent<HTMLFormElement>) => {
    event.preventDefault();
    const read = api.readIds(provider, kind, typed);
    const next = [...new Set([...ids, ...read.ids])];
    const refused =
      refuse === undefined
        ? null
        : (read.ids.map(refuse).find((why) => why !== null) ?? null);
    let found: string | null = null;
    if (read.bad !== null) {
      found = `“${read.bad}” is not a ${api.PROVIDERS[provider]} ${text.one} ID.`;
    } else if (refused !== null) {
      found = refused;
    } else if (read.ids.length === 0) {
      found = `Paste a ${text.one} ID.`;
    } else if (next.length === ids.length) {
      found = "Already in the list.";
    } else if (next.length > api.MAX_IDS) {
      found = `Up to ${String(api.MAX_IDS)} entries.`;
    }
    setProblem(found);
    field.current?.focus();
    if (found !== null) return;
    setTyped("");
    onChange(next);
  };

  return (
    <div
      role="group"
      aria-label={text.title}
      className="flex flex-col gap-2 px-3 py-2"
    >
      <form noValidate onSubmit={submit} className="flex items-start gap-2">
        <div className="min-w-0 flex-1">
          <Field
            ref={field}
            label={text.title}
            problem={problem}
            {...(ids.length === 0 ? { help: text.empty } : {})}
            placeholder={text.placeholder}
            value={typed}
            disabled={disabled}
            autoComplete="off"
            autoCapitalize="none"
            autoCorrect="off"
            spellCheck={false}
            enterKeyHint="done"
            onChange={(event) => {
              setTyped(event.target.value);
              setProblem(null);
            }}
          />
        </div>
        <Button
          type="submit"
          variant="secondary"
          disabled={disabled || typed.trim() === ""}
          aria-label={`${add} ${text.one}`}
          // Beside the field, under its label.
          className="mt-6"
        >
          <Plus aria-hidden="true" className="size-4" />
          {add}
        </Button>
      </form>
      {ids.length === 0 ? null : (
        <ul aria-label={text.title} className="flex flex-wrap gap-1">
          {ids.map((id) => (
            <li
              key={id}
              className="
                flex max-w-full min-w-0 items-center rounded-full bg-secondary
                pl-3 text-secondary-foreground
              "
            >
              <span className="min-w-0 truncate font-mono text-sm">{id}</span>
              <Button
                variant="ghost"
                size="icon"
                disabled={disabled}
                aria-label={`${remove} ${text.one} ${id}`}
                onClick={() => {
                  field.current?.focus();
                  onChange(ids.filter((other) => other !== id));
                }}
              >
                <X aria-hidden="true" className="size-4" />
              </Button>
            </li>
          ))}
        </ul>
      )}
    </div>
  );
}

export const ID_TEXTS: Readonly<
  Record<"discord" | "slack", Readonly<Record<api.IdKind, IdText>>>
> = {
  discord: {
    rooms: {
      title: "Channel IDs",
      one: "channel",
      placeholder: "Channel ID",
      empty: "Where the bot reads and writes.",
    },
    users: {
      title: "User IDs",
      one: "user",
      placeholder: "User ID",
      empty: "Who may talk to the bot.",
    },
    roles: {
      title: "Role IDs",
      one: "role",
      placeholder: "Role ID",
      empty: "Optional. Their members may, too, but not in direct messages.",
    },
  },
  slack: {
    rooms: {
      title: "Channel IDs",
      one: "channel",
      placeholder: "C0123456789",
      empty: "Where the bot reads and writes.",
    },
    users: {
      title: "Member IDs",
      one: "member",
      placeholder: "U0123456789",
      empty: "Who may talk to the bot.",
    },
    roles: { title: "", one: "", placeholder: "", empty: "" },
  },
};

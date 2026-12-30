import { Plus, X } from "lucide-react";
import { useRef, useState, type SubmitEvent } from "react";

import { t } from "../../i18n";
import { Button } from "../../ui";
import * as api from "./channels";
import { Field } from "./McpServerForm";

/** The words for one kind of ID on one platform, in the app's language. */
export interface IdText {
  readonly title: string;
  readonly one: string;
  readonly placeholder: string;
  /** What an empty list means, when that is not plain. */
  readonly empty?: string;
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
  /**
   * Why this list does not take an ID of the right kind, worded when it is
   * shown, or null.
   */
  readonly refuse?: (id: string) => (() => string) | null;
  readonly onChange: (ids: readonly string[]) => void;
}) {
  const field = useRef<HTMLInputElement>(null);
  const [typed, setTyped] = useState("");
  const [problem, setProblem] = useState<(() => string) | null>(null);

  const { one, blocks = false } = text;

  const submit = (event: SubmitEvent<HTMLFormElement>) => {
    event.preventDefault();
    const read = api.readIds(provider, kind, typed);
    const next = [...new Set([...ids, ...read.ids])];
    const refused =
      refuse === undefined
        ? null
        : (read.ids.map(refuse).find((why) => why !== null) ?? null);
    let found: (() => string) | null = null;
    const { bad } = read;
    if (bad !== null) {
      found = () =>
        t("channels.ids.wrong", {
          id: bad,
          provider: api.providerName(provider),
          one: idTexts(provider)[kind].one,
        });
    } else if (refused !== null) {
      found = refused;
    } else if (read.ids.length === 0) {
      found = () =>
        t("channels.ids.missing", { one: idTexts(provider)[kind].one });
    } else if (next.length === ids.length) {
      found = () => t("channels.ids.known");
    } else if (next.length > api.MAX_IDS) {
      found = () => t("channels.ids.full", { max: api.MAX_IDS });
    }
    setProblem(() => found);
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
            problem={problem?.() ?? null}
            {...(ids.length === 0 && text.empty !== undefined
              ? { help: text.empty }
              : {})}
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
          aria-label={
            blocks
              ? t("channels.ids.blockOne", { one })
              : t("channels.ids.addOne", { one })
          }
          // Beside the field, under its label.
          className="mt-6"
        >
          <Plus aria-hidden="true" className="size-4" />
          {blocks ? t("channels.ids.block") : t("channels.ids.add")}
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
                aria-label={
                  blocks
                    ? t("channels.ids.unblockOne", { one, id })
                    : t("channels.ids.removeOne", { one, id })
                }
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

/** The words for the IDs of a platform, for the lists that let them in. */
export function idTexts(
  provider: "discord" | "slack",
): Readonly<Record<api.IdKind, IdText>> {
  const slack = provider === "slack";
  return {
    rooms: {
      title: t("channels.ids.channel.title"),
      one: t("channels.ids.channel"),
      placeholder: slack ? "C0123456789" : t("channels.ids.channel.example"),
    },
    users: slack
      ? {
          title: t("channels.ids.member.title"),
          one: t("channels.ids.member"),
          placeholder: "U0123456789",
        }
      : {
          title: t("channels.ids.user.title"),
          one: t("channels.ids.user"),
          placeholder: t("channels.ids.user.example"),
        },
    roles: slack
      ? { title: "", one: "", placeholder: "" }
      : {
          title: t("channels.ids.role.title"),
          one: t("channels.ids.role"),
          placeholder: t("channels.ids.role.example"),
        },
  };
}

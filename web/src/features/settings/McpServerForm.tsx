import { Check } from "lucide-react";
import { useId, useRef, useState, type SubmitEvent } from "react";

import {
  Button,
  Checkbox,
  DialogClose,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
  Input,
  type InputProps,
} from "../../ui";
import type { Bot } from "../connection";
import * as api from "./mcp";
import { Problem } from "./Problem";

/** Who may use a server, as the access choice names it. */
type Choice = "selected" | "all";

const CHOICES: readonly { readonly value: Choice; readonly label: string }[] = [
  { value: "selected", label: "Selected bots" },
  { value: "all", label: "All bots" },
];

const ALL_HELP = "Every bot, including bots created later, can call its tools.";
const SELECTED_HELP = "New bots won’t get access automatically.";

/** The existing bots of `access` with `botId` added or taken out, sorted. */
export function toggled(
  access: readonly number[],
  bots: readonly Bot[],
  botId: number,
  checked: boolean,
): number[] {
  return bots
    .map((bot) => bot.id)
    .filter((id) => (id === botId ? checked : access.includes(id)))
    .sort((a, b) => a - b);
}

/**
 * Who may use a server or a connected account: every bot (including later
 * ones), or the checked bots of the live roster. Every change is reported at
 * once; pressing the current choice again changes nothing.
 */
export function AccessFields({
  selectLabel,
  listLabel,
  access,
  bots,
  labels,
  disabled,
  onChoice,
  onToggle,
}: {
  readonly selectLabel: string;
  readonly listLabel: string;
  readonly access: api.Access;
  readonly bots: readonly Bot[];
  readonly labels: ReadonlyMap<number, string>;
  readonly disabled: boolean;
  readonly onChoice: (choice: Choice) => void;
  readonly onToggle: (botId: number, checked: boolean) => void;
}) {
  const helpId = useId();
  const chosen: Choice = access === null ? "all" : "selected";
  const full = access !== null && access.length >= api.MAX_BOTS;
  return (
    <div className="flex min-w-0 flex-col gap-1">
      <div
        role="group"
        aria-label={selectLabel}
        aria-describedby={helpId}
        className="grid grid-cols-2 gap-0.5 rounded-lg bg-input p-0.5"
      >
        {CHOICES.map(({ value, label }) => {
          const pressed = value === chosen;
          return (
            <Button
              key={value}
              variant="ghost"
              size="sm"
              aria-pressed={pressed}
              disabled={disabled}
              onClick={() => {
                if (!pressed) onChoice(value);
              }}
              className="
                min-w-0 px-1 text-sm
                aria-pressed:bg-accent aria-pressed:text-accent-foreground
                aria-pressed:hover:bg-accent
                aria-pressed:hover:text-accent-foreground
                aria-pressed:active:bg-accent
              "
            >
              {pressed ? (
                <Check aria-hidden="true" className="size-4 shrink-0" />
              ) : null}
              {label}
            </Button>
          );
        })}
      </div>
      <p id={helpId} className="text-xs text-muted-foreground">
        {access === null ? ALL_HELP : SELECTED_HELP}
      </p>
      {access === null ? null : bots.length === 0 ? (
        <p className="text-sm text-muted-foreground">No bots yet.</p>
      ) : (
        <ul
          aria-label={listLabel}
          // With every box disabled, the list itself takes the keyboard to
          // scroll.
          tabIndex={disabled ? 0 : -1}
          className="
            flex bot-access-list flex-col overflow-y-auto rounded-lg bg-input
            p-1
            focus-visible:outline-2 focus-visible:outline-offset-2
            focus-visible:outline-ring
          "
        >
          {bots.map((bot) => {
            const checked = access.includes(bot.id);
            return (
              <li key={bot.id} className="min-w-0">
                <Checkbox
                  label={labels.get(bot.id) ?? bot.name}
                  checked={checked}
                  disabled={disabled || (!checked && full)}
                  onCheckedChange={(next) => {
                    onToggle(bot.id, next);
                  }}
                  className="
                    w-full px-2
                    enabled:hover:bg-secondary
                  "
                />
              </li>
            );
          })}
        </ul>
      )}
    </div>
  );
}

/** A labelled text field over its help, if any, which a problem replaces. */
export function Field({
  label,
  help,
  problem,
  ...input
}: Omit<InputProps, "id" | "className"> & {
  readonly label: string;
  readonly help?: string;
  readonly problem: string | null;
}) {
  const id = useId();
  const noteId = useId();
  return (
    <div className="flex flex-col gap-1">
      <label htmlFor={id} className="text-sm font-medium text-foreground">
        {label}
      </label>
      <Input
        id={id}
        aria-invalid={problem !== null}
        aria-describedby={
          problem === null && help === undefined ? undefined : noteId
        }
        {...input}
      />
      {problem === null ? (
        help === undefined ? null : (
          <p key="help" id={noteId} className="text-xs text-muted-foreground">
            {help}
          </p>
        )
      ) : (
        <p
          key="problem"
          id={noteId}
          role="alert"
          className="text-xs text-destructive"
        >
          {problem}
        </p>
      )}
    </div>
  );
}

interface AddServerProps {
  readonly bots: readonly Bot[];
  readonly labels: ReadonlyMap<number, string>;
  readonly botId: number | undefined;
  readonly servers: readonly api.McpServer[];
  /** The registration runs: the form waits. */
  readonly busy: boolean;
  /** Why the engine refused the registration, if it did. */
  readonly failure: string | null;
  readonly onAdd: (name: string, url: string, access: api.Access) => void;
}

/**
 * The panel of the "Add MCP server" dialog; its parent owns the `Dialog`,
 * which Cancel, Escape and the close button dismiss. Every opening starts
 * with an empty form. React bubbles its keys through the portal to the
 * Settings window, whose shortcuts (Ctrl/Cmd+F) would leave the page under
 * the dialog, so they stop here; Radix hears Escape on the document first.
 */
export function AddServer(props: AddServerProps) {
  return (
    <DialogContent
      onKeyDown={(event) => {
        event.stopPropagation();
      }}
      className="mcp-dialog-width gap-3 p-4"
    >
      <DialogHeader className="gap-0.5">
        <DialogTitle>Add MCP server</DialogTitle>
        <DialogDescription>
          Name and URL can’t be changed later.
        </DialogDescription>
      </DialogHeader>
      <AddServerForm {...props} />
    </DialogContent>
  );
}

/**
 * A new server: a name, its endpoint, and its bots, the chat's bot checked
 * by default and never every bot unless chosen. "Add server" (or Enter in a
 * field) registers it; a refused field takes the focus.
 */
function AddServerForm({
  bots,
  labels,
  botId,
  servers,
  busy,
  failure,
  onAdd,
}: AddServerProps) {
  const [name, setName] = useState("");
  const [url, setUrl] = useState("");
  const [access, setAccess] = useState<api.Access>(() =>
    botId !== undefined && bots.some((bot) => bot.id === botId) ? [botId] : [],
  );
  const [problem, setProblem] = useState<{
    readonly field: "name" | "url";
    readonly text: string;
  } | null>(null);
  const nameField = useRef<HTMLInputElement>(null);
  const urlField = useRef<HTMLInputElement>(null);

  const submit = (event: SubmitEvent<HTMLFormElement>) => {
    event.preventDefault();
    if (busy) return;
    const trimmed = name.trim();
    const endpoint = url.trim();
    const lower = trimmed.toLowerCase();
    const nameText =
      api.nameProblem(trimmed) ??
      (servers.some((server) => server.name.toLowerCase() === lower)
        ? "Another server already has this name."
        : null);
    if (nameText !== null) {
      setProblem({ field: "name", text: nameText });
      nameField.current?.focus();
      return;
    }
    const urlText = api.urlProblem(endpoint);
    if (urlText !== null) {
      setProblem({ field: "url", text: urlText });
      urlField.current?.focus();
      return;
    }
    onAdd(
      trimmed,
      endpoint,
      access === null
        ? null
        : bots
            .map((bot) => bot.id)
            .filter((id) => access.includes(id))
            .sort((a, b) => a - b),
    );
  };

  return (
    <form
      noValidate
      aria-busy={busy}
      onSubmit={submit}
      className="flex flex-col gap-3"
    >
      {/* Read-only, not disabled, while it runs: the focus stays put. */}
      <Field
        ref={nameField}
        label="Server name"
        problem={problem?.field === "name" ? problem.text : null}
        placeholder="Docs search"
        value={name}
        autoComplete="off"
        enterKeyHint="next"
        readOnly={busy}
        onChange={(event) => {
          setName(event.target.value);
          setProblem(null);
        }}
      />
      <Field
        ref={urlField}
        label="Endpoint URL"
        help="Streamable HTTP over HTTPS. No secrets."
        problem={problem?.field === "url" ? problem.text : null}
        type="url"
        inputMode="url"
        placeholder="https://mcp.example.com/mcp"
        value={url}
        maxLength={api.MAX_URL_BYTES}
        autoComplete="off"
        autoCapitalize="none"
        autoCorrect="off"
        spellCheck={false}
        enterKeyHint="go"
        readOnly={busy}
        onChange={(event) => {
          setUrl(event.target.value);
          setProblem(null);
        }}
      />
      <div className="flex flex-col gap-1">
        <span className="text-sm font-medium text-foreground">Bot access</span>
        <AccessFields
          selectLabel="Access"
          listLabel="Bots"
          access={access}
          bots={bots}
          labels={labels}
          disabled={busy}
          onChoice={(choice) => {
            setAccess(choice === "all" ? null : []);
          }}
          onToggle={(id, checked) => {
            setAccess((current) => toggled(current ?? [], bots, id, checked));
          }}
        />
      </div>
      <Problem>{failure}</Problem>
      <DialogFooter className="flex-row justify-end">
        <DialogClose asChild>
          <Button variant="secondary" size="sm">
            Cancel
          </Button>
        </DialogClose>
        <Button type="submit" size="sm" disabled={busy}>
          Add server
        </Button>
      </DialogFooter>
    </form>
  );
}

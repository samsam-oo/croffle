import { Plus } from "lucide-react";
import { useId, useState, type SubmitEvent } from "react";
import type { AiView } from "../ai/ChatAi";
import type { BotModel } from "../connection";
import {
  Button,
  cn,
  Dialog,
  DialogClose,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
  DialogTrigger,
  Input,
} from "../../ui";
import { BotModelFields, useBotModelChoice } from "./BotModelFields";

/** Engine limit for bot names, in Unicode characters. */
const MAX_NAME_CHARS = 64;

/** Control characters are rejected by the engine; reject them here first. */
const CONTROL = /\p{Cc}/u;

function nameProblem(name: string): string | null {
  if (name.length === 0) return "Enter a name.";
  if (Array.from(name).length > MAX_NAME_CHARS)
    return `Use at most ${String(MAX_NAME_CHARS)} characters.`;
  if (CONTROL.test(name)) return "Use letters, digits, and punctuation only.";
  return null;
}

/**
 * A new bot's name and, optionally, its account and model. Mounted only
 * while the dialog is open, so every opening starts empty.
 */
function CreateBotForm({
  engineKey,
  ai,
  onCreate,
}: {
  readonly engineKey: string;
  readonly ai: AiView;
  readonly onCreate: (name: string, model?: BotModel) => void;
}) {
  const [name, setName] = useState("");
  const [problem, setProblem] = useState<string | null>(null);
  const model = useBotModelChoice(engineKey, ai);
  const fieldId = useId();
  const hintId = useId();

  const submit = (event: SubmitEvent<HTMLFormElement>) => {
    event.preventDefault();
    const trimmed = name.trim();
    const found = nameProblem(trimmed);
    if (found !== null) {
      setProblem(found);
      return;
    }
    if (model.accountProblem !== null || model.modelProblem !== null) {
      // The select already says what is wrong with it.
      event.currentTarget
        .querySelector<HTMLElement>('[aria-invalid="true"]')
        ?.focus();
      return;
    }
    const { choice } = model;
    onCreate(
      trimmed,
      choice === null
        ? undefined
        : { accountId: choice.accountId, model: choice.model },
    );
  };

  return (
    <form noValidate onSubmit={submit} className="flex flex-col gap-4">
      <div className="flex flex-col gap-2">
        <label
          htmlFor={fieldId}
          className="text-sm font-medium text-foreground"
        >
          Bot name
        </label>
        <Input
          id={fieldId}
          value={name}
          autoComplete="off"
          aria-invalid={problem === null ? undefined : true}
          aria-describedby={hintId}
          onChange={(event) => {
            setName(event.target.value);
            setProblem(null);
          }}
        />
        <p
          id={hintId}
          className={cn(
            "text-xs",
            problem === null ? "text-muted-foreground" : "text-destructive",
          )}
        >
          {problem ??
            `Up to ${String(MAX_NAME_CHARS)} characters, for example Research.`}
        </p>
      </div>
      <BotModelFields value={model} />
      <DialogFooter>
        <DialogClose asChild>
          <Button variant="secondary">Cancel</Button>
        </DialogClose>
        <Button type="submit">Create bot</Button>
      </DialogFooter>
    </form>
  );
}

/**
 * Asks for a new bot's name and, if the user picks one, the signed-in
 * account and model that answer it, and hands them to `onCreate`. The
 * trigger is a labeled button, or a quiet plus named by `triggerLabel` when
 * `trigger` is "icon".
 */
export function CreateBotDialog({
  engineKey,
  ai,
  onCreate,
  disabled,
  triggerLabel = "New bot",
  trigger = "button",
}: {
  readonly engineKey: string;
  readonly ai: AiView;
  /** Without a `model`, the engine's default applies. */
  readonly onCreate: (name: string, model?: BotModel) => void;
  readonly disabled: boolean;
  readonly triggerLabel?: string;
  readonly trigger?: "button" | "icon";
}) {
  const [open, setOpen] = useState(false);

  return (
    <Dialog open={open} onOpenChange={setOpen}>
      <DialogTrigger asChild>
        {trigger === "icon" ? (
          <Button
            variant="ghost"
            size="icon"
            aria-label={triggerLabel}
            disabled={disabled}
          >
            <Plus aria-hidden="true" className="size-4" />
          </Button>
        ) : (
          <Button variant="outline" size="sm" disabled={disabled}>
            <Plus aria-hidden="true" className="size-4" />
            {triggerLabel}
          </Button>
        )}
      </DialogTrigger>
      <DialogContent
        onCloseAutoFocus={(event) => {
          // The new bot's chat may already have the focus in its field.
          if (document.activeElement !== document.body) {
            event.preventDefault();
          }
        }}
      >
        <DialogHeader>
          <DialogTitle>New bot</DialogTitle>
          <DialogDescription>
            Every paired device sees the new bot. A new chat with it opens here.
          </DialogDescription>
        </DialogHeader>
        <CreateBotForm
          // Another engine's accounts are not this one's.
          key={engineKey}
          engineKey={engineKey}
          ai={ai}
          onCreate={(name, model) => {
            onCreate(name, model);
            setOpen(false);
          }}
        />
      </DialogContent>
    </Dialog>
  );
}

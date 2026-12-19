import { Plus } from "lucide-react";
import { useId, useState, type SubmitEvent } from "react";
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
 * Creates a bot through the engine. Nothing is added locally: the roster
 * shows the bot once the engine lists it.
 */
export function CreateBotDialog({
  onCreate,
  disabled,
  triggerLabel = "New bot",
}: {
  readonly onCreate: (name: string) => void;
  readonly disabled: boolean;
  readonly triggerLabel?: string;
}) {
  const [open, setOpen] = useState(false);
  const [name, setName] = useState("");
  const [problem, setProblem] = useState<string | null>(null);
  const fieldId = useId();
  const hintId = useId();

  const changeOpen = (next: boolean) => {
    setOpen(next);
    setName("");
    setProblem(null);
  };

  const submit = (event: SubmitEvent<HTMLFormElement>) => {
    event.preventDefault();
    const trimmed = name.trim();
    const found = nameProblem(trimmed);
    if (found !== null) {
      setProblem(found);
      return;
    }
    onCreate(trimmed);
    changeOpen(false);
  };

  return (
    <Dialog open={open} onOpenChange={changeOpen}>
      <DialogTrigger asChild>
        <Button variant="outline" size="sm" disabled={disabled}>
          <Plus aria-hidden="true" className="size-4" />
          {triggerLabel}
        </Button>
      </DialogTrigger>
      <DialogContent>
        <DialogHeader>
          <DialogTitle>New bot</DialogTitle>
          <DialogDescription>
            Every paired device sees the new bot and its conversation.
          </DialogDescription>
        </DialogHeader>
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
          <DialogFooter>
            <DialogClose asChild>
              <Button variant="secondary">Cancel</Button>
            </DialogClose>
            <Button type="submit">Create bot</Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  );
}

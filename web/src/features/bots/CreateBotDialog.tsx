import { Bot, Plus } from "lucide-react";
import { useCallback, useId, useState, type SubmitEvent } from "react";
import type { AiView } from "../ai/ChatAi";
import {
  Button,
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
import { Problem } from "../settings/Problem";
import type { BotImport } from "./botImport";
import { BotImportFields } from "./BotImportFields";
import { BotModelFields, useBotModelChoice } from "./BotModelFields";
import type { CreateBot } from "./useCreateBot";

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

/** Mounted only while the dialog is open, so every opening starts empty. */
function CreateBotForm({
  engineKey,
  ai,
  onCreate,
  saving,
  setSaving,
  onDone,
}: {
  readonly engineKey: string;
  readonly ai: AiView;
  readonly onCreate: CreateBot["create"];
  readonly saving: boolean;
  readonly setSaving: (saving: boolean) => void;
  readonly onDone: () => void;
}) {
  const [name, setName] = useState("");
  const [problem, setProblem] = useState<string | null>(null);
  const [failure, setFailure] = useState<string | null>(null);
  const [imported, setImported] = useState<BotImport | null>();
  const changeImport = useCallback((value: BotImport | null | undefined) => {
    setFailure(null);
    setImported(value);
  }, []);
  const model = useBotModelChoice(engineKey, ai);
  const fieldId = useId();
  const errorId = useId();

  const submit = (event: SubmitEvent<HTMLFormElement>) => {
    event.preventDefault();
    if (saving || imported === null) return;
    const form = event.currentTarget;
    const trimmed = name.trim();
    const found = nameProblem(trimmed);
    if (found !== null) {
      setProblem(found);
      document.getElementById(fieldId)?.focus();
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
    const aiChoice =
      choice === null
        ? undefined
        : { accountId: choice.accountId, model: choice.model };
    const result =
      imported === undefined
        ? onCreate(trimmed, aiChoice)
        : onCreate(trimmed, aiChoice, imported);
    if (result === undefined) {
      onDone();
      return;
    }
    setSaving(true);
    setFailure(null);
    function finish(error: string | null) {
      setSaving(false);
      // An old response must not dismiss another engine's form.
      if (!form.isConnected) return;
      if (error === null) onDone();
      else setFailure(error);
    }
    void result.then(finish, () => {
      finish(
        "Could not confirm creation. Check your bots before trying again.",
      );
    });
  };

  return (
    <form
      noValidate
      onSubmit={submit}
      className="flex min-h-0 min-w-0 flex-col gap-4"
    >
      {/* Leave space for focus outlines without indenting the fields. */}
      <div
        className="
          -m-1 min-h-0 scroll-p-1 overflow-y-auto overscroll-contain p-1
        "
      >
        <fieldset disabled={saving} className="flex min-w-0 flex-col gap-4">
          <div className="flex flex-col gap-2">
            <label
              htmlFor={fieldId}
              className="
                text-sm font-medium text-foreground
                max-lg:text-base
              "
            >
              Bot name
            </label>
            <Input
              id={fieldId}
              value={name}
              autoComplete="off"
              className="max-lg:text-lg"
              aria-invalid={problem === null ? undefined : true}
              aria-describedby={problem === null ? undefined : errorId}
              onChange={(event) => {
                setName(event.target.value);
                setProblem(null);
                setFailure(null);
              }}
            />
            {problem === null ? null : (
              <p id={errorId} role="alert" className="text-xs text-destructive">
                {problem}
              </p>
            )}
          </div>
          <BotModelFields value={model} />
          <BotImportFields
            engineKey={engineKey}
            value={imported}
            onChange={changeImport}
          />
        </fieldset>
      </div>
      <Problem>{failure}</Problem>
      <DialogFooter
        className="
          shrink-0
          max-sm:grid max-sm:grid-cols-2
        "
      >
        <DialogClose asChild>
          <Button variant="secondary" disabled={saving}>
            Cancel
          </Button>
        </DialogClose>
        <Button type="submit" disabled={saving || imported === null}>
          {saving ? "Creating…" : "Create bot"}
        </Button>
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
  readonly onCreate: CreateBot["create"];
  readonly disabled: boolean;
  readonly triggerLabel?: string;
  readonly trigger?: "button" | "icon" | "quiet";
}) {
  const [open, setOpen] = useState(false);
  const [saving, setSaving] = useState(false);

  return (
    <Dialog
      open={open}
      onOpenChange={(next) => {
        if (!saving) setOpen(next);
      }}
    >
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
        ) : trigger === "quiet" ? (
          <Button
            variant="ghost"
            size="sm"
            disabled={disabled}
            className="
              min-w-min shrink gap-2 px-2 text-base
              max-sm:max-w-max max-sm:grow max-sm:basis-0 max-sm:gap-1
              max-sm:px-1
              sm:max-lg:pointer-coarse:phone-stage:w-12
            "
          >
            <Bot aria-hidden="true" className="size-5 shrink-0" />
            <span
              className="
                whitespace-normal
                sm:max-lg:pointer-coarse:phone-stage:sr-only
              "
            >
              {triggerLabel}
            </span>
          </Button>
        ) : (
          <Button variant="outline" size="sm" disabled={disabled}>
            <Plus aria-hidden="true" className="size-4" />
            {triggerLabel}
          </Button>
        )}
      </DialogTrigger>
      <DialogContent
        className="
          max-h-full recipient-width gap-4 overflow-hidden
          max-sm:p-4
          sm:w-full
          md:w-full
          lg:w-full
          xl:w-full
        "
        onCloseAutoFocus={(event) => {
          // The new bot's chat may already have the focus in its field.
          if (document.activeElement !== document.body) {
            event.preventDefault();
          }
        }}
      >
        <DialogHeader className="shrink-0">
          <DialogTitle>New bot</DialogTitle>
          <DialogDescription>
            Visible on all your paired devices.
          </DialogDescription>
        </DialogHeader>
        <CreateBotForm
          // Another engine's accounts are not this one's.
          key={engineKey}
          engineKey={engineKey}
          ai={ai}
          onCreate={onCreate}
          saving={saving}
          setSaving={setSaving}
          onDone={() => {
            setOpen(false);
          }}
        />
      </DialogContent>
    </Dialog>
  );
}

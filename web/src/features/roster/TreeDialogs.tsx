import {
  useEffect,
  useId,
  useRef,
  useState,
  type ReactNode,
  type SubmitEvent,
} from "react";

import {
  MAX_TITLE_CHARS,
  type ChatTree,
  type Engine,
  type TreeChange,
} from "../connection";
import { useWide } from "../shell/useWide";
import {
  Button,
  cn,
  CreationDialogContent,
  Dialog,
  DialogClose,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
  Input,
} from "../../ui";
import { changeProblem, titleProblem } from "./TreeDialogModel";

/**
 * Which tree dialog is open: a new folder, or renaming one chat or folder.
 * Chats move by dragging or by cut and paste, never in a dialog.
 */
export type TreeDialog =
  | { readonly op: "folder" }
  | {
      readonly op: "rename";
      readonly kind: "chat" | "folder";
      readonly id: number;
    };

type Done = (id: number) => void;

/**
 * Sends one tree change at a time. The dialog stays open, with its fields,
 * until the engine applied the change; a failure is announced and the
 * fields stay as they were. A dialog closed meanwhile ignores the outcome.
 */
function useChange(engine: Pick<Engine, "changeTree">) {
  const [pending, setPending] = useState(false);
  const [failure, setFailure] = useState<string | null>(null);
  const open = useRef(true);
  useEffect(() => {
    open.current = true;
    return () => {
      open.current = false;
    };
  }, []);
  const send = (change: TreeChange, done: Done) => {
    if (engine.changeTree === undefined) {
      setFailure("This engine cannot change chats.");
      return;
    }
    setPending(true);
    setFailure(null);
    void engine.changeTree(change).then(
      (id) => {
        if (open.current) done(id);
      },
      (error: unknown) => {
        if (!open.current) return;
        setPending(false);
        setFailure(changeProblem(error));
      },
    );
  };
  return { pending, failure, send };
}

function TitleField({
  label,
  value,
  hint,
  creation,
  problem,
  onChange,
}: {
  readonly label: string;
  readonly value: string;
  readonly hint?: string | undefined;
  readonly creation?: boolean;
  readonly problem: string | null;
  readonly onChange: (value: string) => void;
}) {
  const fieldId = useId();
  const hintId = useId();
  const note = problem ?? hint;
  return (
    <div className="flex flex-col gap-2">
      <label
        htmlFor={fieldId}
        className={cn(
          "text-sm font-medium text-foreground",
          creation && "max-lg:text-base",
        )}
      >
        {label}
      </label>
      <Input
        id={fieldId}
        className={cn(creation && "max-lg:text-lg")}
        value={value}
        autoComplete="off"
        aria-invalid={problem === null ? undefined : true}
        aria-describedby={note === undefined ? undefined : hintId}
        onChange={(event) => {
          onChange(event.target.value);
        }}
      />
      {note === undefined ? null : (
        <p
          id={hintId}
          className={cn(
            "text-xs",
            problem === null ? "text-muted-foreground" : "text-destructive",
          )}
        >
          {note}
        </p>
      )}
    </div>
  );
}

/** The failure of the latest attempt, the Cancel button, and the submit. */
function Footer({
  failure,
  pending,
  creation,
  submit,
}: {
  readonly failure: string | null;
  readonly pending: boolean;
  readonly creation?: boolean;
  readonly submit: string;
}) {
  return (
    <>
      {failure === null ? null : (
        <p
          role="alert"
          className={cn(
            "text-sm text-destructive",
            creation && "max-lg:wrap-anywhere",
          )}
        >
          {failure}
        </p>
      )}
      <DialogFooter
        className={cn(
          creation && "max-lg:grid max-lg:grid-cols-2",
          creation && "max-lg:*:text-base",
        )}
      >
        <DialogClose asChild>
          <Button variant="secondary" disabled={creation && pending}>
            Cancel
          </Button>
        </DialogClose>
        <Button
          type="submit"
          disabled={pending}
          aria-busy={pending || undefined}
        >
          {submit}
        </Button>
      </DialogFooter>
    </>
  );
}

function Header({
  title,
  children,
}: {
  readonly title: string;
  readonly children: ReactNode;
}) {
  return (
    <DialogHeader>
      <DialogTitle>{title}</DialogTitle>
      <DialogDescription>{children}</DialogDescription>
    </DialogHeader>
  );
}

/** Shown when the item a dialog is about no longer exists. */
function Gone({
  title,
  text,
}: {
  readonly title: string;
  readonly text: string;
}) {
  return (
    <>
      <Header title={title}>{text}</Header>
      <DialogFooter>
        <DialogClose asChild>
          <Button variant="secondary">Close</Button>
        </DialogClose>
      </DialogFooter>
    </>
  );
}

/** A new, empty folder. */
function FolderForm({
  engine,
  onClose,
}: {
  readonly engine: Pick<Engine, "changeTree">;
  readonly onClose: () => void;
}) {
  const wide = useWide();
  const [title, setTitle] = useState("");
  const [problem, setProblem] = useState<string | null>(null);
  const { pending, failure, send } = useChange(engine);

  const submit = (event: SubmitEvent<HTMLFormElement>) => {
    event.preventDefault();
    const trimmed = title.trim();
    const found = titleProblem(trimmed);
    setProblem(found);
    if (found === null) send({ op: "folder", title: trimmed }, onClose);
  };

  return (
    <CreationDialogContent
      wide={wide}
      onDismiss={onClose}
      aria-busy={pending || undefined}
    >
      <DialogHeader>
        <DialogTitle className="max-lg:text-xl">New folder</DialogTitle>
        <DialogDescription className="max-lg:text-base">
          Drag bot chats into it.
        </DialogDescription>
      </DialogHeader>
      <form
        noValidate
        onSubmit={submit}
        className="
          flex flex-col gap-5
          max-lg:gap-4
        "
      >
        <TitleField
          creation
          label="Folder name"
          value={title}
          problem={problem}
          onChange={(next) => {
            setTitle(next);
            setProblem(null);
          }}
        />
        <Footer
          creation
          failure={failure}
          pending={pending}
          submit="Create folder"
        />
      </form>
    </CreationDialogContent>
  );
}

/** A new title for one chat or folder. */
function RenameForm({
  engine,
  kind,
  id,
  current,
  onDone,
}: {
  readonly engine: Pick<Engine, "changeTree">;
  readonly kind: "chat" | "folder";
  readonly id: number;
  readonly current: string;
  readonly onDone: Done;
}) {
  const [title, setTitle] = useState(current);
  const [problem, setProblem] = useState<string | null>(null);
  const { pending, failure, send } = useChange(engine);

  const submit = (event: SubmitEvent<HTMLFormElement>) => {
    event.preventDefault();
    const trimmed = title.trim();
    const found = titleProblem(trimmed);
    setProblem(found);
    if (found !== null) return;
    if (trimmed === current) {
      onDone(id);
      return;
    }
    send({ op: "rename", kind, id, title: trimmed }, onDone);
  };

  return (
    <>
      <Header title={`Rename ${kind}`}>
        The new name shows on every device.
      </Header>
      <form noValidate onSubmit={submit} className="flex flex-col gap-5">
        <TitleField
          label={kind === "chat" ? "Chat name" : "Folder name"}
          value={title}
          hint={`Up to ${String(MAX_TITLE_CHARS)} characters.`}
          problem={problem}
          onChange={(next) => {
            setTitle(next);
            setProblem(null);
          }}
        />
        <Footer failure={failure} pending={pending} submit="Rename" />
      </form>
    </>
  );
}

function RenameBody({
  dialog,
  engine,
  tree,
  onClose,
}: {
  readonly dialog: Extract<TreeDialog, { op: "rename" }>;
  readonly engine: Pick<Engine, "changeTree">;
  readonly tree: ChatTree;
  readonly onClose: () => void;
}) {
  const current =
    dialog.kind === "chat"
      ? tree.chats.find((chat) => chat.id === dialog.id)?.title
      : tree.folders.find((folder) => folder.id === dialog.id)?.title;
  if (current === undefined)
    return (
      <Gone
        title={`Rename ${dialog.kind}`}
        text={`This ${dialog.kind} is no longer available.`}
      />
    );
  return (
    <RenameForm
      engine={engine}
      kind={dialog.kind}
      id={dialog.id}
      current={current}
      onDone={onClose}
    />
  );
}

/**
 * The open tree dialog; mount it only while one is open. Every change goes
 * to the engine, and the tree shows it once the engine reloaded it; success
 * closes the dialog.
 */
export function TreeDialogs(props: {
  readonly dialog: TreeDialog;
  readonly engine: Pick<Engine, "changeTree">;
  readonly tree: ChatTree;
  readonly onClose: () => void;
}) {
  return (
    <Dialog
      open
      onOpenChange={(open) => {
        if (!open) props.onClose();
      }}
    >
      {props.dialog.op === "folder" ? (
        <FolderForm engine={props.engine} onClose={props.onClose} />
      ) : (
        <DialogContent>
          <RenameBody {...props} dialog={props.dialog} />
        </DialogContent>
      )}
    </Dialog>
  );
}

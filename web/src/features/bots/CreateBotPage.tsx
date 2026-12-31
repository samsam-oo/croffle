import { ArrowLeft, ChevronRight, Import, X } from "lucide-react";
import {
  useCallback,
  useEffect,
  useEffectEvent,
  useId,
  useLayoutEffect,
  useRef,
  useState,
  type SubmitEvent,
} from "react";

import { t, type PlainKey } from "../../i18n";
import { Button, cn, composes, Input, modalOpen } from "../../ui";
import type { AiView } from "../ai/ChatAi";
import { problemOf, problemText } from "../connection/problems";
import type { ProblemKey } from "../connection/types";
import { Problem } from "../settings/Problem";
import { useWide } from "../shell/useWide";
import type { BotImport } from "./botImport";
import { BotImportFields } from "./BotImportFields";
import { BotModelFields, useBotModelChoice } from "./BotModelFields";
import type { CreateBot } from "./useCreateBot";

/** Engine limit for bot names, in Unicode characters. */
const MAX_NAME_CHARS = 64;

/** Control characters are rejected by the engine; reject them here first. */
const CONTROL = /\p{Cc}/u;

type NameProblem = PlainKey | "bots.create.name.long";

function nameProblem(name: string): NameProblem | null {
  if (name.length === 0) return "bots.create.name.missing";
  if (Array.from(name).length > MAX_NAME_CHARS) return "bots.create.name.long";
  if (CONTROL.test(name)) return "bots.create.name.characters";
  return null;
}

function nameProblemText(problem: NameProblem): string {
  return problem === "bots.create.name.long"
    ? t(problem, { max: MAX_NAME_CHARS })
    : t(problem);
}

/** Why no bot was made: what the engine connection said, or a key. */
type Failure =
  | { readonly problem: ProblemKey }
  | { readonly message: string }
  | { readonly key: PlainKey };

function failureText(failure: Failure): string {
  if ("problem" in failure) return problemText(failure.problem);
  return "key" in failure ? t(failure.key) : failure.message;
}

/** A trusted selection is still a draft until the user applies it. */
type Setup =
  | { step: "ready"; selection: BotImport | undefined }
  | { step: "import" | "draft"; selection: BotImport | null };

function summary(selection: BotImport): string {
  const items =
    Number(selection.soul !== undefined) +
    Number(selection.memory !== undefined) +
    (selection.notes?.length ?? 0) +
    (selection.skills?.length ?? 0) +
    (selection.chats?.length ?? 0);
  return t("bots.create.import.selected", { count: items });
}

interface CreateBotPageProps {
  readonly engineKey: string;
  readonly ai: AiView;
  readonly onCreate: CreateBot["create"];
  readonly disabled: boolean;
  readonly onCancel: () => void;
  readonly onDone: () => void;
}

export function CreateBotPage(props: CreateBotPageProps) {
  // Never take a draft or a pending creation to a different engine.
  return <SetupPage key={props.engineKey} {...props} />;
}

function SetupPage({
  engineKey,
  ai,
  onCreate,
  disabled,
  onCancel,
  onDone,
}: CreateBotPageProps) {
  const [setup, setSetup] = useState<Setup>({
    step: "ready",
    selection: undefined,
  });
  const [name, setName] = useState("");
  const [problem, setProblem] = useState<NameProblem | null>(null);
  const [failure, setFailure] = useState<Failure | null>(null);
  const [saving, setSaving] = useState(false);
  const model = useBotModelChoice(engineKey, ai);
  const page = useRef<HTMLElement>(null);
  const heading = useRef<HTMLHeadingElement>(null);
  const nameField = useRef<HTMLInputElement>(null);
  const fieldId = useId();
  const errorId = useId();
  const importDetailId = useId();
  const wide = useWide();
  const { step, selection } = setup;
  const importing = step === "import";
  const fromScratch = selection === undefined;
  const imported = setup.step === "ready" ? setup.selection : null;
  const blocked = disabled || saving || model.awaitingModel;

  // Don't open the phone keyboard on entry or refocus on a resize.
  const focusStep = useEffectEvent(() => {
    const target = fromScratch && wide ? nameField : heading;
    target.current?.focus({ preventScroll: true });
  });
  useLayoutEffect(() => {
    if (page.current) page.current.scrollTop = 0;
    focusStep();
  }, [importing, fromScratch]);

  const back = () => {
    if (step === "import") setSetup({ step: "draft", selection });
    else onCancel();
  };
  const escape = useEffectEvent((event: KeyboardEvent) => {
    if (
      event.key !== "Escape" ||
      event.defaultPrevented ||
      event.repeat ||
      saving ||
      composes(event) ||
      modalOpen()
    )
      return;
    event.preventDefault();
    back();
  });
  useEffect(() => {
    const keyDown = (event: KeyboardEvent) => {
      escape(event);
    };
    window.addEventListener("keydown", keyDown);
    return () => {
      window.removeEventListener("keydown", keyDown);
    };
  }, []);

  const changeImport = useCallback((value: BotImport | null) => {
    setSetup((current) => ({
      step: current.step === "import" ? "import" : "draft",
      selection: value,
    }));
  }, []);

  const submit = (event: SubmitEvent<HTMLFormElement>) => {
    event.preventDefault();
    if (blocked || imported === null) return;
    const form = event.currentTarget;
    const trimmed = name.trim();
    const found = nameProblem(trimmed);
    if (found !== null) {
      setProblem(found);
      nameField.current?.focus();
      return;
    }
    if (model.accountProblem !== null || model.modelProblem !== null) {
      form.querySelector<HTMLElement>('[aria-invalid="true"]')?.focus();
      return;
    }
    const { choice } = model;
    const aiChoice =
      choice === null
        ? undefined
        : { accountId: choice.accountId, model: choice.model.trim() };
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
    function finish(error: Failure | null) {
      if (!form.isConnected) return;
      setSaving(false);
      if (error === null) onDone();
      else setFailure(error);
    }
    void result.then(
      (message) => {
        if (message === null) {
          finish(null);
          return;
        }
        const problem = problemOf(message);
        finish(problem === null ? { message } : { problem });
      },
      () => {
        finish({ key: "bots.create.unconfirmed" });
      },
    );
  };

  return (
    <section
      ref={page}
      aria-label={t("bots.create.title")}
      aria-busy={saving}
      className="
        min-h-0 min-w-0 flex-1 create-bot-scroll overflow-y-auto
        overscroll-contain bg-background px-5
        sm:px-8
      "
    >
      <div
        className={cn(
          `
            mx-auto flex w-full min-w-0 flex-col gap-8 pt-8
            lg:pt-16
          `,
          importing ? "thread-width" : "recipient-width",
        )}
      >
        <h1
          ref={heading}
          tabIndex={-1}
          className="
            text-2xl font-semibold tracking-tight text-foreground
            focus:outline-none
          "
        >
          {importing ? t("bots.create.import") : t("bots.create.title")}
        </h1>
        {importing ? null : (
          <form noValidate onSubmit={submit}>
            <fieldset disabled={saving} className="flex min-w-0 flex-col gap-6">
              <div className="flex flex-col gap-2">
                <label
                  htmlFor={fieldId}
                  className="
                    text-sm font-medium text-foreground
                    max-lg:text-base
                  "
                >
                  {t("bots.create.name")}
                </label>
                <Input
                  ref={nameField}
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
                <Problem id={errorId}>
                  {problem && nameProblemText(problem)}
                </Problem>
              </div>
              <BotModelFields value={model} />
              <div
                className="
                  flex items-center gap-2 border-y border-foreground/10 py-2
                "
              >
                <Button
                  variant="ghost"
                  aria-label={
                    fromScratch
                      ? t("bots.create.import")
                      : t("bots.create.import.edit")
                  }
                  aria-describedby={fromScratch ? undefined : importDetailId}
                  className="
                    -mx-2 min-w-0 flex-1 justify-start gap-3 px-2 py-3 text-left
                    text-base whitespace-normal text-foreground
                  "
                  onClick={() => {
                    setFailure(null);
                    setSetup({ step: "import", selection: selection ?? null });
                  }}
                >
                  <Import aria-hidden="true" className="size-5 shrink-0" />
                  <span className="flex min-w-0 flex-1 flex-col gap-1">
                    {fromScratch
                      ? t("bots.create.import")
                      : t("bots.create.import.edit")}
                    {imported === undefined ? null : (
                      <span
                        id={importDetailId}
                        className="text-sm font-normal text-muted-foreground"
                      >
                        {imported === null
                          ? t("bots.create.import.unfinished")
                          : summary(imported)}
                      </span>
                    )}
                  </span>
                  <ChevronRight
                    aria-hidden="true"
                    className="size-4 shrink-0 text-muted-foreground"
                  />
                </Button>
                {fromScratch ? null : (
                  <Button
                    variant="ghost"
                    size="icon"
                    aria-label={t("bots.create.import.remove")}
                    title={t("bots.create.import.remove")}
                    onClick={() => {
                      setFailure(null);
                      setSetup({ step: "ready", selection: undefined });
                    }}
                  >
                    <X aria-hidden="true" className="size-4" />
                  </Button>
                )}
              </div>
            </fieldset>
            <Actions failure={failure} onBack={back} saving={saving}>
              <Button type="submit" disabled={blocked || imported === null}>
                {saving ? t("bots.create.creating") : t("bots.create.submit")}
              </Button>
            </Actions>
          </form>
        )}
        {selection === undefined ? null : (
          <div hidden={!importing}>
            <BotImportFields
              engineKey={engineKey}
              value={selection}
              onChange={changeImport}
            />
          </div>
        )}
        {importing ? (
          <Actions onBack={back} importing>
            <Button
              disabled={selection === null}
              onClick={() => {
                if (selection !== null) setSetup({ step: "ready", selection });
              }}
            >
              {t("bots.create.import.use")}
            </Button>
          </Actions>
        ) : null}
      </div>
    </section>
  );
}

function Actions({
  failure = null,
  onBack,
  saving = false,
  importing = false,
  children,
}: {
  readonly failure?: Failure | null;
  readonly onBack: () => void;
  readonly saving?: boolean;
  readonly importing?: boolean;
  readonly children: React.ReactNode;
}) {
  return (
    <footer
      className={cn(
        `
          sticky bottom-0 z-sticky flex flex-col gap-3 bg-background pt-4
          safe-bottom
        `,
        importing ? "-mt-4" : "mt-4",
      )}
    >
      <Problem>{failure && failureText(failure)}</Problem>
      <div
        className="
          flex items-center justify-end gap-2
          max-lg:justify-between
          max-lg:*:px-3 max-lg:*:text-base
        "
      >
        <Button variant="ghost" disabled={saving} onClick={onBack}>
          {importing ? (
            <>
              <ArrowLeft aria-hidden="true" className="size-4" />
              {t("bots.create.back")}
            </>
          ) : (
            t("bots.create.cancel")
          )}
        </Button>
        {children}
      </div>
    </footer>
  );
}

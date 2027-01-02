import {
  CircleCheck,
  Download,
  LoaderCircle,
  TriangleAlert,
} from "lucide-react";
import { useRef, useState, type ReactNode } from "react";

import { t } from "../../i18n";
import {
  Button,
  CopyButton,
  DOUBLE_MS,
  SettingsGroup,
  SettingsRow,
  SettingsSection,
  cn,
  useSecondPress,
} from "../../ui";
import { RowIcon } from "./AddRow";
import { Problem } from "./Problem";
import { updateStep, type NodeUpdate, type UpdateStep } from "./nodeUpdates";

const ICONS = {
  available: Download,
  running: LoaderCircle,
  done: CircleCheck,
  failed: TriangleAlert,
  manual: Download,
};

function StepIcon({ kind }: { readonly kind: UpdateStep["kind"] }) {
  const Icon = ICONS[kind];
  return (
    <Icon
      aria-hidden="true"
      className={cn(
        "size-5 shrink-0 text-foreground",
        kind === "running" && "sign-in-spinner",
        kind === "done" && "text-success",
        kind === "failed" && "text-destructive",
      )}
    />
  );
}

function wordsOf(step: UpdateStep): { title: string; hint: string } {
  switch (step.kind) {
    case "available":
      return {
        title: t("nodes.update.new", { version: step.latest }),
        hint: t("nodes.update.new.hint", { version: step.version }),
      };
    case "running":
      return {
        title: t("nodes.update.running"),
        hint: t("nodes.update.running.hint"),
      };
    case "done":
      return {
        title: t("nodes.update.done"),
        hint: t("nodes.update.done.hint", { version: step.version }),
      };
    case "failed":
      return {
        title: t("nodes.update.failed"),
        hint:
          step.version === null
            ? t("nodes.update.failed.unknown")
            : t("nodes.update.failed.hint", { version: step.version }),
      };
    case "manual":
      return {
        title: t("nodes.update.new", { version: step.latest }),
        hint: t(
          step.daemon
            ? "nodes.update.manual.daemon"
            : "nodes.update.manual.hint",
        ),
      };
  }
}

/** One of two texts, with the room of the longer so that nothing moves. */
function Either({
  second,
  children,
}: {
  /** Shown instead of `children` while it is `on`. */
  readonly second: { readonly on: boolean; readonly text: string };
  readonly children: ReactNode;
}) {
  return (
    <span className="grid">
      <span
        aria-hidden={second.on || undefined}
        className={cn("col-start-1 row-start-1", second.on && "invisible")}
      >
        {children}
      </span>
      <span
        aria-hidden={!second.on || undefined}
        className={cn("col-start-1 row-start-1", !second.on && "invisible")}
      >
        {second.text}
      </span>
    </span>
  );
}

interface NodeUpdateProps {
  readonly update: NodeUpdate | undefined;
  /** What the node is called, which tells the buttons of a list apart. */
  readonly label: string;
  /** Whether a desktop app runs it. */
  readonly app: boolean;
  readonly disabled: boolean;
  /** With `force`, also while the node is at work. */
  readonly onStart: (force: boolean) => void;
}

/**
 * The update of a node: that there is one, how it goes, and how it ended.
 * While a bot uses the node, the first press says what an update stops and
 * only the second one starts it. Nothing while there is nothing to tell.
 */
function useUpdateStep({
  update,
  label,
  app,
  disabled,
  onStart,
}: NodeUpdateProps) {
  const step = update === undefined ? null : updateStep(update, app);
  const status = useRef<HTMLSpanElement>(null);
  const began = useRef(-Infinity);
  const begin = (force: boolean) => {
    const now = performance.now();
    // Refused meanwhile, it asks: not answered by the same double click.
    if (now - began.current < DOUBLE_MS) return;
    began.current = now;
    onStart(force);
    // The button leaves while it runs: the words keep its focus.
    status.current?.focus({ preventScroll: true });
  };
  const press = useSecondPress(
    () => {
      begin(true);
      // What the first press was told about: this step, to this version.
    },
    step === null ? null : `${step.kind} ${update?.status.latest ?? ""}`,
  );
  const [spelled, setSpelled] = useState(false);
  if (step === null) return null;

  const starts = step.kind === "available" || step.kind === "failed";
  const asking = starts && (step.refused || (step.busy && press.asking));
  let control: ReactNode = null;
  if (step.kind === "manual") {
    control = (
      <CopyButton
        variant="secondary"
        size="sm"
        text={step.command}
        aria-label={t("nodes.update.copyOf", { name: label })}
        onRefused={() => {
          setSpelled(true);
        }}
      >
        {t("screen.add.command.copy")}
      </CopyButton>
    );
  } else if (starts && (step.kind === "available" || step.again)) {
    const first =
      step.kind === "available"
        ? t("nodes.update.start")
        : t("common.tryAgain");
    const action = t(
      step.kind === "available" ? "nodes.update.of" : "nodes.update.again",
      { name: label },
    );
    const direct = {
      onClick: () => {
        begin(step.refused);
      },
    };
    control = (
      <Button
        size="sm"
        variant={
          asking
            ? "destructive"
            : step.kind === "available"
              ? "default"
              : "secondary"
        }
        aria-label={asking ? t("ui.secondPress.of", { action }) : action}
        disabled={disabled}
        {...(step.busy && !step.refused ? press.props : direct)}
      >
        <Either second={{ on: asking, text: t("ui.secondPress") }}>
          {first}
        </Either>
      </Button>
    );
  }
  return {
    step,
    status,
    asking,
    starts,
    control,
    words: wordsOf(step),
    command: spelled && step.kind === "manual" ? step.command : null,
    problem: update?.problem ?? null,
  };
}

/** On the page of the node, with what to know before and after. */
export function NodeUpdateCard(props: NodeUpdateProps) {
  const shown = useUpdateStep(props);
  if (shown === null) return null;
  const { step, status, asking, starts, control, words, command, problem } =
    shown;
  return (
    <SettingsSection>
      <SettingsGroup>
        <SettingsRow
          leading={<StepIcon kind={step.kind} />}
          label={
            <span
              ref={status}
              role="status"
              tabIndex={-1}
              className="outline-none"
            >
              {starts ? (
                <Either second={{ on: asking, text: t("nodes.update.busy") }}>
                  {words.title}
                </Either>
              ) : (
                words.title
              )}
            </span>
          }
          description={
            <>
              {starts ? (
                <Either
                  second={{ on: asking, text: t("nodes.update.busy.hint") }}
                >
                  {words.hint}
                </Either>
              ) : (
                words.hint
              )}
              {command === null ? null : (
                <code className="mt-1 block text-xs select-text">
                  {command}
                </code>
              )}
            </>
          }
          control={control}
        />
      </SettingsGroup>
      <Problem>{problem === null ? null : t(problem)}</Problem>
    </SettingsSection>
  );
}

/** Below the row of the node in the list: a single line, as far as it can. */
export function NodeUpdateStrip(props: NodeUpdateProps) {
  const shown = useUpdateStep(props);
  if (shown === null) return null;
  const { step, status, asking, control, words, command, problem } = shown;
  return (
    <div className="mx-3 mb-2 flex flex-col gap-2 rounded-xl bg-muted p-2">
      <div
        className="
          flex min-h-10 min-w-0 items-center gap-3
          pointer-coarse:min-h-11
        "
      >
        <RowIcon>
          <StepIcon kind={step.kind} />
        </RowIcon>
        <span
          ref={status}
          role="status"
          tabIndex={-1}
          className="min-w-0 flex-1 text-sm outline-none"
        >
          <span className="font-medium text-foreground">
            {asking ? t("nodes.update.busy") : words.title}
          </span>
          {asking ? (
            <span className="block text-xs text-muted-foreground">
              {t("nodes.update.busy.hint")}
            </span>
          ) : null}
        </span>
        {control}
      </div>
      {command === null ? null : (
        <code className="text-xs wrap-anywhere select-text">{command}</code>
      )}
      <Problem>{problem === null ? null : t(problem)}</Problem>
    </div>
  );
}

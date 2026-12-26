import { FileText, Upload, X } from "lucide-react";
import { useEffect, useId, useRef, useState } from "react";

import { Button, cn, Input } from "../../../ui";
import { Problem } from "../../settings/Problem";
import { Disclosure } from "../Disclosure";
import { PlainText } from "../PlainText";
import { byteLength } from "../text";
import { useFileDrop } from "../useFileDrop";
import { readFile } from "./fileText";
import { valueOf, type WidgetProps } from "./widget";

/**
 * One file, chosen or dropped here. Only its text goes into the answer, and
 * the user can read exactly that text before it is sent. Until it is read,
 * and when it cannot be, it answers with empty content, which
 * `answerProblem` holds back: a chosen file never goes out as a skipped one.
 */
export function FileInput({ question, answer, onChange }: WidgetProps) {
  const hintId = useId();
  const input = useRef<HTMLInputElement>(null);
  const button = useRef<HTMLButtonElement>(null);
  const [reading, setReading] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);
  /** Counts what was chosen, so only the last file read becomes the answer. */
  const chosen = useRef(0);
  // The card may have changed other answers while a file was read.
  const report = useRef(onChange);
  useEffect(() => {
    report.current = onChange;
  }, [onChange]);
  useEffect(
    () => () => {
      chosen.current += 1;
    },
    [],
  );

  const value = valueOf(answer);
  const file =
    typeof value === "object" && "content" in value ? value : undefined;

  const choose = (files: readonly File[]) => {
    const [first] = files;
    if (first === undefined) {
      return;
    }
    chosen.current += 1;
    const turn = chosen.current;
    const many = files.length > 1;
    onChange({
      state: "answered",
      value: {
        name: many ? `${String(files.length)} files` : first.name,
        content: "",
      },
    });
    if (many) {
      setReading(false);
      setProblem("Choose one file only.");
      return;
    }
    setProblem(null);
    setReading(true);
    void readFile(first).then((read) => {
      if (chosen.current !== turn) {
        return;
      }
      setReading(false);
      if (typeof read === "string") {
        setProblem(read);
      } else {
        report.current({ state: "answered", value: read });
      }
    });
  };
  const drop = useFileDrop(true, choose);

  return (
    <div className="flex min-w-0 flex-col gap-2">
      <div
        {...drop.bind}
        className={cn(
          "flex min-w-0 flex-col items-start gap-2 rounded-lg bg-input p-3",
          drop.over && "outline-2 outline-offset-2 outline-field-ring",
        )}
      >
        {file === undefined ? null : (
          <div className="flex w-full min-w-0 items-center gap-2">
            <FileText
              aria-hidden="true"
              className="size-5 shrink-0 text-muted-foreground"
            />
            <div className="flex min-w-0 flex-1 flex-col">
              <span className="text-base wrap-anywhere text-foreground">
                <PlainText text={file.name} strict />
              </span>
              <span className="text-xs text-muted-foreground">
                {file.content !== ""
                  ? `${String(Math.ceil(byteLength(file.content) / 1024))} KB of text`
                  : reading
                    ? "Reading…"
                    : "Not ready to send"}
              </span>
            </div>
            <Button
              variant="ghost"
              size="icon"
              aria-label={`Remove ${file.name}`}
              title="Remove"
              onClick={() => {
                chosen.current += 1;
                setReading(false);
                setProblem(null);
                onChange(undefined);
                button.current?.focus();
              }}
            >
              <X aria-hidden="true" className="size-4" />
            </Button>
          </div>
        )}
        <Input
          ref={input}
          type="file"
          hidden
          aria-label={question.title}
          onChange={(event) => {
            const field = event.currentTarget;
            choose(Array.from(field.files ?? []));
            // The same file can be chosen again once removed or changed.
            field.value = "";
          }}
        />
        <Button
          ref={button}
          variant="secondary"
          aria-describedby={hintId}
          onClick={() => {
            input.current?.click();
          }}
        >
          <Upload aria-hidden="true" className="size-4" />
          {file === undefined ? "Choose file" : "Choose another file"}
        </Button>
        <p id={hintId} className="text-xs text-muted-foreground">
          Text, CSV, or Excel (.xlsx), up to 16 KB of text. An Excel file is
          sent as CSV, without hidden sheets.
        </p>
      </div>
      <p role="status" className="sr-only">
        {reading ? "Reading the file…" : null}
      </p>
      <Problem>{problem}</Problem>
      {file === undefined || file.content === "" ? null : (
        <Disclosure
          icon={<FileText aria-hidden="true" className="size-4 shrink-0" />}
          summary={
            <span className="min-w-0 truncate font-medium text-foreground">
              Text the bot gets
            </span>
          }
          title="Text the bot gets"
        >
          <pre
            // Focusable, so that the arrow keys scroll it too.
            tabIndex={0}
            role="region"
            aria-label="Text the bot gets"
            className="
              exact-request overflow-y-auto rounded-lg bg-surface-sunken px-3
              py-2 font-mono text-xs wrap-break-word whitespace-pre-wrap
              text-foreground
              focus-visible:outline-2 focus-visible:outline-offset-2
              focus-visible:outline-ring
            "
          >
            <PlainText text={file.content.replaceAll("\r\n", "\n")} strict />
          </pre>
        </Disclosure>
      )}
    </div>
  );
}

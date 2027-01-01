import { useState } from "react";

import { useT } from "../../i18n";
import { Loading, LongLines } from "./Lines";
import { Near } from "./Near";
import { useBody, useFiles } from "./useWorkDetail";
import { linesOf, type ChangedFile } from "./work";

/** Where a file stands among all that were changed, as far as read. */
export interface Placed {
  readonly file: ChangedFile | null;
  readonly index: number;
  readonly files: readonly ChangedFile[];
  readonly state: ReturnType<typeof useFiles>;
}

/** Finds `file` among the changed ones, reading on until it is there. */
export function usePlaced(workId: number, file: string | null): Placed {
  const [pages, setPages] = useState(1);
  const state = useFiles(workId, pages, file !== null);
  const files = state.files ?? [];
  const index = files.findIndex((one) => one.file === file);
  // The one after the last read is there to go to as well.
  const short = index < 0 || index === files.length - 1;
  const read = Math.ceil(files.length / PAGE);
  if (file !== null && short && state.more && read === pages) {
    setPages(pages + 1);
  }
  return { file: files[index] ?? null, index, files, state };
}

/** As many files as the engine answers at a time. */
const PAGE = 100;

/** One edit, drawn from edge to edge. */
function Edit({
  workId,
  step,
  name,
  place,
  onDrawn,
}: {
  readonly workId: number;
  readonly step: number;
  readonly name: string;
  /** "2 / 5"; null for the only one. */
  readonly place: string | null;
  /** It is there, and near its end. */
  readonly onDrawn: (() => void) | null;
}) {
  const t = useT();
  const { body, failed, retry } = useBody(workId, step);
  return (
    <section className="flex min-w-0 flex-col">
      {place === null ? null : (
        <h4 className="px-3 py-2 text-xs text-muted-foreground">{place}</h4>
      )}
      {body === null ? (
        <Loading failed={failed} onRetry={retry} />
      ) : (
        <>
          <LongLines
            edit
            flush
            lines={linesOf(body.text)}
            label={t("work.editsOf", { name })}
          />
          {body.cut ? (
            <p className="px-3 py-2 text-xs text-muted-foreground">
              {t("work.cut")}
            </p>
          ) : null}
          {onDrawn === null ? null : <Near onNear={onDrawn} />}
        </>
      )}
    </section>
  );
}

/**
 * All edits of one file, one after another. Each is read only as the reader
 * gets near it, so a file changed very often costs no more than what is read.
 */
export function FileEdits({
  workId,
  placed: { file, state },
  name,
}: {
  readonly workId: number;
  readonly placed: Placed;
  readonly name: string;
}) {
  const t = useT();
  const [shown, setShown] = useState(1);
  if (file === null) {
    return state.files === null || state.more ? (
      <Loading failed={state.failed} onRetry={state.retry} />
    ) : (
      <p role="status" className="p-3 text-sm text-muted-foreground">
        {t("work.fileGone")}
      </p>
    );
  }
  const { steps, edits } = file;
  return (
    <>
      {steps.slice(0, shown).map((step, index) => (
        <Edit
          key={step}
          workId={workId}
          step={step}
          name={name}
          place={
            edits === 1
              ? null
              : t("work.edit", { number: index + 1, count: edits })
          }
          onDrawn={
            index === shown - 1 && shown < steps.length
              ? () => {
                  setShown(shown + 1);
                }
              : null
          }
        />
      ))}
      {shown >= steps.length && steps.length < edits ? (
        <p className="px-3 py-2 text-xs text-muted-foreground">
          {t("work.moreEdits", { count: edits - steps.length })}
        </p>
      ) : null}
    </>
  );
}

/** The whole output of one step, as far as it was kept. */
export function OutputLines({
  workId,
  step,
}: {
  readonly workId: number;
  readonly step: number;
}) {
  const t = useT();
  const { body, failed, retry } = useBody(workId, step);
  if (body === null) return <Loading failed={failed} onRetry={retry} />;
  return (
    <>
      {body.cut ? (
        <p className="px-3 py-2 text-xs text-muted-foreground">
          {t("jobs.log.cut")}
        </p>
      ) : null}
      <LongLines
        flush
        lines={linesOf(body.text)}
        label={t("jobs.log.output")}
      />
    </>
  );
}

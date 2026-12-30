import { Files, Plus, TriangleAlert } from "lucide-react";
import {
  useCallback,
  useId,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type ChangeEvent,
} from "react";

import { t, type PlainKey } from "../../i18n";
import { Button, Checkbox, cn, Input } from "../../ui";
import { PlainText } from "../chat/PlainText";
import { useTransferDrop } from "../chat/useFileDrop";
import { Problem } from "../settings/Problem";
import {
  readBotImport,
  type BotImport,
  type ImportedChat,
  type ImportedNote,
} from "./botImport";
import {
  desktopImportProblem,
  discoverDesktopBots,
  hasDesktopImport,
  loadDesktopBot,
  type DesktopBot,
} from "./desktopImport";
import { DesktopImportSource, type DesktopChoice } from "./DesktopImportSource";
import { DropImportError, droppedImportFiles } from "./droppedImport";
import { entry, ReviewItem, ReviewPages, type Entry } from "./ImportReview";
import { warningText, type ImportWarning } from "./importWarning";
import { discoverLocalImports, type LocalImport } from "./localImport";
import { NodeImportSource } from "./NodeImportSource";

interface ImportProps {
  readonly engineKey: string;
  readonly value: BotImport | null;
  readonly onChange: (value: BotImport | null) => void;
}

const FIX = {
  profile: "bots.select.fixProfile",
  chat: "bots.select.fixChat",
  note: "bots.select.fixNote",
  skill: "bots.select.fixSkill",
} as const;

/** Why the selection cannot be used yet. */
type SelectionProblem =
  | { readonly key: PlainKey }
  | { readonly key: (typeof FIX)[keyof typeof FIX]; readonly number: number };

function problemText(problem: SelectionProblem): string {
  return "number" in problem
    ? t(problem.key, { number: String(problem.number) })
    : t(problem.key);
}

/** The heading of each group, and how its buttons name what is in it. */
const GROUPS = {
  profile: { label: "bots.import.profile", items: "bots.items.profile" },
  chat: { label: "bots.import.chats", items: "bots.items.chats" },
  note: { label: "bots.import.notes", items: "bots.items.notes" },
  skill: { label: "bots.import.skills", items: "bots.items.skills" },
} as const satisfies Record<
  string,
  { readonly label: PlainKey; readonly items: PlainKey }
>;

/** Only the checked text goes to the engine, never paths or file metadata. */
function selection(entries: readonly Entry[]) {
  let soul: string | undefined;
  let memory: string | undefined;
  const skills: NonNullable<BotImport["skills"]>[number][] = [];
  const chats: ImportedChat[] = [];
  const notes: ImportedNote[] = [];
  const titles = new Set<string>();
  const profile: Entry[] = [];
  const groups: Record<"skill" | "chat" | "note", Entry[]> = {
    skill: [],
    chat: [],
    note: [],
  };
  let profileSelected = 0;
  let messages = 0;
  let problem: SelectionProblem | null = null;
  for (const row of entries) {
    const { item } = row;
    const group =
      item.kind === "soul" || item.kind === "memory"
        ? profile
        : groups[item.kind];
    group.push(row);
    if (!row.included) continue;
    if (group === profile) profileSelected++;
    if (row.problem !== null) {
      const kind =
        item.kind === "soul" || item.kind === "memory" ? "profile" : item.kind;
      problem = { key: FIX[kind], number: group.length };
    }
    if (item.kind === "chat") {
      chats.push({ title: item.title.trim(), messages: item.messages });
      messages += item.messages.length;
    } else if (item.kind === "note") {
      notes.push({ title: item.title.trim(), content: item.content });
    } else if (item.kind === "skill") {
      const title = item.title.trim();
      if (titles.has(title)) problem = { key: "bots.select.duplicateSkills" };
      titles.add(title);
      skills.push({ title, summary: item.summary, content: item.content });
    } else if (item.kind === "soul") {
      if (soul !== undefined) problem = { key: "bots.select.oneSoul" };
      soul = item.content;
    } else {
      if (memory !== undefined) problem = { key: "bots.select.oneMemory" };
      memory = item.content;
    }
  }
  if (skills.length > 64) problem = { key: "bots.select.skills" };
  if (notes.length > 512) problem = { key: "bots.select.notes" };
  if (chats.length > 512) problem = { key: "bots.select.chats" };
  if (messages > 50_000) problem = { key: "bots.select.messages" };
  if (
    soul === undefined &&
    memory === undefined &&
    !skills.length &&
    !notes.length &&
    !chats.length
  ) {
    problem = { key: "bots.select.none" };
  }
  return {
    problem,
    selected: profileSelected + chats.length + notes.length + skills.length,
    groups: [
      { kind: "profile", rows: profile, selected: profileSelected },
      { kind: "chat", rows: groups.chat, selected: chats.length },
      { kind: "note", rows: groups.note, selected: notes.length },
      { kind: "skill", rows: groups.skill, selected: skills.length },
    ] as const,
    data: {
      ...(soul === undefined ? {} : { soul }),
      ...(memory === undefined ? {} : { memory }),
      ...(skills.length ? { skills } : {}),
      ...(notes.length ? { notes } : {}),
      ...(chats.length ? { chats } : {}),
    },
  };
}

/** Completed picks accumulate. Only the latest in-flight read may add items. */
export function BotImportFields({ engineKey, value, onChange }: ImportProps) {
  const problemId = useId();
  const sourceId = useId();
  const selectionStatus = useRef<HTMLParagraphElement>(null);
  const [showSource, setShowSource] = useState(true);
  const [reviewing, setReviewing] = useState<number | null>(null);
  const dropId = useId();
  const folder = useRef<HTMLInputElement>(null);
  const files = useRef<HTMLInputElement>(null);
  const latest = useRef(0);
  const [nodeKey, setNodeKey] = useState(0);
  const [local, setLocal] = useState<readonly LocalImport[] | null>(null);
  const [dropProblem, setDropProblem] = useState<PlainKey | null>(null);
  const [desktop, setDesktop] = useState<DesktopChoice | null>(null);
  const [pending, setPending] = useState<
    "node" | "finding" | "loading" | "reading" | null
  >(null);
  const [entries, setEntries] = useState<readonly Entry[]>([]);
  const [warnings, setWarnings] = useState<readonly ImportWarning[]>([]);

  useLayoutEffect(() => {
    if (!showSource) selectionStatus.current?.focus();
  }, [showSource]);

  useLayoutEffect(
    () => () => {
      latest.current++;
    },
    [],
  );

  const resetSource = useCallback(() => {
    latest.current++;
    onChange(null);
    setPending(null);
    setDropProblem(null);
  }, [onChange]);

  const nodePending = useCallback(
    (loading: boolean) => {
      if (loading) {
        resetSource();
        setPending("node");
      } else {
        setPending((current) => (current === "node" ? null : current));
      }
    },
    [resetSource],
  );

  const load = useCallback(
    (next: readonly File[]) => {
      const id = ++latest.current;
      onChange(null);
      setPending("reading");
      void readBotImport(next).then(
        ({ items, warnings }) => {
          if (id !== latest.current) return;
          if (items.length) {
            setShowSource(false);
            setEntries((previous) =>
              previous.concat(
                items.map((item, i) =>
                  entry(
                    previous.length + i,
                    item,
                    item.kind !== "chat" && item.kind !== "note",
                  ),
                ),
              ),
            );
          }
          if (warnings.length)
            setWarnings((previous) => previous.concat(warnings));
          setPending(null);
        },
        () => {
          if (id !== latest.current) return;
          setWarnings((previous) => [...previous, { key: "bots.pick.failed" }]);
          setPending(null);
        },
      );
    },
    [onChange],
  );

  function discover() {
    resetSource();
    const id = latest.current;
    setLocal(null);
    setDesktop(null);
    setPending("finding");

    function finish(bots: readonly DesktopBot[], problem: PlainKey | null) {
      if (id !== latest.current) return;
      setPending(null);
      setDesktop({
        bots,
        selected: bots.length === 1 ? bots[0] : undefined,
        history: false,
        problem,
      });
      if (!bots.length) setLocal([]);
    }

    void discoverDesktopBots().then(
      (bots) => {
        finish(bots, null);
      },
      (reason: unknown) => {
        finish([], desktopImportProblem(reason, "discovery"));
      },
    );
  }

  function loadBot() {
    if (!desktop?.selected) return;
    const choice = desktop;
    resetSource();
    const id = latest.current;
    setPending("loading");
    setDesktop({ ...choice, problem: null });
    setLocal(null);

    function finish(problem: PlainKey | null) {
      if (id !== latest.current) return;
      setPending(null);
      setDesktop({ ...choice, problem });
      if (problem !== null) setLocal([]);
    }

    void loadDesktopBot(desktop.selected, desktop.history).then(
      (picked) => {
        if (id !== latest.current) return;
        if (picked.length) load(picked);
        else if (choice.history) finish("bots.load.empty");
        else finish("bots.load.noProfile");
      },
      (reason: unknown) => {
        finish(desktopImportProblem(reason));
      },
    );
  }

  function pick(input: HTMLInputElement | null) {
    // A previous read must not collapse the source while the picker is open.
    if (pending === "reading") resetSource();
    input?.click();
  }

  function previewLocal(next: readonly File[]) {
    if (desktop?.problem) setDesktop({ ...desktop, problem: null });
    setDropProblem(null);
    const matches = next[0]?.webkitRelativePath
      ? discoverLocalImports(next)
      : [];
    if (matches.length > 1) {
      resetSource();
      setLocal(matches);
      return;
    }
    setLocal([]);
    load(matches[0]?.files ?? next);
  }

  function choose(event: ChangeEvent<HTMLInputElement>) {
    const picked = event.currentTarget.files;
    if (!showSource || !picked?.length || local === null) return;
    previewLocal(Array.from(picked));
    event.currentTarget.value = "";
  }

  const drop = useTransferDrop(showSource && local !== null, (event) => {
    event.stopPropagation();
    if (files.current?.matches(":disabled")) return;
    resetSource();
    const id = latest.current;
    setLocal([]);
    setPending("reading");
    void droppedImportFiles(event.dataTransfer).then(
      (next) => {
        if (id === latest.current) previewLocal(next);
      },
      (reason: unknown) => {
        if (id !== latest.current) return;
        setPending(null);
        setDropProblem(
          reason instanceof DropImportError ? reason.key : "bots.drop.failed",
        );
      },
    );
  });

  const update = useCallback(
    (row: Entry) => {
      onChange(null);
      setEntries((current) => current.with(row.index, row));
    },
    [onChange],
  );
  const picked = useMemo(() => selection(entries), [entries]);

  function rows(entries: readonly Entry[], items: PlainKey) {
    return (
      <ReviewPages items={items} count={entries.length}>
        {(start, end) =>
          entries
            .slice(start, end)
            .map((row) => (
              <ReviewItem
                key={row.index}
                row={row}
                open={reviewing === row.index}
                onReview={setReviewing}
                update={update}
              />
            ))
        }
      </ReviewPages>
    );
  }

  return (
    <div className="flex min-w-0 flex-col gap-6">
      {entries.length || warnings.length ? (
        <div className="flex flex-wrap items-center justify-between gap-2">
          <p
            ref={selectionStatus}
            tabIndex={-1}
            role="status"
            className="text-base font-medium tabular-nums outline-none"
          >
            {entries.length
              ? t("bots.import.selected", {
                  selected: picked.selected,
                  total: entries.length,
                })
              : t("bots.import.none")}
          </p>
          <div className="flex flex-wrap items-center gap-1">
            {entries.length ? (
              <Button
                size="sm"
                variant="secondary"
                aria-expanded={showSource}
                aria-controls={sourceId}
                disabled={pending !== null}
                onClick={() => {
                  setShowSource(!showSource);
                }}
              >
                {showSource ? null : (
                  <Plus aria-hidden="true" className="size-4" />
                )}
                {showSource ? t("bots.import.added") : t("bots.import.add")}
              </Button>
            ) : null}
            <Button
              size="sm"
              variant="ghost"
              className="px-2"
              onClick={() => {
                resetSource();
                setNodeKey((key) => key + 1);
                setDesktop(null);
                setLocal(null);
                setEntries([]);
                setWarnings([]);
                setReviewing(null);
                setShowSource(true);
              }}
            >
              {t("bots.import.clear")}
            </Button>
          </div>
        </div>
      ) : null}
      <div
        id={sourceId}
        hidden={!showSource}
        className="flex min-w-0 flex-col gap-4"
      >
        <Input
          ref={folder}
          type="file"
          hidden
          aria-label={t("bots.pick.folder")}
          webkitdirectory=""
          multiple
          onChange={choose}
        />
        <Input
          ref={files}
          type="file"
          hidden
          aria-label={t("bots.pick.files")}
          multiple
          onChange={choose}
        />
        <NodeImportSource
          key={nodeKey}
          engineKey={engineKey}
          onFiles={load}
          onSourceChange={resetSource}
          onPendingChange={nodePending}
          onLocalChange={(active) => {
            if (active && hasDesktopImport()) {
              discover();
            } else {
              setDesktop(null);
              setLocal(active ? [] : null);
            }
          }}
        />
        {pending === "finding" ? (
          <p role="status" className="text-sm text-muted-foreground">
            {t("bots.detect.findingLocal")}
          </p>
        ) : null}
        {desktop !== null ? (
          <DesktopImportSource
            choice={desktop}
            loading={pending === "loading"}
            disabled={pending !== null}
            manual={local !== null}
            onChange={(next) => {
              resetSource();
              setLocal(null);
              setDesktop(next);
            }}
            onLoad={loadBot}
            onManual={() => {
              resetSource();
              setLocal([]);
            }}
            onRetry={discover}
          />
        ) : null}
        {local !== null ? (
          <>
            <div
              role="group"
              aria-labelledby={dropId}
              {...drop.bind}
              className={cn(
                `
                  flex min-w-0 flex-col items-center gap-3 rounded-lg bg-input
                  px-4 py-8 text-center
                  sm:py-12
                `,
                drop.over && "outline-2 outline-offset-2 outline-field-ring",
              )}
            >
              <Files
                aria-hidden="true"
                className="size-6 text-muted-foreground"
              />
              <p id={dropId} className="text-base font-medium">
                {t("bots.pick.drop")}
              </p>
              <div className="flex flex-wrap items-center justify-center gap-2">
                <Button
                  onClick={() => {
                    pick(files.current);
                  }}
                >
                  {t("bots.pick.files")}
                </Button>
                <Button
                  variant="ghost"
                  onClick={() => {
                    pick(folder.current);
                  }}
                >
                  {t("bots.pick.folder")}
                </Button>
              </div>
            </div>
            <Problem>{dropProblem && t(dropProblem)}</Problem>
            {local.length ? (
              <>
                <h3 className="text-sm font-medium">
                  {t("bots.pick.botFolder")}
                </h3>
                <ReviewPages items="bots.items.folders" count={local.length}>
                  {(start, end) =>
                    local.slice(start, end).map((match) => (
                      <Button
                        key={match.folder}
                        variant="ghost"
                        className="
                          justify-start p-2 text-left wrap-anywhere
                          whitespace-pre-wrap text-foreground
                        "
                        onClick={() => {
                          setLocal([]);
                          load(match.files);
                        }}
                      >
                        <PlainText text={match.folder} strict />
                      </Button>
                    ))
                  }
                </ReviewPages>
              </>
            ) : null}
          </>
        ) : null}
        {pending === "reading" ? (
          <p role="status" className="text-sm text-muted-foreground">
            {t("bots.pick.reading")}
          </p>
        ) : null}
      </div>
      {warnings.length ? (
        <div
          className="
            flex min-w-0 flex-col gap-2 rounded-lg bg-warning/10 p-3 text-sm
          "
        >
          <h3 className="flex items-center gap-2 font-medium">
            <TriangleAlert aria-hidden="true" className="size-4 text-warning" />
            {t("bots.import.warnings", { count: warnings.length })}
          </h3>
          <ReviewPages items="bots.items.warnings" count={warnings.length}>
            {(start, end) => (
              <ul
                key={start}
                role="alert"
                className="
                  flex exact-request flex-col gap-2 overflow-y-auto
                  wrap-anywhere
                "
              >
                {warnings.slice(start, end).map((warning, index) => (
                  <li key={index}>
                    <PlainText text={warningText(warning)} strict />
                  </li>
                ))}
              </ul>
            )}
          </ReviewPages>
        </div>
      ) : null}
      {entries.length ? (
        <>
          {picked.groups.map(({ kind, rows: items, selected }) => {
            if (!items.length) return null;
            const all = selected === items.length;
            const names = GROUPS[kind];
            const group = t(names.label);
            return (
              <div key={kind} className="flex min-w-0 flex-col gap-1">
                <div className="flex items-center justify-between gap-2">
                  <h2
                    className="
                      flex items-baseline gap-2 text-base font-semibold
                    "
                    aria-label={t("bots.import.groupSelected", {
                      group,
                      selected,
                      total: items.length,
                    })}
                  >
                    {group}
                    <span
                      className="
                        text-xs font-normal text-muted-foreground tabular-nums
                      "
                    >
                      {selected}/{items.length}
                    </span>
                  </h2>
                  <Button
                    variant="ghost"
                    size="sm"
                    className="px-2"
                    aria-label={t(
                      all
                        ? "bots.import.deselectAllOf"
                        : "bots.import.selectAllOf",
                      { items: t(names.items) },
                    )}
                    onClick={() => {
                      onChange(null);
                      const next = entries.slice();
                      for (const row of items) {
                        if (row.included === all)
                          next[row.index] = { ...row, included: !all };
                      }
                      setEntries(next);
                    }}
                  >
                    {all
                      ? t("bots.import.deselectAll")
                      : t("bots.import.selectAll")}
                  </Button>
                </div>
                <div
                  className="
                    mt-1 divide-y divide-foreground/10 border-t
                    border-foreground/10
                  "
                >
                  {rows(items, names.items)}
                </div>
              </div>
            );
          })}
          <div
            className="
              flex min-w-0 flex-col gap-1 border-t border-foreground/10 pt-4
            "
          >
            <Problem id={problemId}>
              {picked.problem && problemText(picked.problem)}
            </Problem>
            <Checkbox
              label={t("bots.import.trust")}
              checked={value !== null}
              aria-describedby={picked.problem === null ? undefined : problemId}
              disabled={pending !== null || picked.problem !== null}
              onCheckedChange={(checked) => {
                onChange(checked ? picked.data : null);
              }}
            />
          </div>
        </>
      ) : null}
    </div>
  );
}

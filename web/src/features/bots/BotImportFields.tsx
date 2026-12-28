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
import { discoverLocalImports, type LocalImport } from "./localImport";
import { NodeImportSource } from "./NodeImportSource";

interface ImportProps {
  readonly engineKey: string;
  readonly value: BotImport | null;
  readonly onChange: (value: BotImport | null) => void;
}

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
  let problem: string | null = null;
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
      const kind = group === profile ? "profile item" : item.kind;
      problem = `Fix or deselect ${kind} ${String(group.length)}.`;
    }
    if (item.kind === "chat") {
      chats.push({ title: item.title.trim(), messages: item.messages });
      messages += item.messages.length;
    } else if (item.kind === "note") {
      notes.push({ title: item.title.trim(), content: item.content });
    } else if (item.kind === "skill") {
      const title = item.title.trim();
      if (titles.has(title)) problem = "Rename or deselect duplicate skills.";
      titles.add(title);
      skills.push({ title, summary: item.summary, content: item.content });
    } else if (item.kind === "soul") {
      if (soul !== undefined) problem = "Select just one personality.";
      soul = item.content;
    } else {
      if (memory !== undefined) problem = "Select just one memory.";
      memory = item.content;
    }
  }
  if (skills.length > 64) problem = "Select at most 64 skills.";
  if (notes.length > 512) problem = "Select at most 512 notes.";
  if (chats.length > 512) problem = "Select at most 512 chats.";
  if (messages > 50_000)
    problem = "Select chats with at most 50,000 messages in total.";
  if (
    soul === undefined &&
    memory === undefined &&
    !skills.length &&
    !notes.length &&
    !chats.length
  ) {
    problem = "Select at least one item to import.";
  }
  return {
    problem,
    hasProfile: profile.length > 0,
    selected: profileSelected + chats.length + notes.length + skills.length,
    groups: [
      {
        kind: "profile",
        label: "Profile",
        rows: profile,
        selected: profileSelected,
      },
      {
        kind: "chat",
        label: "Chats",
        rows: groups.chat,
        selected: chats.length,
      },
      {
        kind: "note",
        label: "Notes",
        rows: groups.note,
        selected: notes.length,
      },
      {
        kind: "skill",
        label: "Skills",
        rows: groups.skill,
        selected: skills.length,
      },
    ],
    messages,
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
  const [dropProblem, setDropProblem] = useState<string | null>(null);
  const [desktop, setDesktop] = useState<DesktopChoice | null>(null);
  const [pending, setPending] = useState<
    "node" | "finding" | "loading" | "reading" | null
  >(null);
  const [entries, setEntries] = useState<readonly Entry[]>([]);
  const [warnings, setWarnings] = useState<readonly string[]>([]);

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
          setWarnings((previous) => [
            ...previous,
            "Could not read the selection. Choose other files.",
          ]);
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

    function finish(bots: readonly DesktopBot[], problem: string | null) {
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

    function finish(problem: string | null) {
      if (id !== latest.current) return;
      setPending(null);
      setDesktop({ ...choice, problem });
      if (problem !== null) setLocal([]);
    }

    void loadDesktopBot(desktop.selected, desktop.history).then(
      (picked) => {
        if (id !== latest.current) return;
        if (picked.length) load(picked);
        else if (choice.history) finish("No supported files found.");
        else
          finish(
            "No profile files found. Turn on Include chat history and load the bot again.",
          );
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
          reason instanceof DropImportError
            ? reason.message
            : "Could not read that drop. Choose files instead.",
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

  function rows(items: readonly Entry[], label: string) {
    return (
      <ReviewPages label={label} count={items.length}>
        {(start, end) =>
          items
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
              ? `${String(picked.selected)} of ${String(entries.length)} selected`
              : "No items found"}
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
                {showSource ? "Done adding" : "Add more"}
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
              Clear selection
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
          aria-label="Choose folder"
          webkitdirectory=""
          multiple
          onChange={choose}
        />
        <Input
          ref={files}
          type="file"
          hidden
          aria-label="Choose files"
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
            Finding local bots…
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
                Drop files or folders here
              </p>
              <div className="flex flex-wrap items-center justify-center gap-2">
                <Button
                  onClick={() => {
                    pick(files.current);
                  }}
                >
                  Choose files
                </Button>
                <Button
                  variant="ghost"
                  onClick={() => {
                    pick(folder.current);
                  }}
                >
                  Choose folder
                </Button>
              </div>
            </div>
            <Problem>{dropProblem}</Problem>
            <p className="text-xs text-muted-foreground">
              {desktop?.bots.length
                ? null
                : "Files stay on this device until you create the bot. "}
              For state.db, choose a standalone SQLite backup. Manual imports
              can’t read separate journals.
            </p>
            {local.length ? (
              <>
                <h3 className="text-sm font-medium">Choose a bot folder</h3>
                <ReviewPages label="bot folders" count={local.length}>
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
            Reading files&hellip;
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
            {warnings.length === 1 ? "Warning" : "Warnings"}
          </h3>
          <ReviewPages label="warnings" count={warnings.length}>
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
                    <PlainText text={warning} strict />
                  </li>
                ))}
              </ul>
            )}
          </ReviewPages>
        </div>
      ) : null}
      {entries.length ? (
        <>
          {picked.groups.map(({ kind, label, rows: items, selected }) => {
            if (!items.length) return null;
            const all = selected === items.length;
            const action = all ? "Deselect all" : "Select all";
            const name =
              kind === "profile" ? "profile items" : label.toLowerCase();
            return (
              <div key={kind} className="flex min-w-0 flex-col gap-1">
                <div className="flex items-center justify-between gap-2">
                  <h2
                    className="
                      flex items-baseline gap-2 text-base font-semibold
                    "
                    aria-label={`${label} selected: ${String(selected)} of ${String(items.length)}`}
                  >
                    {label}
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
                    aria-label={`${action} ${name}`}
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
                    {action}
                  </Button>
                </div>
                {kind === "profile" ? (
                  <p className="text-xs text-muted-foreground">
                    Personality and memory can affect the first reply.
                  </p>
                ) : null}
                {kind === "chat" ? (
                  <>
                    <p className="text-xs text-muted-foreground">
                      Each selected chat is private and starts archived. To
                      continue one, go to Settings → Archived chats → Restore.
                      Even while a chat is archived, this bot may automatically
                      use relevant messages from it in other private chats. Chat
                      history doesn’t fill in SOUL or MEMORY.
                    </p>
                    {!picked.hasProfile ? (
                      <p className="text-xs text-muted-foreground">
                        No profile files loaded. To add SOUL.md or MEMORY.md,
                        use Add more → Local → Choose files.
                        {local === null && hasDesktopImport()
                          ? " If needed, select “Can’t find your bot?” first."
                          : null}
                      </p>
                    ) : null}
                    <p className="text-xs text-muted-foreground">
                      Messages selected: {picked.messages}
                    </p>
                  </>
                ) : null}
                {kind === "skill" ? (
                  <p className="text-xs text-muted-foreground">
                    Select up to 64. Skills start disabled.
                  </p>
                ) : null}
                <div
                  className="
                    mt-1 divide-y divide-foreground/10 border-t
                    border-foreground/10
                  "
                >
                  {rows(items, name)}
                </div>
              </div>
            );
          })}
          <div
            className="
              flex min-w-0 flex-col gap-1 border-t border-foreground/10 pt-4
            "
          >
            <Problem id={problemId}>{picked.problem}</Problem>
            <p className="text-sm text-muted-foreground">
              Remove secrets and unsafe instructions. Selected content can reach
              the AI provider.
            </p>
            <Checkbox
              label="I reviewed and trust the selected content"
              checked={value !== null}
              aria-describedby={picked.problem === null ? undefined : problemId}
              disabled={pending !== null || picked.problem !== null}
              onCheckedChange={(checked) => {
                onChange(checked ? picked.data : null);
              }}
            />
            <p className="text-xs text-muted-foreground">
              Only selected content is saved when you create the bot.
            </p>
          </div>
        </>
      ) : null}
    </div>
  );
}

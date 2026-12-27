import { ChevronDown, FileText, FolderOpen, Import } from "lucide-react";
import {
  useCallback,
  useMemo,
  useRef,
  useState,
  type ChangeEvent,
} from "react";

import { Button, Checkbox, cn, Input } from "../../ui";
import { PlainText } from "../chat/PlainText";
import { Problem } from "../settings/Problem";
import {
  readBotImport,
  type BotImport,
  type ImportedChat,
  type ImportedNote,
} from "./botImport";
import { entry, ReviewItem, ReviewPages, type Entry } from "./ImportReview";
import { NodeImportSource } from "./NodeImportSource";

/** Undefined creates from scratch; null means the import isn't ready. */
interface ImportProps {
  readonly engineKey: string;
  readonly value: BotImport | null | undefined;
  readonly onChange: (value: BotImport | null | undefined) => void;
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
    profile,
    groups: [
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
function ImportPicker({ engineKey, value, onChange }: ImportProps) {
  const folder = useRef<HTMLInputElement>(null);
  const files = useRef<HTMLInputElement>(null);
  const latest = useRef(0);
  const [nodeKey, setNodeKey] = useState(0);
  const [pending, setPending] = useState<"node" | "reading" | null>(null);
  const [entries, setEntries] = useState<readonly Entry[]>([]);
  const [warnings, setWarnings] = useState<readonly string[]>([]);

  const resetSource = useCallback(() => {
    latest.current++;
    onChange(null);
    setPending(null);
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

  function choose(event: ChangeEvent<HTMLInputElement>) {
    const picked = event.currentTarget.files;
    if (!picked?.length) return;
    setNodeKey((key) => key + 1);
    load(Array.from(picked));
    event.currentTarget.value = "";
  }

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
                expanded={entries.length <= 4 && row.item.kind !== "chat"}
                update={update}
              />
            ))
        }
      </ReviewPages>
    );
  }

  return (
    <div className="flex min-w-0 flex-col gap-3">
      <p className="text-sm text-muted-foreground">
        {entries.length
          ? "Add more files or folders without replacing your edits."
          : "Choose a profile, workspace or exported chats. Close Hermes before selecting state.db."}
      </p>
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
      <div className="flex flex-wrap gap-2">
        <Button
          size="sm"
          variant="secondary"
          onClick={() => {
            folder.current?.click();
          }}
        >
          <FolderOpen aria-hidden="true" className="size-4" /> Choose folder
        </Button>
        <Button
          size="sm"
          variant="secondary"
          onClick={() => {
            files.current?.click();
          }}
        >
          <FileText aria-hidden="true" className="size-4" /> Choose files
        </Button>
      </div>
      <div
        onKeyDown={(event) => {
          // Return in a node path must not submit a previously reviewed import.
          if (
            event.key === "Enter" &&
            event.target instanceof HTMLInputElement &&
            !event.nativeEvent.isComposing
          )
            event.preventDefault();
        }}
      >
        <NodeImportSource
          key={nodeKey}
          engineKey={engineKey}
          onFiles={load}
          onSourceChange={resetSource}
          onPendingChange={nodePending}
        />
      </div>
      {pending === "reading" ? (
        <p role="status" className="text-sm text-muted-foreground">
          Reading files…
        </p>
      ) : null}
      {entries.length || warnings.length ? (
        <Button
          size="sm"
          variant="ghost"
          className="self-start"
          onClick={() => {
            resetSource();
            setNodeKey((key) => key + 1);
            setEntries([]);
            setWarnings([]);
          }}
        >
          Clear selection
        </Button>
      ) : null}
      {warnings.length ? (
        <ReviewPages label="warnings" count={warnings.length}>
          {(start, end) => (
            <ul
              key={start}
              role="alert"
              className="exact-request overflow-y-auto text-sm wrap-anywhere"
            >
              {warnings.slice(start, end).map((warning, index) => (
                <li key={index}>
                  <PlainText text={warning} strict />
                </li>
              ))}
            </ul>
          )}
        </ReviewPages>
      ) : null}
      {entries.length ? (
        <>
          <p className="text-sm">
            Remove secrets and unsafe instructions. Only selected content is
            saved when you create the bot.
            {picked.profile.length
              ? " Personality and memory can affect the first reply."
              : null}
          </p>
          {rows(picked.profile, "profile items")}
          {picked.groups.map(({ kind, label, rows: items, selected }) =>
            items.length ? (
              <div key={kind} className="flex min-w-0 flex-col gap-2">
                <div className="flex flex-wrap items-center gap-2">
                  <span className="text-sm font-medium">
                    {label} selected: {selected} of {items.length}
                  </span>
                  <Button
                    variant="ghost"
                    size="sm"
                    className="ml-auto"
                    onClick={() => {
                      onChange(null);
                      setEntries(
                        entries.map((row) =>
                          row.item.kind === kind
                            ? { ...row, included: selected !== items.length }
                            : row,
                        ),
                      );
                    }}
                  >
                    {selected === items.length ? "Deselect" : "Select"} all{" "}
                    {label.toLowerCase()}
                  </Button>
                </div>
                {kind === "chat" ? (
                  <p className="text-xs text-muted-foreground">
                    Each becomes a separate private chat. Messages selected:{" "}
                    {picked.messages}
                  </p>
                ) : null}
                {kind === "skill" ? (
                  <p className="text-xs text-muted-foreground">
                    Select up to 64. Skills start disabled.
                  </p>
                ) : null}
                {rows(items, label.toLowerCase())}
              </div>
            ) : null,
          )}
          <Problem>{picked.problem}</Problem>
          <Checkbox
            label="I reviewed and trust the selected content"
            checked={value !== null}
            disabled={pending !== null || picked.problem !== null}
            onCheckedChange={(checked) => {
              onChange(checked ? picked.data : null);
            }}
          />
        </>
      ) : null}
    </div>
  );
}

export function BotImportFields({ engineKey, value, onChange }: ImportProps) {
  const enabled = value !== undefined;
  return (
    <div className="flex min-w-0 flex-col gap-3">
      <Button
        variant="outline"
        aria-expanded={enabled}
        className="justify-start px-3 text-left whitespace-normal"
        onClick={() => {
          onChange(enabled ? undefined : null);
        }}
      >
        <Import aria-hidden="true" className="size-4 shrink-0" />
        Import from OpenClaw, Hermes or OpenManus
        <ChevronDown
          aria-hidden="true"
          className={cn("ml-auto size-4 shrink-0", enabled && "rotate-180")}
        />
      </Button>
      {enabled ? (
        <ImportPicker engineKey={engineKey} value={value} onChange={onChange} />
      ) : null}
    </div>
  );
}

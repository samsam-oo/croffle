import { ChevronDown, FileText, FolderOpen, Import } from "lucide-react";
import {
  memo,
  useCallback,
  useMemo,
  useRef,
  useState,
  type ChangeEvent,
} from "react";

import { Button, Checkbox, cn, Input, Textarea } from "../../ui";
import { PlainText } from "../chat/PlainText";
import { byteLength } from "../chat/text";
import { Problem } from "../settings/Problem";
import { readBotImport, type BotImport, type ImportItem } from "./botImport";

/** Undefined creates from scratch; null means the import isn't ready. */
interface ImportProps {
  readonly value: BotImport | null | undefined;
  readonly onChange: (value: BotImport | null | undefined) => void;
}

interface Entry {
  readonly item: ImportItem;
  readonly included: boolean;
  readonly problem: string | null;
}

/** Keep oversized text intact for editing, including multibyte characters. */
function entry(item: ImportItem): Entry {
  let problem: string | null = null;
  if (item.kind === "skill") {
    if (!/^[^\p{Cc}]{1,180}$/u.test(item.title.trim())) {
      problem = "Use a one-line skill title of 1 to 180 characters.";
    } else if (!item.summary.trim()) {
      problem = "Enter a skill summary.";
    } else if (byteLength(item.summary) > 512) {
      problem = "Shorten the skill summary to 512 bytes or less.";
    }
  }
  if (!item.content.trim()) {
    problem = "Enter some text or deselect this item.";
  } else if (byteLength(item.content) > 8192) {
    problem = "Shorten the text to 8,192 bytes or less, or deselect this item.";
  }
  return { item, problem, included: true };
}

/** Only the checked text goes to the engine, never paths or file metadata. */
function selection(entries: readonly Entry[]) {
  let soul: string | undefined;
  let memory: string | undefined;
  const skills: NonNullable<BotImport["skills"]>[number][] = [];
  const titles = new Set<string>();
  let problem: string | null = null;
  for (const row of entries) {
    if (!row.included) continue;
    const { item } = row;
    if (row.problem !== null) problem = "Fix or deselect the marked items.";
    if (item.kind === "skill") {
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
  if (soul === undefined && memory === undefined && !skills.length) {
    problem = "Select at least one item to import.";
  }
  return {
    problem,
    count: skills.length,
    data: {
      ...(soul === undefined ? {} : { soul }),
      ...(memory === undefined ? {} : { memory }),
      ...(skills.length ? { skills } : {}),
    },
  };
}

const ReviewItem = memo(function ReviewItem({
  row,
  index,
  expanded,
  update,
}: {
  readonly row: Entry;
  readonly index: number;
  readonly expanded: boolean;
  readonly update: (index: number, row: Entry) => void;
}) {
  const { item, included } = row;
  const [open, setOpen] = useState(expanded);
  const label =
    item.kind === "skill"
      ? `Include skill: ${item.title.slice(0, 360) || item.source}`
      : item.kind === "soul"
        ? "Include personality"
        : "Include memory";
  return (
    <div
      role="group"
      aria-label={item.source}
      className="flex min-w-0 flex-col gap-2 rounded-xl bg-surface p-3"
    >
      <div className="flex items-center justify-between gap-2">
        <Checkbox
          label={label}
          checked={included}
          onCheckedChange={(next) => {
            update(index, { ...row, included: next });
          }}
        />
        <Button
          variant="ghost"
          size="sm"
          aria-expanded={open}
          onClick={() => {
            setOpen(!open);
          }}
        >
          {open ? "Hide" : "Review"}
        </Button>
      </div>
      <p className="text-xs wrap-anywhere text-muted-foreground">
        <PlainText text={item.source} strict />
      </p>
      {open ? (
        <>
          {item.kind === "skill" ? (
            <>
              <label className="flex flex-col gap-1 text-sm">
                Skill title
                <Input
                  value={item.title}
                  disabled={!included}
                  autoComplete="off"
                  onChange={(event) => {
                    update(
                      index,
                      entry({ ...item, title: event.target.value }),
                    );
                  }}
                />
              </label>
              <label className="flex flex-col gap-1 text-sm">
                Skill summary
                <Textarea
                  value={item.summary}
                  disabled={!included}
                  autoComplete="off"
                  spellCheck={false}
                  onChange={(event) => {
                    update(
                      index,
                      entry({ ...item, summary: event.target.value }),
                    );
                  }}
                />
              </label>
            </>
          ) : null}
          <label className="flex flex-col gap-1 text-sm">
            {item.kind === "skill"
              ? "Skill content"
              : item.kind === "soul"
                ? "Personality"
                : "Memory"}
            <Textarea
              rows={4}
              className="composer-field-large"
              value={item.content}
              disabled={!included}
              autoComplete="off"
              spellCheck={false}
              onChange={(event) => {
                update(index, entry({ ...item, content: event.target.value }));
              }}
            />
          </label>
        </>
      ) : null}
      <Problem>{included ? row.problem : null}</Problem>
    </div>
  );
});

interface Batch {
  readonly id: number;
  readonly entries: readonly Entry[];
  readonly warnings: readonly string[];
}

/** Only this mounted picker receives the result of its latest local read. */
function ImportPicker({ value, onChange }: ImportProps) {
  const folder = useRef<HTMLInputElement>(null);
  const files = useRef<HTMLInputElement>(null);
  const latest = useRef(0);
  const [batch, setBatch] = useState<Batch | "reading" | null>(null);

  function choose(event: ChangeEvent<HTMLInputElement>) {
    const picked = event.currentTarget.files;
    if (!picked?.length) return;
    const next = Array.from(picked);
    event.currentTarget.value = "";
    const id = ++latest.current;
    onChange(null);
    setBatch("reading");
    void readBotImport(next).then(
      ({ items, warnings }) => {
        if (id !== latest.current) return;
        setBatch({ id, entries: items.map(entry), warnings });
      },
      () => {
        if (id !== latest.current) return;
        setBatch({
          id,
          entries: [],
          warnings: ["Could not read the selection. Choose other files."],
        });
      },
    );
  }

  const update = useCallback(
    (index: number, row: Entry) => {
      onChange(null);
      setBatch((current) =>
        current === null || current === "reading"
          ? current
          : { ...current, entries: current.entries.with(index, row) },
      );
    },
    [onChange],
  );
  const result = batch === "reading" ? null : batch;
  const picked = useMemo(
    () => (result?.entries.length ? selection(result.entries) : null),
    [result],
  );
  return (
    <div className="flex min-w-0 flex-col gap-3">
      {picked === null ? (
        <p className="text-sm text-muted-foreground">
          Choose a Hermes profile or OpenManus project, or select SOUL.md,
          MEMORY.md, SKILL.md or manus.py. Files stay on this device. Only the
          selected text is sent when you create the bot.
        </p>
      ) : (
        <p className="text-xs text-muted-foreground">
          Choosing new files replaces your edits.
        </p>
      )}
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
      {batch === "reading" ? (
        <p role="status" className="text-sm text-muted-foreground">
          Reading files…
        </p>
      ) : null}
      {result?.warnings.length ? (
        <ul
          role="alert"
          className="exact-request overflow-y-auto text-sm wrap-anywhere"
        >
          {result.warnings.map((warning, index) => (
            <li key={index}>
              <PlainText text={warning} strict />
            </li>
          ))}
        </ul>
      ) : null}
      {result !== null && picked !== null ? (
        <>
          <p className="text-sm">
            Remove secrets and unsafe instructions. Personality and memory can
            affect the first reply. Skills start disabled.
          </p>
          {result.entries.some(({ item }) => item.kind === "skill") ? (
            <div className="flex flex-wrap items-center justify-between gap-2">
              <span className="text-sm">
                Skills selected: {picked.count} (up to 64)
              </span>
              <Button
                variant="ghost"
                size="sm"
                onClick={() => {
                  onChange(null);
                  setBatch({
                    ...result,
                    entries: result.entries.map((row) =>
                      row.item.kind === "skill"
                        ? { ...row, included: picked.count === 0 }
                        : row,
                    ),
                  });
                }}
              >
                {picked.count ? "Deselect all skills" : "Select all skills"}
              </Button>
            </div>
          ) : null}
          {result.entries.map((row, index) => (
            <ReviewItem
              key={`${String(result.id)}:${String(index)}`}
              row={row}
              index={index}
              expanded={result.entries.length <= 4}
              update={update}
            />
          ))}
          <Problem>{picked.problem}</Problem>
          <Checkbox
            label="I reviewed and trust the selected text"
            checked={value !== null}
            disabled={picked.problem !== null}
            onCheckedChange={(checked) => {
              onChange(checked ? picked.data : null);
            }}
          />
        </>
      ) : null}
    </div>
  );
}

export function BotImportFields({ value, onChange }: ImportProps) {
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
        Import from Hermes or OpenManus
        <ChevronDown
          aria-hidden="true"
          className={cn("ml-auto size-4 shrink-0", enabled && "rotate-180")}
        />
      </Button>
      {enabled ? <ImportPicker value={value} onChange={onChange} /> : null}
    </div>
  );
}

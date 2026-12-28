import { RefreshCw } from "lucide-react";
import { useEffect, useId, useLayoutEffect, useRef, useState } from "react";

import {
  Button,
  Checkbox,
  cn,
  SettingsSelect,
  type SettingsSelectProps,
} from "../../ui";
import { listNodes } from "../connection/http";
import { displayLabels } from "../labels";
import { nodeLabel } from "../screen/nodeLabel";
import { FILES } from "../screen/scopes";
import { Problem } from "../settings/Problem";
import {
  botName,
  discoverNodeFolders,
  loadNodeFiles,
  nodeImportProblem,
} from "./nodeImport";

interface Props {
  readonly engineKey: string;
  readonly onLocalChange: (local: boolean) => void;
  readonly onFiles: (files: readonly File[]) => void;
  readonly onPendingChange?: (pending: boolean) => void;
  readonly onSourceChange?: () => void;
}

type Options = SettingsSelectProps["options"];
const LOCAL: Options = [
  { value: "", label: "Choose a source", disabled: true },
  { value: "local", label: "Local" },
];

const CHOOSE = { id: "", value: "", label: "Choose a bot", disabled: true };

function botOptions(folders: readonly string[]): Options {
  if (folders.length < 2) return [];
  const options = [
    CHOOSE,
    ...folders.map((folder, index) => ({
      id: String(index),
      value: String(index),
      label: botName(folder),
    })),
  ];
  const labels = displayLabels(options, (option) => option.label);
  for (const option of options) {
    if (option !== CHOOSE) option.label = labels.get(option.id) ?? option.label;
  }
  return options;
}

/** Always offer Local, even while waiting on the engine. */
function SourceSelect({
  engineKey,
  value,
  onChange,
}: {
  readonly engineKey: string;
  readonly value: string;
  readonly onChange: (source: string) => void;
}) {
  const field = useId();
  const [revision, setRevision] = useState(0);
  const [sources, setSources] = useState<{
    options: Options;
    hint: string | null;
  } | null>(null);

  useEffect(() => {
    const controller = new AbortController();
    void listNodes(
      engineKey,
      AbortSignal.any([controller.signal, AbortSignal.timeout(30_000)]),
    ).then(
      ({ nodes }) => {
        if (controller.signal.aborted) return;
        const labels = displayLabels(nodes, nodeLabel);
        const options = nodes
          .filter(
            ({ online, effective }) =>
              online && ((effective ?? 0) & FILES) !== 0,
          )
          .map((entry) => ({
            value: entry.id,
            label: `Node · ${labels.get(entry.id) ?? nodeLabel(entry)}`,
          }));
        setSources({
          options: [...LOCAL, ...options],
          hint: options.length
            ? null
            : "No connected node has Files access. Check Settings → Connections → Nodes.",
        });
      },
      () => {
        if (controller.signal.aborted) return;
        setSources({
          options: LOCAL,
          hint: "Could not list nodes. Check your connection and refresh nodes.",
        });
      },
    );
    return () => {
      controller.abort();
    };
  }, [engineKey, revision]);

  const hint = sources === null ? "Finding nodes…" : sources.hint;
  return (
    <>
      <div className="flex items-center justify-between gap-2">
        <label
          className="
            text-sm font-medium text-foreground
            max-lg:text-base
          "
          htmlFor={field}
        >
          Source
        </label>
        <Button
          variant="ghost"
          size="sm"
          className="px-2"
          disabled={sources === null}
          onClick={() => {
            if (value !== "" && value !== "local") onChange("");
            setSources(null);
            setRevision((previous) => previous + 1);
          }}
        >
          <RefreshCw aria-hidden="true" className="size-4" />
          Refresh nodes
        </Button>
      </div>
      <div
        className="
          flex min-w-0 flex-col
          *:*:w-full *:*:justify-between *:*:py-2
        "
      >
        <SettingsSelect
          id={field}
          aria-label="Source"
          mobileField
          value={value}
          options={sources?.options ?? LOCAL}
          onValueChange={onChange}
        />
      </div>
      {value === "" && hint !== null ? (
        <p role="status" className="text-muted-foreground">
          {hint}
        </p>
      ) : null}
    </>
  );
}

/** List computers when import opens, search only the one the user picks. */
export function NodeImportSource({
  engineKey,
  onLocalChange,
  onFiles,
  onPendingChange,
  onSourceChange,
}: Props) {
  const field = useId();
  const [source, setSource] = useState("");
  const [folders, setFolders] = useState<readonly string[]>([]);
  const [options, setOptions] = useState<Options>([]);
  const [choice, setChoice] = useState("");
  const [hint, setHint] = useState<string | null>(null);
  const [history, setHistory] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);
  const [busy, setBusy] = useState<"search" | "files" | null>(null);
  const active = useRef<AbortController | null>(null);
  useLayoutEffect(() => () => active.current?.abort(), [engineKey]);

  function resetConsent() {
    onSourceChange?.();
    setHistory(false);
    setProblem(null);
  }

  function cancel() {
    active.current?.abort();
    if (busy === "files") onPendingChange?.(false);
    setBusy(null);
  }

  function chooseSource(next: string) {
    cancel();
    resetConsent();
    setSource(next);
    setChoice("");
    setFolders([]);
    setOptions([]);
    setHint(null);
    if (next === "") return;
    onLocalChange(next === "local");
    if (next === "local") return;

    const controller = new AbortController();
    active.current = controller;
    setBusy("search");
    void discoverNodeFolders(engineKey, Number(next), controller.signal).then(
      ({ folders: found, truncated }) => {
        if (controller.signal.aborted) return;
        setBusy(null);
        setFolders(found);
        setOptions(botOptions(found));
        setChoice(found.length === 1 ? "0" : "");
        setHint(
          truncated
            ? found.length
              ? "Search limit reached. Some bots may be missing."
              : "Search limit reached before any bots were found."
            : found.length
              ? null
              : "No bots found. Check the home folder of the user running this node. Update and restart older nodes.",
        );
      },
      () => {
        if (controller.signal.aborted) return;
        setBusy(null);
        setHint(
          "Could not search for bots. Check the connection. Update and restart older nodes.",
        );
      },
    );
  }

  const nodeSelected = source !== "" && source !== "local";
  const selected = choice === "" ? undefined : folders[Number(choice)];
  const loading = busy === "files";

  function load() {
    if (selected === undefined) return;
    const controller = new AbortController();
    active.current = controller;
    setBusy("files");
    setProblem(null);
    onPendingChange?.(true);
    void loadNodeFiles(
      engineKey,
      Number(source),
      selected,
      history,
      controller.signal,
    ).then(
      (files) => {
        if (controller.signal.aborted) return;
        setBusy(null);
        onPendingChange?.(false);
        if (files.length === 0) {
          setProblem(
            history
              ? "No supported files found for this bot."
              : "No supported files found. For a history-only bot, turn on Include chat history and try again.",
          );
        } else {
          onFiles(files);
        }
      },
      (error: unknown) => {
        if (controller.signal.aborted) return;
        setBusy(null);
        onPendingChange?.(false);
        setProblem(nodeImportProblem(error));
      },
    );
  }

  return (
    <div className="flex min-w-0 flex-col gap-4 text-sm">
      <div className="flex min-w-0 flex-col gap-2">
        <SourceSelect
          engineKey={engineKey}
          value={source}
          onChange={chooseSource}
        />
      </div>
      {busy === "search" ? (
        <p role="status" className="text-muted-foreground">
          Finding bots…
        </p>
      ) : nodeSelected ? (
        <>
          {folders.length > 1 ? (
            <div
              className="
                flex min-w-0 flex-col gap-2
                *:*:w-full *:*:justify-between *:*:py-2
              "
            >
              <label
                className="
                  text-sm font-medium text-foreground
                  max-lg:text-base
                "
                htmlFor={`${field}-detected`}
              >
                Detected bot
              </label>
              <SettingsSelect
                id={`${field}-detected`}
                mobileField
                disabled={loading}
                value={choice}
                options={options}
                onValueChange={(value) => {
                  resetConsent();
                  setChoice(value);
                }}
              />
            </div>
          ) : selected !== undefined ? (
            <p className="truncate font-medium">{botName(selected)}</p>
          ) : null}
          {hint === null ? null : (
            <p role="status" className="text-muted-foreground">
              {hint}
            </p>
          )}
          {folders.length === 0 ? (
            <Button
              size="sm"
              variant="secondary"
              onClick={() => {
                chooseSource(source);
              }}
            >
              Search again
            </Button>
          ) : (
            <>
              <div>
                <Checkbox
                  aria-describedby={`${field}-risk`}
                  className="font-medium"
                  label="Include chat history"
                  checked={history}
                  disabled={loading || selected === undefined}
                  onCheckedChange={(checked) => {
                    onSourceChange?.();
                    setHistory(checked);
                    setProblem(null);
                  }}
                />
                <p
                  id={`${field}-risk`}
                  className="pl-8 text-xs text-muted-foreground"
                >
                  Files pass through the engine before review. History can
                  expose secrets, full chats and the entire Hermes state.db.
                  <span className={cn(history ? "mt-1 block" : "sr-only")}>
                    Stop writes before loading. For databases over 64 MiB (up to
                    8 GiB) or with a stable WAL, an updated node sends a smaller
                    copy with recent chats.
                  </span>
                </p>
              </div>
              {loading ? (
                <>
                  <Button size="sm" variant="secondary" onClick={cancel}>
                    Cancel download
                  </Button>
                  <span role="status" className="text-muted-foreground">
                    Loading node files…
                  </span>
                </>
              ) : (
                <Button
                  className="self-start"
                  disabled={selected === undefined}
                  onClick={load}
                >
                  Load from node
                </Button>
              )}
              <Problem>{problem}</Problem>
            </>
          )}
        </>
      ) : null}
    </div>
  );
}
